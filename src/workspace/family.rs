//! Ordinary originals, with no per-document database or registration step.
use super::*;
use large_files::{dir, open_file, subdir};
use rustix::fs::{AtFlags, Dir, RenameFlags, renameat, renameat_with, unlinkat};
use std::{fs::File, io::Read, os::unix::fs::MetadataExt};

pub const SPACE: &str = "Family";
pub const ROOT: &str = "Shared/Family";
pub const DOCUMENTS: &str = "Shared/Family/Files";

pub fn allowed(core: &Core, user: &str) -> bool {
    core.family_sharing() && core.active(user) && core.member_of(user, SPACE)
}

fn separate(plan: &Plan) -> Result<()> {
    for app in APPS {
        let name = subfolder(plan, *app).to_lowercase();
        let path = Path::new(&name);
        let shared = ROOT.to_lowercase();
        ensure!(
            !path.starts_with(&shared) && !Path::new(&shared).starts_with(path),
            "Family folders cannot overlap managed app storage"
        );
    }
    Ok(())
}

pub(super) fn check_plan(core: &Core, old: &Plan, new: &Plan) -> Result<()> {
    if !core.family_sharing() {
        return Ok(());
    }
    separate(new)?;
    if old.data != new.data {
        let path = projected_data(core.root(), old).join(ROOT);
        if path.try_exists()? {
            for entry in fs::read_dir(path)? {
                let entry = entry?;
                ensure!(
                    entry.file_name() == "Files"
                        && entry.file_type()?.is_dir()
                        && fs::read_dir(entry.path())?.next().is_none(),
                    "Move the shared Family folder before switching Originals"
                );
            }
        }
    }
    Ok(())
}

impl Workspace {
    pub fn family_file(&self, core: &Core, user: &str, folder: &str, name: &str) -> Result<File> {
        ensure!(
            !individual_owners() && valid(name) && folder.len() <= 4096,
            "invalid family stream"
        );
        let base = self.family_root(core, user)?;
        let directory = if folder.is_empty() {
            base
        } else {
            ensure!(folder.split('/').all(valid), "invalid path");
            subdir(&base, folder, false)?
        };
        let opened = open_file(&directory, name, false, false)?;
        ensure!(opened.metadata()?.nlink() == 1, "linked file");
        Ok(opened)
    }
    pub fn family_root(&self, core: &Core, user: &str) -> Result<File> {
        ensure!(allowed(core, user), "Family membership required");
        separate(&self.storage_plan)?;
        let base = dir(&data_path(core.root(), &self.storage_plan, true)?)?;
        subdir(&base, ROOT, true)
    }
}

