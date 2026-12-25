//! Persist only digests of browser bearer credentials. App-scoped tokens and
//! download tickets are always recreated after a server restart.
use super::Session;
use hearth::core::Core;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs,
    io::{Read, Write},
    path::PathBuf,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const LIMIT: usize = 128;
const FILE: &str = "sessions-v1.json";

pub(super) fn digest(token: &str) -> String {
    format!("{:x}", Sha256::digest(token.as_bytes()))
}

pub(super) fn seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Stored {
    id: String,
    ip: Option<std::net::IpAddr>,
    user_agent: String,
    signed_in: u64,
    user: String,
    last_active: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    public_rp: Option<String>,
    keep_signed_in: bool,
    binding: String,
}
impl Stored {
    fn from_session(session: &Session) -> Option<Self> {
        if session.remote_admin {
            return None;
        }
        Some(Self {
            id: session.id.clone(),
            ip: session.ip,
            user_agent: session.user_agent.clone(),
            signed_in: session.signed_in,
            user: session.user.clone(),
            last_active: session.last_active_at,
            public_rp: session.public_rp.clone(),
            keep_signed_in: session.keep_signed_in,
            binding: session.binding.clone()?,
        })
    }
    fn restore(self, core: &Core) -> Option<Session> {
        let now = seconds();
        if (self.public_rp.is_some() && self.user == core.admin())
            || self.signed_in > now
            || self.last_active > now
            || self.last_active < self.signed_in
            || core.session_binding(&self.user).as_deref() != Some(&self.binding)
        {
            return None;
        }
        let minutes = core.logout_minutes();
        if !self.keep_signed_in && minutes != 0 && now - self.last_active >= u64::from(minutes) * 60
        {
            return None;
        }
        // Only the largest allowed idle interval matters for the monotonic
        // timer. Wall-clock timestamps are preserved across subsequent restarts.
        let then = Instant::now();
        let instant = |age: u64| {
            then.checked_sub(Duration::from_secs(age.min(86400)))
                .unwrap_or(then)
        };
        Some(Session {
            id: self.id,
            ip: self.ip,
            user_agent: self.user_agent,
            signed_in: self.signed_in,
            user: self.user,
            started: instant(now - self.signed_in),
            last_active: instant(now - self.last_active),
            last_active_at: self.last_active,
            public_rp: self.public_rp.clone(),
            remote_admin: false,
            keep_signed_in: self.keep_signed_in,
            binding: Some(self.binding),
        })
    }
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    instance: String,
    entries: HashMap<String, Stored>,
}
pub(super) struct Sessions {
    entries: HashMap<String, Session>,
    file: Option<PathBuf>,
    instance: String,
    dirty: bool,
}
impl Sessions {
    pub(super) fn open(core: &Core) -> Self {
        let mut result = Self {
            entries: HashMap::new(),
            file: None,
            instance: String::new(),
            dirty: false,
        };
        // Native OS accounts can change their credentials outside Sketos.
        // Restore only Sketos-managed accounts whose verifier can be bound.
        if core.system_accounts() {
            return result;
        }
        let Ok(instance) = fs::read_to_string(core.root().join("instance")) else {
            return result;
        };
        result.instance = instance;
        let file = core.root().join(FILE);
        result.file = Some(file.clone());
        let snapshot = (|| -> anyhow::Result<Option<Snapshot>> {
            let meta = match file.symlink_metadata() {
                Ok(m) => m,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
                Err(e) => return Err(e.into()),
            };
            anyhow::ensure!(
                meta.is_file() && meta.len() <= 512 * 1024,
                "Invalid saved sessions"
            );
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                anyhow::ensure!(
                    meta.mode() & 0o077 == 0 && meta.uid() == rustix::process::geteuid().as_raw(),
                    "Invalid session store permissions"
                );
            }
            let mut data = Vec::new();
            fs::File::open(&file)?
                .take(512 * 1024 + 1)
                .read_to_end(&mut data)?;
            Ok(Some(serde_json::from_slice::<Snapshot>(&data)?))
        })();
        match snapshot {
            Ok(Some(saved))
                if saved.instance == result.instance && saved.entries.len() <= LIMIT =>
            {
                result.entries = saved
                    .entries
                    .into_iter()
                    .filter(|(key, _)| {
                        key.len() == 64 && key.bytes().all(|b| b.is_ascii_hexdigit())
                    })
                    .filter_map(|(key, session)| session.restore(core).map(|s| (key, s)))
                    .collect();
                result.dirty = true;
            }
            Ok(None) => {}
            _ => {
                hearth::diagnostics::write(
                    "server",
                    "WARN",
                    format_args!(
                        "Previous browser sessions unavailable. Existing accounts can sign in again."
                    ),
                );
                result.dirty = true;
            }
        }
        if result.persist().is_err() {
            result.entries.clear();
        }
        result
    }
    pub(super) fn persist(&mut self) -> anyhow::Result<()> {
        if !self.dirty {
            return Ok(());
        }
        if let Some(file) = &self.file {
            let parent = file.parent().unwrap();
            let entries = self
                .entries
                .iter()
                .filter_map(|(hash, s)| Stored::from_session(s).map(|entry| (hash.clone(), entry)))
                .collect();
            let result = (|| -> anyhow::Result<()> {
                let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
                serde_json::to_writer(
                    &mut tmp,
                    &Snapshot {
                        instance: self.instance.clone(),
                        entries,
                    },
                )?;
                tmp.flush()?;
                tmp.as_file().sync_all()?;
                tmp.persist(file)?;
                #[cfg(unix)]
                fs::File::open(parent)?.sync_all()?;
                Ok(())
            })();
            if let Err(error) = result {
                // A failed revocation must not intentionally preserve a stale
                // credential database. Fail closed and attempt to clear it.
                self.entries.clear();
                let _ = fs::remove_file(file);
                let _ = fs::File::open(parent).and_then(|f| f.sync_all());
                return Err(error);
            }
        }
        self.dirty = false;
        Ok(())
    }
    pub(super) fn len(&self) -> usize {
        self.entries.len()
    }
    pub(super) fn clear(&mut self) {
        self.dirty |= !self.entries.is_empty();
        self.entries.clear();
    }
    pub(super) fn get(&self, key: &str) -> Option<&Session> {
        self.entries.get(&digest(key))
    }
    pub(super) fn get_mut(&mut self, key: &str) -> Option<&mut Session> {
        self.dirty = true;
        self.entries.get_mut(&digest(key))
    }
    pub(super) fn contains_key(&self, key: &str) -> bool {
        self.get(key).is_some()
    }
    pub(super) fn insert(&mut self, key: String, session: Session) {
        self.dirty = true;
        self.entries.insert(digest(&key), session);
    }
    pub(super) fn remove(&mut self, key: &str) {
        self.remove_digest(&digest(key));
    }
    pub(super) fn remove_digest(&mut self, key: &str) {
        self.dirty |= self.entries.remove(key).is_some();
    }
    pub(super) fn retain(&mut self, predicate: impl FnMut(&String, &mut Session) -> bool) {
        let len = self.entries.len();
        self.entries.retain(predicate);
        self.dirty |= len != self.entries.len();
    }
    pub(super) fn iter(&self) -> impl Iterator<Item = (&String, &Session)> {
        self.entries.iter()
    }
    pub(super) fn values(&self) -> impl Iterator<Item = &Session> {
        self.entries.values()
    }
    #[cfg(test)]
    pub(super) fn values_mut(&mut self) -> impl Iterator<Item = &mut Session> {
        self.dirty = true;
        self.entries.values_mut()
    }
}
#[cfg(test)]
impl std::ops::Index<&String> for Sessions {
    type Output = Session;
    fn index(&self, key: &String) -> &Session {
        self.get(key).expect("session missing")
    }
}
