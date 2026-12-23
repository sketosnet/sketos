//! Space tags live only in the Library. Paths are relative to Originals/Documents.
use super::*;
use large_files::{dir, open_file, subdir};
use rustix::fs::{AtFlags, Dir, FileType, Mode};
use std::{fs::File, io::Read, os::unix::fs::MetadataExt};

const ROOT: &str = "Documents";
const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS space_entries(id TEXT PRIMARY KEY,identity TEXT NOT NULL UNIQUE,path TEXT NOT NULL,missing INTEGER NOT NULL DEFAULT 0);
CREATE TABLE IF NOT EXISTS space_tags(entry TEXT REFERENCES space_entries(id),space TEXT NOT NULL,PRIMARY KEY(entry,space));";

fn separate(plan: &Plan) -> Result<()> {
    for app in APPS {
        let folder = subfolder(plan, *app);
        ensure!(
            !folder
                .split('/')
                .next()
                .unwrap_or_default()
                .eq_ignore_ascii_case(ROOT),
            "Documents is reserved for Spaces"
        );
    }
    Ok(())
}
pub(super) fn guard_plan(db: &Connection, old: &Plan, new: &Plan, reset: bool) -> Result<()> {
    if db.table_exists(None, "space_entries")? {
        separate(new)?;
        ensure!(
            (!reset && old.data == new.data)
                || !db.query_row("SELECT EXISTS(SELECT 1 FROM space_entries)", [], |r| r
                    .get::<_, bool>(0))?,
            "Spaces requires the current Originals folder and Library"
        );
    }
    Ok(())
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Request {
    op: String,
    id: String,
    space: String,
    name: String,
    description: Option<String>,
    apps: Option<BTreeSet<App>>,
    user: String,
    enabled: bool,
    body: String,
}

fn valid(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 255
        && !s.starts_with('.')
        && !s.contains(['/', '\\'])
        && !s.chars().any(char::is_control)
}
fn identity(file: &File, path: &str) -> Result<String> {
    let m = file.metadata()?;
    ensure!(
        m.is_dir() || (m.is_file() && m.nlink() == 1),
        "unsupported entry"
    );
    // Without birth time, never infer a move from an inode alone.
    let birth = m
        .created()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .filter(|t| !t.is_zero())
        .map(|t| t.as_nanos().to_string())
        .unwrap_or_else(|| format!("path:{path}"));
    Ok(format!("{}:{}:{}:{}", m.dev(), m.ino(), m.is_dir(), birth))
}
struct Entry {
    path: String,
    key: String,
    folder: bool,
    size: u64,
}
fn walk(base: &File, prefix: &str, entries: &mut Vec<Entry>, depth: usize) -> Result<()> {
    ensure!(depth < 64, "folder nesting limit");
    for row in Dir::read_from(base)? {
        let row = row?;
        let Ok(name) = row.file_name().to_str() else {
            continue;
        };
        if !valid(name) {
            continue;
        }
        let path = format!("{prefix}{name}");
        let stat = rustix::fs::statat(base, name, AtFlags::SYMLINK_NOFOLLOW)?;
        let file = match FileType::from_raw_mode(stat.st_mode) {
            FileType::Directory => subdir(base, name, false)?,
            FileType::RegularFile if stat.st_nlink == 1 => open_file(base, name, false, false)?,
            _ => continue,
        };
        ensure!(entries.len() < 10000 && path.len() <= 4096, "scan limit");
        let folder = file.metadata()?.is_dir();
        entries.push(Entry {
            key: identity(&file, &path)?,
            path: path.clone(),
            folder,
            size: file.metadata()?.len(),
        });
        if folder {
            walk(&file, &format!("{path}/"), entries, depth + 1)?;
        }
    }
    Ok(())
}
fn parent(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |p| p.0)
}
type Tags = BTreeSet<String>;
fn checked_open(
    root: &File,
    path: &str,
    keys: &BTreeMap<String, String>,
    folder: bool,
) -> Result<File> {
    let mut file = root.try_clone()?;
    let mut current = String::new();
    let mut parts = path.split('/').peekable();
    while let Some(name) = parts.next() {
        if !current.is_empty() {
            current.push('/');
        }
        current.push_str(name);
        file = if parts.peek().is_some() || folder {
            subdir(&file, name, false)?
        } else {
            open_file(&file, name, false, false)?
        };
        ensure!(
            keys.get(&current) == Some(&identity(&file, &current)?),
            "entry changed"
        );
    }
    Ok(file)
}
impl Request {
    pub fn affected_user(&self) -> Option<&str> {
        (self.op == "member").then_some(&self.user)
    }
    pub fn account(self, core: &mut Core, user: &str) -> Result<Value> {
        match self.op.as_str() {
            "list" => return Ok(json!({"spaces":core.spaces(user,false)})),
            "create" => {
                return Ok(
                    json!({"id":core.create_for_apps(user,&self.name,self.description.as_deref().unwrap_or(""),self.apps)?}),
                );
            }
            "enable-app" => {
                let apps = self.apps.context("choose an app")?;
                ensure!(apps.len() == 1, "choose one app");
                core.enable_space_app(user, &self.space, *apps.first().unwrap())?;
            }
            "delete" => core.delete_space(user, &self.space)?,
            "rename" => core.edit_for_apps(
                user,
                &self.space,
                &self.name,
                self.description.as_deref(),
                self.apps,
            )?,
            "member" => core.space_member(user, &self.space, &self.user, self.enabled)?,
            _ => anyhow::bail!("invalid directory operation"),
        }
        Ok(json!({}))
    }
    pub fn run(self, ws: &Workspace, core: &Core, user: &str) -> Result<Value> {
        ensure!(
            ws.enabled.contains(&App::Files) && core.app_allowed(user, App::Files),
            "Files unavailable"
        );
        separate(&ws.storage_plan)?;
        let admin = core.admin() == user;
        let base = dir(&data_path(core.root(), &ws.storage_plan, true)?)?;

        let db = connection(
            &meta_path(core.root(), &ws.storage_plan.meta, false)?.join(DATABASE),
            true,
        )?;
        if !db.table_exists(None, "space_entries")? || !db.table_exists(None, "space_tags")? {
            crate::workspace::write_queue::execute_batch(&db, SCHEMA)?;
        }
        let spaces = core.app_directory(user, true, App::Files);
        let visible: Tags = spaces
            .iter()
            .filter_map(|s| s["id"].as_str().map(String::from))
            .collect();
        // A missing indexed root may be disconnected. Never recreate it during a scan.
        let populated: bool =
            db.query_row("SELECT EXISTS(SELECT 1 FROM space_entries)", [], |r| {
                r.get(0)
            })?;
        let root = subdir(&base, ROOT, !populated)?;
        let mut entries = vec![];
        walk(&root, "", &mut entries, 0)?;
        let tx = crate::workspace::write_queue::transaction(&db)?;
        let mut known = tx
            .prepare("SELECT identity,id,path,missing FROM space_entries")?
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    (
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, bool>(3)?,
                    ),
                ))
            })?
            .collect::<rusqlite::Result<BTreeMap<_, _>>>()?;
        // The Core directory is authoritative, including after an interrupted
        // deletion or when the Library was offline. Disabled Spaces still exist.
        let ids = tx
            .prepare("SELECT DISTINCT space FROM space_tags")?
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for id in ids {
            if !core.has_space(&id) {
                tx.execute("DELETE FROM space_tags WHERE space=?", [id])?;
            }
        }
        let mut direct = BTreeMap::<String, Tags>::new();
        for row in tx
            .prepare("SELECT entry,space FROM space_tags")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        {
            let (entry, space) = row?;
            direct.entry(entry).or_default().insert(space);
        }
        let mut effective = BTreeMap::<String, Tags>::new();
        let mut keys = BTreeMap::new();
        let mut items = vec![];
        let mut target = None;
        for entry in entries {
            let Entry {
                path,
                key,
                folder,
                size,
            } = entry;
            let id = if let Some((id, old, missing)) = known.remove(&key) {
                if missing || old != path {
                    tx.execute(
                        "UPDATE space_entries SET path=?,missing=0 WHERE id=?",
                        params![path, id],
                    )?;
                }
                id
            } else {
                let id = core::token()?;
                tx.execute(
                    "INSERT INTO space_entries(id,identity,path) VALUES(?,?,?)",
                    params![id, key, path],
                )?;
                id
            };
            keys.insert(path.clone(), key);
            let inherited = effective.get(parent(&path)).cloned().unwrap_or_default();
            let explicit = direct.remove(&id).unwrap_or_default();
            let all: Tags = explicit.union(&inherited).cloned().collect();
            let allowed = (admin && all.is_empty()) || !all.is_disjoint(&visible);
            if allowed {
                if self.id == id {
                    target = Some((path.clone(), folder, all.clone()));
                }
                if self.op == "list" {
                    items.push(json!({"id":id,"path":path,"folder":folder,"size":size,"direct":explicit.intersection(&visible).collect::<Vec<_>>(),"inherited":inherited.intersection(&visible).collect::<Vec<_>>()}));
                }
            }
            if folder {
                effective.insert(path, all);
            }
        }
        let mut missing = vec![];
        for (id, path, absent) in known.into_values() {
            if !absent {
                tx.execute("UPDATE space_entries SET missing=1 WHERE id=?", [id])?;
            }
            if admin {
                missing.push(path);
            }
        }
        let response = match self.op.as_str() {
            "list" => json!({"spaces":spaces,"items":items,"missing":missing,"admin":admin}),
            "tag" => {
                let (path, _, all) = target.context("unavailable")?;
                ensure!(
                    visible.contains(&self.space)
                        && (admin
                            || self.enabled
                            || effective
                                .get(parent(&path))
                                .is_some_and(|tags| tags.contains(&self.space))
                            || all.iter().any(|s| s != &self.space)),
                    "invalid tag"
                );
                tx.execute(
                    if self.enabled {
                        "INSERT OR IGNORE INTO space_tags VALUES(?,?)"
                    } else {
                        "DELETE FROM space_tags WHERE entry=? AND space=?"
                    },
                    params![self.id, self.space],
                )?;
                json!({})
            }
            "read" => {
                let (path, folder, _) = target.context("unavailable")?;
                ensure!(!folder, "invalid file");
                let file = checked_open(&root, &path, &keys, false)?;
                let mut bytes = vec![];
                file.take(crate::MAX_ITEM as u64 + 1)
                    .read_to_end(&mut bytes)?;
                ensure!(bytes.len() <= crate::MAX_ITEM, "too large");
                json!({"body":BASE64_STANDARD.encode(bytes)})
            }
            "upload" | "mkdir" => {
                ensure!(
                    valid(&self.name) && visible.contains(&self.space),
                    "invalid destination"
                );
                let (base, path) = if self.id.is_empty() {
                    (root, self.name.clone())
                } else {
                    let (path, folder, all) = target.context("unavailable")?;
                    ensure!(folder && all.contains(&self.space), "invalid parent");
                    (
                        checked_open(&root, &path, &keys, true)?,
                        format!("{path}/{}", self.name),
                    )
                };
                ensure!(
                    path.len() <= 4096 && path.split('/').count() < 64 && keys.len() < 10000,
                    "scan limit"
                );
                let file = if self.op == "mkdir" {
                    rustix::fs::mkdirat(&base, &*self.name, Mode::from_raw_mode(0o700))?;
                    subdir(&base, &self.name, false)?
                } else {
                    let bytes = BASE64_STANDARD.decode(self.body)?;
                    ensure!(bytes.len() <= crate::MAX_ITEM, "too large");
                    family::publish(&base, &self.name, &bytes, "", false)?;
                    open_file(&base, &self.name, false, false)?
                };
                files::sync_storage_directory_fd(&base)?;
                if self.id.is_empty() {
                    let id = core::token()?;
                    tx.execute(
                        "INSERT INTO space_entries(id,identity,path) VALUES(?,?,?)",
                        params![id, identity(&file, &path)?, path],
                    )?;
                    tx.execute(
                        "INSERT INTO space_tags VALUES(?,?)",
                        params![id, self.space],
                    )?;
                }
                json!({})
            }
            _ => anyhow::bail!("unknown operation"),
        };
        tx.commit()?;
        Ok(response)
    }
}