#[derive(Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Request {
    pub op: String,
    notes_library: bool,
    folder: String,
    name: String,
    to: String,
    body: String,
    version: String,
}
fn valid(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 255
        && !name.starts_with('.')
        && !name.contains(['/', '\\'])
        && !name.chars().any(char::is_control)
}
fn note(name: &str) -> bool {
    name.to_ascii_lowercase().ends_with(".md")
}
// Older personal Notes revisions use content-addressed bodies in the app root.
// Keep them out of the shared Markdown library, including orphaned revisions.
fn managed_note(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(stem, extension)| {
        extension.eq_ignore_ascii_case("md")
            && stem.len() == 64
            && stem.bytes().all(|b| b.is_ascii_hexdigit())
    })
}
fn version(data: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(data))
}
fn read(folder: &File, name: &str) -> Result<Vec<u8>> {
    let file = open_file(folder, name, false, false)?;
    ensure!(file.metadata()?.nlink() == 1, "linked file");
    let mut bytes = vec![];
    file.take(crate::MAX_ITEM as u64 + 1)
        .read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= crate::MAX_ITEM, "too large");
    Ok(bytes)
}
pub(super) fn publish(
    folder: &File,
    name: &str,
    bytes: &[u8],
    expected: &str,
    individual: bool,
) -> Result<()> {
    if individual && !expected.is_empty() {
        // Keep the existing inode and owner when another family member edits a note.
        use std::io::{Seek, SeekFrom};
        let mut file = open_file(folder, name, true, false)?;
        let meta = file.metadata()?;
        ensure!(
            meta.nlink() == 1 && meta.gid() == rustix::process::getgid().as_raw(),
            "unexpected group or link"
        );
        file.try_lock()?;
        let mut original = Vec::new();
        (&mut file)
            .take(crate::MAX_ITEM as u64 + 1)
            .read_to_end(&mut original)?;
        ensure!(
            original.len() <= crate::MAX_ITEM && version(&original) == expected,
            "file changed"
        );
        let mut replace = |data: &[u8]| -> Result<()> {
            file.seek(SeekFrom::Start(0))?;
            file.write_all(data)?;
            file.set_len(data.len() as u64)?;
            files::sync_storage(&file)?;
            Ok(())
        };
        if let Err(err) = replace(bytes) {
            replace(&original)?;
            return Err(err);
        }
        return Ok(());
    }
    let tmp = format!(".hearth-{}", core::token()?);
    let mut stage = open_file(folder, &tmp, true, true)?;
    let result = (|| -> Result<()> {
        if individual {
            let meta = stage.metadata()?;
            ensure!(
                meta.uid() == rustix::process::getuid().as_raw()
                    && meta.gid() == rustix::process::getgid().as_raw(),
                "ownership unavailable"
            );
            rustix::fs::fchmod(&stage, rustix::fs::Mode::from_raw_mode(0o660))?;
            ensure!(
                stage.metadata()?.mode() & 0o777 == 0o660,
                "group access unavailable"
            );
        }
        stage.write_all(bytes)?;
        files::sync_storage(&stage)?;
        if expected.is_empty() {
            match renameat_with(folder, &tmp, folder, name, RenameFlags::NOREPLACE) {
                Ok(()) => (),
                Err(e)
                    if !individual
                        && (e == rustix::io::Errno::NOTSUP
                            || e == rustix::io::Errno::OPNOTSUPP
                            || e == rustix::io::Errno::NOSYS) =>
                {
                    // On SMB without exclusive rename, create only if absent.
                    let mut destination = open_file(folder, name, true, true)?;
                    destination.write_all(bytes)?;
                    files::sync_storage(&destination)?;
                    unlinkat(folder, &tmp, AtFlags::empty())?;
                }
                Err(e) => return Err(e.into()),
            }
        } else {
            ensure!(version(&read(folder, name)?) == expected, "file changed");
            renameat(folder, &tmp, folder, name)?;
        }
        files::sync_storage_directory_fd(folder)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = unlinkat(folder, &tmp, AtFlags::empty());
    }
    result
}

impl Request {
    pub fn run(self, workspace: &Workspace, core: &Core, user: &str, app: App) -> Result<Value> {
        ensure!(
            matches!(app, App::Files | App::Notes)
                && workspace.enabled.contains(&app)
                && core.app_allowed(user, app),
            "app unavailable"
        );
        ensure!(allowed(core, user), "Family membership required");
        if self.notes_library {
            ensure!(
                app == App::Notes && !individual_owners(),
                "Notes library unavailable"
            );
            separate(&workspace.storage_plan)?;
            let notes = subfolder(&workspace.storage_plan, App::Notes);
            let lower = notes.to_lowercase();
            for other in APPS.iter().filter(|app| **app != App::Notes) {
                let path = subfolder(&workspace.storage_plan, *other).to_lowercase();
                ensure!(
                    !Path::new(&lower).starts_with(&path) && !Path::new(&path).starts_with(&lower),
                    "Notes requires a separate folder"
                );
            }
            let base = dir(&data_path(core.root(), &workspace.storage_plan, true)?)?;
            return self.execute(subdir(&base, &notes, true)?, app, false);
        }
        if individual_owners() {
            separate(&workspace.storage_plan)?;
            let path = data_path(core.root(), &workspace.storage_plan, false)?
                .join(if app == App::Notes { DOCUMENTS } else { ROOT });
            let uid = core.system_uid(user).context("missing server identity")?;
            return crate::system_accounts::documents(user, uid, &path, app, self);
        }
        let root = workspace.family_root(core, user)?;
        let documents = subdir(&root, "Files", true)?;
        self.execute(if app == App::Files { root } else { documents }, app, false)
    }
    fn execute(self, base: File, app: App, individual: bool) -> Result<Value> {
        let folder = if self.folder.is_empty() {
            base
        } else {
            ensure!(self.folder.split('/').all(valid), "invalid folder");
            subdir(&base, &self.folder, false)?
        };
        let media = |name: &str| {
            ["Photos", "Music"]
                .iter()
                .any(|m| m.eq_ignore_ascii_case(name))
        };
        let readonly = app == App::Files && self.folder.split('/').next().is_some_and(media);
        ensure!(
            !readonly || matches!(self.op.as_str(), "read" | "list"),
            "media folder is read-only"
        );
        let visible = |name: &str| {
            valid(name)
                && (app == App::Files
                    || ((self.notes_library || note(name))
                        && !(self.notes_library && self.folder.is_empty() && managed_note(name))))
        };
        if self.op == "list" {
            let mut items = Vec::new();
            for row in Dir::read_from(&folder)? {
                let entry = row?;
                let Ok(name) = entry.file_name().to_str() else {
                    continue;
                };
                if !valid(name) {
                    continue;
                }
                let stat = rustix::fs::statat(&folder, name, AtFlags::SYMLINK_NOFOLLOW)?;
                use rustix::fs::FileType;
                let kind = FileType::from_raw_mode(stat.st_mode);
                let directory = kind == FileType::Directory;
                if directory
                    || (kind == FileType::RegularFile && stat.st_nlink == 1 && visible(name))
                {
                    ensure!(items.len() < 10000, "too many files");
                    items.push(json!({"name":name,"directory":directory,"size":stat.st_size}));
                }
            }
            return Ok(
                json!({"items":items,"readOnly":readonly,"stream":!individual && app==App::Files}),
            );
        }
        ensure!(
            if self.op == "mkdir" {
                valid(&self.name)
            } else {
                visible(&self.name)
            },
            "invalid file"
        );
        if app == App::Files && self.folder.is_empty() && self.op != "read" {
            ensure!(!media(&self.name) && !media(&self.to), "reserved folder");
        }
        match self.op.as_str() {
            "mkdir" if app == App::Files || self.notes_library => {
                rustix::fs::mkdirat(&folder, &self.name, rustix::fs::Mode::from_raw_mode(0o700))?;
                if individual {
                    let created = subdir(&folder, &self.name, false)?;
                    rustix::fs::fchmod(&created, rustix::fs::Mode::from_raw_mode(0o2770))?;
                }
                files::sync_storage_directory_fd(&folder)?;
            }
            "read" => {
                let data = read(&folder, &self.name)?;
                return Ok(json!({"body":BASE64_STANDARD.encode(&data),"version":version(&data)}));
            }
            "save" => {
                ensure!(
                    !self.notes_library || note(&self.name),
                    "Only Markdown files can be edited"
                );
                let bytes = BASE64_STANDARD.decode(self.body)?;
                ensure!(bytes.len() <= crate::MAX_ITEM, "too large");
                if note(&self.name) {
                    std::str::from_utf8(&bytes)?;
                }
                publish(&folder, &self.name, &bytes, &self.version, individual)?;
            }
            "rename" => {
                ensure!(
                    !self.notes_library || (note(&self.name) && note(&self.to)),
                    "Only Markdown files can be renamed here"
                );
                ensure!(visible(&self.to), "invalid destination");
                ensure!(
                    open_file(&folder, &self.name, false, false)?
                        .metadata()?
                        .nlink()
                        == 1,
                    "linked file"
                );
                renameat_with(
                    &folder,
                    &self.name,
                    &folder,
                    &self.to,
                    RenameFlags::NOREPLACE,
                )?;
                files::sync_storage_directory_fd(&folder)?;
            }
            _ => anyhow::bail!("unknown operation"),
        }
        Ok(json!({}))
    }
}

pub fn individual_owners() -> bool {
    crate::system_accounts::configured()
        && std::env::var_os("HEARTH_INDIVIDUAL_OWNERS").as_deref()
            == Some(std::ffi::OsStr::new("1"))
}

/// Called only after the broker has discarded privileged credentials.
pub fn worker() -> Result<()> {
    ensure!(
        rustix::process::getuid().as_raw() >= 1000,
        "unprivileged account required"
    );
    let root =
        PathBuf::from(std::env::var_os("HEARTH_FAMILY_ROOT").context("missing family path")?);
    let (requested, app, request): (PathBuf, App, Request) =
        serde_json::from_reader(std::io::stdin().take(8 * 1024 * 1024))?;
    ensure!(matches!(app, App::Files | App::Notes), "invalid request");
    let path = if app == App::Notes {
        root.join("Files")
    } else {
        root
    };
    ensure!(requested == path, "unexpected Family path");
    let base = dir(&path)?;
    let meta = base.metadata()?;
    ensure!(
        meta.gid() == rustix::process::getgid().as_raw() && meta.mode() & 0o007 == 0,
        "invalid Family folder"
    );
    let result = request.execute(base, app, true)?;
    serde_json::to_writer(std::io::stdout(), &result)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn individual_writes_preserve_the_inode_and_group() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let folder = File::open(tmp.path())?;
        publish(&folder, "Test.md", b"old", "", true)?;
        let before = tmp.path().join("Test.md").metadata()?;
        assert_eq!(before.mode() & 0o777, 0o660);
        publish(&folder, "Test.md", b"new", &version(b"old"), true)?;
        let after = tmp.path().join("Test.md").metadata()?;
        assert_eq!(
            (before.uid(), before.gid(), before.ino()),
            (after.uid(), after.gid(), after.ino())
        );
        assert_eq!(read(&folder, "Test.md")?, b"new");
        assert!(publish(&folder, "Test.md", b"clobber", "", true).is_err());
        Ok(())
    }
}
