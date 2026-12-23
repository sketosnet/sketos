//! Small, administrator-visible diagnostic log, independent of media storage.
use anyhow::{Result, ensure};
use rustix::fs::{Mode, OFlags, open};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    fs::File,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
};

const LIMIT: usize = 512 * 1024;
const TAIL: usize = 25;
const FILE: &str = "server-diagnostics.jsonl";
const GROUPS: [(&str, &str); 3] = [
    ("server", "Server & access"),
    ("media", "Media jobs"),
    ("storage", "Storage & performance"),
];
static LOG: OnceLock<Mutex<Store>> = OnceLock::new();

#[derive(Clone, Serialize, Deserialize)]
struct Entry {
    time: u64,
    group: String,
    message: String,
}

struct Store {
    path: PathBuf,
    entries: VecDeque<(Entry, Vec<u8>)>,
    bytes: usize,
}

fn regular(path: &Path, flags: OFlags) -> Result<File> {
    let file: File = open(
        path,
        flags | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK,
        Mode::RUSR | Mode::WUSR,
    )?
    .into();
    ensure!(
        file.metadata()?.is_file(),
        "Diagnostics path is not a regular file"
    );
    Ok(file)
}

impl Store {
    fn load(root: &Path) -> Result<Self> {
        let path = root.join(FILE);
        let mut entries = VecDeque::new();
        let mut bytes = 0;
        if path.try_exists()? {
            let mut raw = Vec::new();
            let file = regular(&path, OFlags::RDONLY)?;
            ensure!(
                file.metadata()?.len() <= LIMIT as u64,
                "Diagnostics file exceeds its limit"
            );
            file.take(LIMIT as u64).read_to_end(&mut raw)?;
            bytes = raw.len();
            for line in raw.split_inclusive(|&b| b == b'\n') {
                if line.ends_with(b"\n")
                    && let Ok(entry) = serde_json::from_slice::<Entry>(line)
                {
                    entries.push_back((entry, line.to_vec()));
                }
            }
        }
        let store = Self {
            path,
            entries,
            bytes,
        };
        // Rewrite any incomplete final record after a power loss.
        if store
            .entries
            .iter()
            .map(|(_, line)| line.len())
            .sum::<usize>()
            != store.bytes
        {
            store.rewrite(&store.entries)?;
            return Self::load(root);
        }
        Ok(store)
    }
    fn rewrite(&self, entries: &VecDeque<(Entry, Vec<u8>)>) -> Result<()> {
        let mut temp = tempfile::NamedTempFile::new_in(self.path.parent().unwrap())?;
        for (_, line) in entries {
            temp.write_all(line)?;
        }
        temp.persist(&self.path)?;
        Ok(())
    }
    fn record(&mut self, entry: Entry) -> Result<()> {
        let mut line = serde_json::to_vec(&entry)?;
        line.push(b'\n');
        if self.bytes + line.len() > LIMIT {
            let mut keep = self.entries.clone();
            let mut size = self.bytes;
            while size + line.len() > LIMIT / 2 {
                let Some((_, old)) = keep.pop_front() else {
                    break;
                };
                size -= old.len();
            }
            self.rewrite(&keep)?;
            self.entries = keep;
            self.bytes = size;
        }
        let mut file = regular(&self.path, OFlags::WRONLY | OFlags::CREATE | OFlags::APPEND)?;
        file.write_all(&line)?;
        self.bytes += line.len();
        self.entries.push_back((entry, line));
        Ok(())
    }
    fn clear(&mut self) -> Result<()> {
        self.rewrite(&VecDeque::new())?;
        self.entries.clear();
        self.bytes = 0;
        Ok(())
    }
    fn snapshot(&self) -> Value {
        let sections: Vec<Value> = GROUPS
            .iter()
            .map(|(group, title)| {
                let mut entries: Vec<&Entry> = self
                    .entries
                    .iter()
                    .rev()
                    .filter(|(e, _)| e.group == *group)
                    .take(TAIL)
                    .map(|(e, _)| e)
                    .collect();
                entries.reverse();
                json!({"id":group,"title":title,"entries":entries})
            })
            .collect();
        json!({"bytes":self.bytes,"limit":LIMIT,"sections":sections})
    }
}

pub fn start(root: &Path) -> Result<()> {
    let store = Store::load(root)?;
    let _ = LOG.set(Mutex::new(store));
    Ok(())
}

/// Continue writing to stderr so existing systemd/launchd logs are preserved.
pub fn write(group: &str, level: &str, message: std::fmt::Arguments<'_>) {
    let message = message.to_string();
    eprintln!("{message}");
    if let Some(log) = LOG.get()
        && let Ok(mut log) = log.lock()
    {
        let message = if message.len() > 2048 {
            format!("{}…", &message[..message.floor_char_boundary(2048)])
        } else {
            message
        };
        let message = format!("{level} {}", message.replace(['\n', '\r'], " "));
        let entry = Entry {
            time: crate::core::now(),
            group: group.into(),
            message,
        };
        if let Err(error) = log.record(entry) {
            eprintln!("Could not save Sketos diagnostic log: {error}");
        }
    }
}

pub fn snapshot() -> Value {
    LOG.get()
        .and_then(|log| log.lock().ok())
        .map(|log| log.snapshot())
        .unwrap_or_else(|| json!({"bytes":0,"limit":LIMIT,"sections":[],"unavailable":true}))
}

pub fn clear() -> Result<()> {
    let log = LOG
        .get()
        .ok_or_else(|| anyhow::anyhow!("Diagnostic log unavailable"))?;
    log.lock()
        .map_err(|_| anyhow::anyhow!("Diagnostic log unavailable"))?
        .clear()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn history_rolls_persists_and_clears() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let mut log = Store::load(directory.path())?;
        for i in 0..400 {
            log.record(Entry {
                time: i,
                group: "media".into(),
                message: "x".repeat(2048),
            })?;
        }
        assert!(log.bytes <= LIMIT);
        let recovered = Store::load(directory.path())?;
        let entries = recovered.snapshot()["sections"][1]["entries"].clone();
        assert_eq!(entries.as_array().unwrap().len(), TAIL);
        assert_eq!(entries[24]["time"], 399);
        assert_eq!(recovered.bytes, log.bytes);
        log.clear()?;
        assert_eq!(Store::load(directory.path())?.bytes, 0);
        Ok(())
    }
}
