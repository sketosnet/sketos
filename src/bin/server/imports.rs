//! Local admin picker. Directory names are resolved relative to mounted volumes,
//! never via an arbitrary absolute path supplied by the browser.
use super::{Failure, Input, Result, Service};
use hearth::workspace::large_files::Catalog;
use rustix::fs::{Dir, Mode, OFlags, open, openat};
use serde_json::{Value, json};
use std::{fs::File, os::unix::fs::MetadataExt, path::Path};

const FLAGS: OFlags = OFlags::RDONLY
    .union(OFlags::DIRECTORY)
    .union(OFlags::NOFOLLOW)
    .union(OFlags::CLOEXEC);
const UNAVAILABLE: &str = "Cannot read that folder. Check the drive connection and removable volume permissions on the server Mac.";
fn valid(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && !name.contains('/')
        && !name.chars().any(char::is_control)
}
fn open_folder(path: &str) -> Result<File> {
    let root = File::from(
        open("/Volumes", FLAGS, Mode::empty()).map_err(|_| Failure::Invalid(UNAVAILABLE))?,
    );
    if path.is_empty() {
        return Ok(root);
    }
    let mut current = root;
    let mut device = None;
    if path.len() > 4096
        || matches!(
            path.split('/').next(),
            Some("Recovery" | "Preboot" | "VM" | "Update")
        )
    {
        return Err(Failure::Forbidden);
    }
    for name in path.split('/') {
        if !valid(name) {
            return Err(Failure::Forbidden);
        }
        current = File::from(
            openat(&current, name, FLAGS, Mode::empty())
                .map_err(|_| Failure::Invalid(UNAVAILABLE))?,
        );
        let dev = current
            .metadata()
            .map_err(|_| Failure::Invalid(UNAVAILABLE))?
            .dev();
        if let Some(expected) = device {
            if expected != dev {
                return Err(Failure::Forbidden);
            }
        } else {
            // Only directly mounted local filesystems. Exclude the boot and data volumes.
            let flags = rustix::fs::fstatfs(&current)
                .map_err(|_| Failure::Invalid(UNAVAILABLE))?
                .f_flags;
            if flags & 0x1000 == 0
                || ["/", "/Volumes", "/System/Volumes/Data"]
                    .iter()
                    .any(|p| std::fs::metadata(p).is_ok_and(|m| m.dev() == dev))
            {
                return Err(Failure::Forbidden);
            }
            device = Some(dev);
        }
    }
    Ok(current)
}
fn browse(path: &str, folder: &File) -> Result<Value> {
    let mut dirs = Vec::new();
    let mut files = 0;
    let mut denied = false;
    let dev = folder
        .metadata()
        .map_err(|_| Failure::Invalid(UNAVAILABLE))?
        .dev();
    for entry in Dir::read_from(folder).map_err(|_| Failure::Invalid(UNAVAILABLE))? {
        let entry = entry.map_err(|_| Failure::Invalid(UNAVAILABLE))?;
        let Ok(name) = entry.file_name().to_str() else {
            continue;
        };
        if !valid(name) {
            continue;
        }
        let Ok(stat) = rustix::fs::statat(folder, name, rustix::fs::AtFlags::SYMLINK_NOFOLLOW)
        else {
            denied = true;
            continue;
        };
        if !path.is_empty() && stat.st_dev as u64 != dev {
            continue;
        }
        match rustix::fs::FileType::from_raw_mode(stat.st_mode) {
            rustix::fs::FileType::Directory => {
                if path.is_empty() {
                    match open_folder(name) {
                        Ok(_) => {}
                        Err(Failure::Forbidden) => continue,
                        Err(_) => {
                            denied = true;
                            continue;
                        }
                    }
                }
                dirs.push(name.to_owned());
            }
            rustix::fs::FileType::RegularFile => files += 1,
            _ => {}
        }
    }
    dirs.sort_by_cached_key(|n| n.to_lowercase());
    Ok(json!({"folders":dirs,"files":files,"denied":denied}))
}
impl Service {
    pub(super) fn drive_action(&self, p: Input) -> Result<Value> {
        let owner = self.core.admin();
        if p.operation == "files" {
            return Ok(Catalog::open(&self.core)?.drive_import_files(
                &p.ticket,
                p.id.unwrap_or(0)
                    .try_into()
                    .map_err(|_| Failure::Forbidden)?,
            )?);
        }
        let folder = open_folder(&p.name)?;
        let enabled = super::super::drive_import::permissions(self, owner);
        if p.operation == "browse" {
            let mut page = browse(&p.name, &folder)?;
            page["enabled"] = json!(enabled);
            return Ok(page);
        }
        if p.name.is_empty() || !matches!(p.operation.as_str(), "preview" | "copy") {
            return Err(Failure::Forbidden);
        }
        let source = Path::new("/Volumes").join(&p.name);
        let path = source.to_str().ok_or(Failure::Forbidden)?;
        let catalog = Catalog::open(&self.core)?;
        let preview = p.operation == "preview";
        if !preview {
            if !enabled.contains(&true) {
                return Err(Failure::Invalid(
                    "Enable at least one shared media library before importing.",
                ));
            }
            let meta = folder
                .metadata()
                .map_err(|_| Failure::Invalid(UNAVAILABLE))?;
            // Check the existing inventory's folder identity, even after a restart.
            let db = rusqlite::Connection::open_with_flags(
                catalog.database_path(),
                rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
            )
            .map_err(|_| Failure::Internal)?;
            let matches=db.query_row("SELECT EXISTS(SELECT 1 FROM drive_import_jobs j
                WHERE j.id=?1 AND j.source=?2 AND j.owner=?3 AND j.device=?4 AND j.inode=?5 AND j.preview=1 AND j.state='complete'
                AND NOT EXISTS(SELECT 1 FROM drive_import_jobs newer WHERE newer.source=j.source AND newer.rowid>j.rowid))",
                rusqlite::params![p.ticket,path,owner,meta.dev().to_string(),meta.ino().to_string()],|r|r.get::<_,bool>(0)).unwrap_or(false);
            if !matches {
                return Err(Failure::Invalid(
                    "Check the drive and run a fresh preview before importing.",
                ));
            }
        }
        if catalog.drive_import_status()?.iter().any(|j| {
            j["label"] == path
                && matches!(j["state"].as_str(), Some("queued" | "running" | "paused"))
        }) {
            return Err(Failure::Invalid(
                "This folder has an unfinished job. Resume or cancel it first.",
            ));
        }
        catalog
            .queue_drive_import(owner, path, preview)
            .map_err(|_| {
                Failure::Invalid("Choose a readable source outside Sketos’s Library and Originals.")
            })
    }
}

#[test]
fn import_folder_names() {
    for path in [
        "/",
        "../Users",
        "a/../b",
        "a//b",
        "hidden/.secret",
        "./a",
        "a\n",
    ] {
        assert!(!path.split('/').all(valid));
    }
    assert!("Backup Disk/Dad’s Photos".split('/').all(valid));
}
