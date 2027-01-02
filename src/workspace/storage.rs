//! One local SQLite metadata catalog and one Data root with per-app subfolders.
use super::*;
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use std::{
    fs,
    io::Write,
    path::{Component, PathBuf},
    time::Duration,
};
use tempfile::NamedTempFile;

#[path = "usage.rs"]
mod usage;
pub use usage::StorageUsage;
#[path = "cleanup.rs"]
mod cleanup;
#[path = "family.rs"]
pub mod family;
#[path = "migration.rs"]
mod migration;
#[path = "spaces.rs"]
pub mod spaces;

#[path = "large_files.rs"]
pub mod large_files;

const APPS: &[App] = &[
    App::Files,
    App::Photos,
    App::Notes,
    App::People,
    App::Events,
    App::Tasks,
    App::Mail,
    App::Audiobooks,
];
const POINTER: &str = "storage-location.json";
const DATABASE: &str = "hearth.sqlite";
const MARKER: &str = "workspace-created";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Location {
    path: PathBuf,
    marker: String,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Plan {
    data: Option<Location>,
    meta: Option<Location>,
    subfolders: BTreeMap<App, String>,
}
fn app_name(app: App) -> &'static str {
    match app {
        App::Files => "files",
        App::Photos => "photos",
        App::Notes => "notes",
        App::People => "people",
        App::Events => "events",
        App::Tasks => "tasks",
        App::Mail => "mail",
        App::Music => "music",
        App::Audiobooks => "audiobooks",
        App::Finances => "finances",
    }
}
fn app_label(app: App) -> &'static str {
    match app {
        App::Files => "Files",
        App::Photos => "Photos",
        App::Notes => "Notes",
        App::People => "People",
        App::Events => "Events",
        App::Tasks => "Tasks",
        App::Mail => "Mail",
        App::Music => "Music",
        App::Audiobooks => "Audiobooks",
        App::Finances => "Finances",
    }
}
fn parse_app(value: &str) -> Result<App> {
    Ok(serde_json::from_value(json!(value))?)
}
fn private_dir(path: &Path, create: bool) -> Result<()> {
    if !path.try_exists()? && create {
        fs::create_dir(path)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
        }
        files::sync_storage_directory(path.parent().context("missing parent")?)?;
    }
    ensure!(
        path.symlink_metadata()?.is_dir(),
        "storage folder is unavailable or replaced"
    );
    Ok(())
}
fn valid_subfolder(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 256
        && !value.chars().any(char::is_control)
        && Path::new(value)
            .components()
            .all(|c| matches!(c, Component::Normal(_)))
}
fn local_filesystem(kind: u64, flags: u64) -> bool {
    #[cfg(target_os = "macos")]
    {
        let _ = kind;
        flags & 0x00001000 != 0
    } // MNT_LOCAL, sys/mount.h
    #[cfg(target_os = "linux")]
    {
        let _ = flags;
        matches!(
            kind,
            0xEF53
                | 0x9123683E
                | 0x58465342
                | 0x01021994
                | 0x794c7630
                | 0x2fc12fc1
                | 0x2011BAB0
                | 0x4d44
                | 0x5346544e
                | 0xf2f52010
        )
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        let _ = (kind, flags);
        false
    }
}
fn require_local(path: &Path) -> Result<()> {
    let stat = rustix::fs::statfs(path)?;
    #[cfg(target_os = "macos")]
    let local = local_filesystem(stat.f_type as u64, stat.f_flags as u64);
    #[cfg(target_os = "linux")]
    // Linux classifies supported local filesystems by their magic number, not
    // mount flags (whose signedness differs between statfs implementations).
    let local = local_filesystem(stat.f_type as u64, 0);
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    let local = false;
    ensure!(local, "Library must be on a supported local filesystem");
    Ok(())
}
fn location_marker(path: &Path, role: &str) -> PathBuf {
    path.join(format!(".hearth-{role}"))
}
impl Location {
    fn available(&self, role: &str) -> bool {
        self.path.symlink_metadata().is_ok_and(|m| m.is_dir())
            && files::read(&location_marker(&self.path, role), 256)
                .is_ok_and(|v| v == self.marker.as_bytes())
    }
}
fn select_location(path: &str, role: &str, instance: &str) -> Result<Location> {
    let path = Path::new(path);
    ensure!(
        path.is_absolute()
            && path.as_os_str().len() <= 4096
            && path
                .components()
                .all(|c| !matches!(c, Component::ParentDir)),
        "choose an absolute folder"
    );
    if !path.try_exists()? {
        let parent = path.parent().context("folder needs a parent")?;
        private_dir(parent, false)?;
        if role == "meta" {
            require_local(parent)?;
        }
        private_dir(path, true)?;
    }
    let path = fs::canonicalize(path)?;
    private_dir(&path, false)?;
    if role == "meta" {
        require_local(&path)?;
    }
    let probe = NamedTempFile::new_in(&path)?;
    files::sync_storage(probe.as_file())?;
    let marker_path = location_marker(&path, role);
    let marker = if marker_path.try_exists()? {
        let marker = String::from_utf8(files::read(&marker_path, 256)?)?;
        ensure!(
            marker.starts_with(&format!("{instance}:")),
            "folder belongs to another Sketos server"
        );
        marker
    } else {
        let marker = format!("{instance}:{}", core::token()?);
        files::write_original(&marker_path, marker.as_bytes())?;
        marker
    };
    Ok(Location { path, marker })
}
fn read_pointer(root: &Path) -> Result<Option<Location>> {
    let file = root.join(POINTER);
    if file.try_exists()? {
        Ok(Some(serde_json::from_slice(&files::read(&file, 8192)?)?))
    } else {
        Ok(None)
    }
}
fn meta_path(root: &Path, location: &Option<Location>, create: bool) -> Result<PathBuf> {
    let path = if let Some(location) = location {
        ensure!(
            location.available("meta"),
            "Library folder is unavailable or replaced"
        );
        location.path.clone()
    } else {
        let path = root.join("Meta");
        private_dir(&path, create)?;
        path
    };
    require_local(&path)?;
    Ok(path)
}
fn data_path(root: &Path, plan: &Plan, create: bool) -> Result<PathBuf> {
    if let Some(location) = &plan.data {
        ensure!(
            location.available("data"),
            "Data folder is unavailable or replaced"
        );
        Ok(location.path.clone())
    } else {
        let path = root.join("Data");
        private_dir(&path, create)?;
        Ok(path)
    }
}
fn projected_data(root: &Path, plan: &Plan) -> PathBuf {
    plan.data
        .as_ref()
        .map(|v| v.path.clone())
        .unwrap_or_else(|| root.join("Data"))
}
fn subfolder(plan: &Plan, app: App) -> String {
    plan.subfolders
        .get(&app)
        .cloned()
        .unwrap_or_else(|| app_label(app).into())
}
fn app_folder(root: &Path, plan: &Plan, app: App, create: bool) -> Result<PathBuf> {
    let mut path = data_path(root, plan, create)?;
    let folder = subfolder(plan, app);
    ensure!(valid_subfolder(&folder), "invalid app subfolder");
    for component in Path::new(&folder).components() {
        path.push(component);
        private_dir(&path, create)?;
    }
    Ok(path)
}
fn connection(path: &Path, write: bool) -> Result<Connection> {
    ensure!(
        path.symlink_metadata()?.is_file(),
        "Library database is missing or replaced"
    );
    let flags = if write {
        OpenFlags::SQLITE_OPEN_READ_WRITE
    } else {
        OpenFlags::SQLITE_OPEN_READ_ONLY
    };
    let db = Connection::open_with_flags(path, flags | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
    db.busy_timeout(Duration::from_secs(5))?;
    db.pragma_update(None, "foreign_keys", true)?;
    if write {
        let mode: String = db.pragma_query_value(None, "journal_mode", |r| r.get(0))?;
        if mode != "wal" {
            require_local(path.parent().context("missing Library folder")?)?;
            let mode: String = db.query_row("PRAGMA journal_mode=WAL", [], |r| r.get(0))?;
            ensure!(mode == "wal", "Could not enable concurrent Library reads");
        }
        db.pragma_update(None, "synchronous", "FULL")?;
    }
    Ok(db)
}
/// Before publishing or moving a single database file, fold committed WAL
/// pages into it and release the journal. SQLite refuses this while readers
/// still have a snapshot; the caller must leave the source in place on error.
fn seal_database(db: &Connection) -> Result<()> {
    let (busy, _, _): (i64, i64, i64) =
        db.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })?;
    ensure!(
        busy == 0,
        "Library checkpoint is busy. Retry the storage operation."
    );
    let mode: String = db.query_row("PRAGMA journal_mode=DELETE", [], |r| r.get(0))?;
    ensure!(mode == "delete", "Library journal is still in use");
    Ok(())
}
fn body_bytes(app: App, content: &Content) -> Result<Vec<u8>> {
    if app == App::Files || (app == App::Mail && content.field("format") == "eml") {
        Ok(BASE64_STANDARD.decode(&content.body)?)
    } else {
        Ok(content.body.as_bytes().to_vec())
    }
}
fn body_name(app: App, content: &Content, bytes: &[u8]) -> Result<String> {
    let hash: String = crate::digest(bytes)?
        .iter()
        .map(|v| format!("{v:02x}"))
        .collect();
    let extension = if app == App::Notes {
        "md"
    } else if app == App::Files || (app == App::Mail && content.field("format") == "eml") {
        content
            .title
            .rsplit('.')
            .next()
            .filter(|v| {
                !v.is_empty() && v.len() <= 10 && v.bytes().all(|b| b.is_ascii_alphanumeric())
            })
            .unwrap_or("bin")
    } else {
        "txt"
    };
    Ok(format!("{hash}.{}", extension.to_ascii_lowercase()))
}
const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS settings(key TEXT PRIMARY KEY,value TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS apps(app TEXT PRIMARY KEY,status INTEGER NOT NULL CHECK(status IN(0,1)));
CREATE TABLE IF NOT EXISTS resources(id TEXT PRIMARY KEY,app TEXT NOT NULL,owner TEXT NOT NULL,archived INTEGER NOT NULL,assignment_cleared INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS readers(resource TEXT NOT NULL REFERENCES resources(id),person TEXT NOT NULL,PRIMARY KEY(resource,person));
CREATE TABLE IF NOT EXISTS revisions(resource TEXT NOT NULL REFERENCES resources(id),number INTEGER NOT NULL,at INTEGER NOT NULL,actor TEXT NOT NULL,operation TEXT NOT NULL,title TEXT NOT NULL,body_file TEXT NOT NULL,PRIMARY KEY(resource,number));
CREATE TABLE IF NOT EXISTS revision_fields(resource TEXT NOT NULL,revision INTEGER NOT NULL,name TEXT NOT NULL,value TEXT NOT NULL,PRIMARY KEY(resource,revision,name),FOREIGN KEY(resource,revision) REFERENCES revisions(resource,number));
PRAGMA user_version=1;";
impl Workspace {
    fn empty(instance: &str) -> Self {
        Self {
            format: FORMAT.into(),
            instance: instance.into(),
            enabled: BTreeSet::new(),
            disabled: BTreeSet::new(),
            items: BTreeMap::new(),
            storage_plan: Plan::default(),
        }
    }
    // The media hot path needs fresh policy, not every resource and revision body.
    pub fn app_enabled(core: &Core, app: App) -> Result<bool> {
        core.check_identity()?;
        let (workspace, _) = Self::open_header(core.root(), core.instance())?;
        Ok(workspace.enabled.contains(&app))
    }
    /// Filesystem-backed apps require the storage plan and lifecycle state only.
    /// Never save this view as a resource snapshot.
    pub fn open_filesystem(core: &Core) -> Result<Self> {
        core.check_identity()?;
        Ok(Self::open_header(core.root(), core.instance())?.0)
    }
    pub fn save_app_states(&self, core: &Core) -> Result<()> {
        core.check_identity()?;
        migration::ensure_idle(core.root())?;
        let (current, existing) = Self::open_header(core.root(), core.instance())?;
        ensure!(
            current.storage_plan == self.storage_plan,
            "Storage configuration changed"
        );
        ensure!(
            self.enabled.is_disjoint(&self.disabled),
            "Conflicting app state"
        );
        if existing.is_none() {
            return self.save(core);
        }
        drop(existing);
        let meta = meta_path(core.root(), &self.storage_plan.meta, false)?;
        let db = connection(&meta.join(DATABASE), true)?;
        let tx = crate::workspace::write_queue::transaction(&db)?;
        ensure!(
            tx.query_row("SELECT value FROM settings WHERE key='instance'", [], |r| r
                .get::<_, String>(0))?
                == self.instance,
            "Library belongs to another server"
        );
        tx.execute("DELETE FROM apps", [])?;
        for app in &self.enabled {
            tx.execute("INSERT INTO apps VALUES(?,1)", [app_name(*app)])?;
        }
        for app in &self.disabled {
            tx.execute("INSERT INTO apps VALUES(?,0)", [app_name(*app)])?;
        }
        tx.commit()?;
        Ok(())
    }
    fn open_header(root: &Path, instance: &str) -> Result<(Self, Option<Connection>)> {
        migration::recover(root, instance)?;
        let pointer = read_pointer(root)?;
        let expected = root.join(MARKER).try_exists()?;
        let projected = pointer
            .as_ref()
            .map(|v| v.path.clone())
            .unwrap_or_else(|| root.join("Meta"));
        if !projected.join(DATABASE).try_exists()? {
            ensure!(
                !expected && pointer.is_none(),
                "Library database is missing"
            );
            return Ok((Self::empty(instance), None));
        }
        let meta = meta_path(root, &pointer, false)?;
        let db = connection(&meta.join(DATABASE), false)?;
        ensure!(
            db.pragma_query_value::<u32, _>(None, "user_version", |r| r.get(0))? == 1,
            "unsupported Library database"
        );
        let stored: String =
            db.query_row("SELECT value FROM settings WHERE key='instance'", [], |r| {
                r.get(0)
            })?;
        ensure!(stored == instance, "Library belongs to another server");
        let mut workspace = Self::empty(instance);
        let plan: String =
            db.query_row("SELECT value FROM settings WHERE key='plan'", [], |r| {
                r.get(0)
            })?;
        workspace.storage_plan = serde_json::from_str(&plan)?;
        ensure!(
            workspace
                .storage_plan
                .subfolders
                .values()
                .all(|v| valid_subfolder(v)),
            "invalid app subfolder"
        );
        ensure!(
            workspace.storage_plan.meta == pointer,
            "Library location does not match configuration"
        );
        for row in db
            .prepare("SELECT app,status FROM apps")?
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, bool>(1)?)))?
        {
            let (app, enabled) = row?;
            let app = parse_app(&app)?;
            if enabled {
                workspace.enabled.insert(app);
            } else {
                workspace.disabled.insert(app);
            }
        }
        Ok((workspace, Some(db)))
    }
    pub(super) fn open_sql(root: &Path, instance: &str, hydrate: bool) -> Result<Self> {
        let (mut workspace, db) = Self::open_header(root, instance)?;
        let Some(db) = db else { return Ok(workspace) };
        for row in db
            .prepare("SELECT id,app,owner,archived,assignment_cleared FROM resources")?
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, bool>(3)?,
                    r.get::<_, bool>(4)?,
                ))
            })?
        {
            let (id, app, owner, archived, assignment_cleared) = row?;
            ensure!(workspace.items.len() < 2048, "too many resources");
            workspace.items.insert(
                id,
                Item {
                    app: parse_app(&app)?,
                    owner,
                    archived,
                    assignment_cleared,
                    readers: BTreeSet::new(),
                    versions: Vec::new(),
                },
            );
        }
        for row in db
            .prepare("SELECT resource,person FROM readers")?
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
        {
            let (id, person) = row?;
            workspace
                .items
                .get_mut(&id)
                .context("unknown shared resource")?
                .readers
                .insert(person);
        }
        let mut fields: BTreeMap<(String, usize), BTreeMap<String, String>> = BTreeMap::new();
        for row in db
            .prepare("SELECT resource,revision,name,value FROM revision_fields")?
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, u32>(1)? as usize,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                ))
            })?
        {
            let (id, rev, name, value) = row?;
            fields.entry((id, rev)).or_default().insert(name, value);
        }
        let mut loaded = 0;
        for row in db.prepare("SELECT resource,number,at,actor,operation,title,body_file FROM revisions ORDER BY resource,number")?.query_map([],|r|Ok((r.get::<_,String>(0)?,r.get::<_,u32>(1)? as usize,r.get::<_,i64>(2)?,r.get::<_,String>(3)?,r.get::<_,String>(4)?,r.get::<_,String>(5)?,r.get::<_,String>(6)?)))? {
            let (id,number,at,actor,op,title,name)=row?;
            let item=workspace.items.get_mut(&id).context("unknown resource revision")?;
            ensure!(number==item.versions.len()+1&&number<=256,"invalid revision order");
            let mut content=Content {title,body:String::new(),fields:fields.remove(&(id,number)).unwrap_or_default()};
            ensure!(name.len()<=80&&name.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'.'),"invalid body filename");
            if hydrate {
                let path=app_folder(root,&workspace.storage_plan,item.app,false)?.join(&name);
                let bytes=files::read(&path,crate::MAX_ITEM)?;loaded+=bytes.len();ensure!(loaded<=MAX_SNAPSHOT,"workspace capacity exceeded");
                ensure!(body_name(item.app,&content,&bytes)?==name,"original file was changed outside Sketos");
                content.body=if item.app==App::Files || (item.app==App::Mail&&content.field("format")=="eml") {BASE64_STANDARD.encode(bytes)} else {String::from_utf8(bytes)?};
            }
            item.versions.push(Revision {at:u64::try_from(at)?,actor,op,content});
        }
        workspace.check(instance)?;
        Ok(workspace)
    }
    pub(super) fn publish_sql(&self, root: &Path) -> Result<()> {
        migration::ensure_idle(root)?;
        let current = read_pointer(root)?;
        let target = meta_path(root, &self.storage_plan.meta, true)?;
        let file = target.join(DATABASE);
        let existing = file.try_exists()?;
        ensure!(
            existing || current != self.storage_plan.meta || !root.join(MARKER).try_exists()?,
            "refusing to replace a missing Library database"
        );
        let mut bodies = BTreeMap::new();
        for (id, item) in &self.items {
            let folder = app_folder(root, &self.storage_plan, item.app, true)?;
            for (index, revision) in item.versions.iter().enumerate() {
                let bytes = body_bytes(item.app, &revision.content)?;
                let name = body_name(item.app, &revision.content, &bytes)?;
                let path = folder.join(&name);
                if path.try_exists()? {
                    ensure!(
                        files::read(&path, crate::MAX_ITEM)? == bytes,
                        "original file was modified"
                    );
                } else {
                    files::write_original(&path, &bytes)?;
                }
                bodies.insert((id.clone(), index + 1), name);
            }
        }
        let stage = if existing {
            None
        } else {
            Some(NamedTempFile::new_in(&target)?)
        };
        let db_path = stage.as_ref().map(|v| v.path()).unwrap_or(&file);
        let db = connection(db_path, true)?;
        if existing {
            ensure!(
                db.pragma_query_value::<u32, _>(None, "user_version", |r| r.get(0))? == 1,
                "unsupported Library database"
            );
            let owner: Option<String> = db
                .query_row("SELECT value FROM settings WHERE key='instance'", [], |r| {
                    r.get(0)
                })
                .optional()?;
            ensure!(
                owner.as_deref() == Some(&self.instance),
                "Library belongs to another server"
            );
        }
        crate::workspace::write_queue::execute_batch(&db,SCHEMA)?;
        let tx = crate::workspace::write_queue::transaction(&db)?;
        tx.execute_batch("DELETE FROM revision_fields;DELETE FROM revisions;DELETE FROM readers;DELETE FROM resources;DELETE FROM apps;DELETE FROM settings;")?;
        tx.execute(
            "INSERT INTO settings VALUES('instance',?1)",
            [&self.instance],
        )?;
        tx.execute(
            "INSERT INTO settings VALUES('plan',?1)",
            [serde_json::to_string(&self.storage_plan)?],
        )?;
        for app in &self.enabled {
            tx.execute("INSERT INTO apps VALUES(?1,1)", [app_name(*app)])?;
        }
        for app in &self.disabled {
            tx.execute("INSERT INTO apps VALUES(?1,0)", [app_name(*app)])?;
        }
        for (id, item) in &self.items {
            tx.execute(
                "INSERT INTO resources VALUES(?1,?2,?3,?4,?5)",
                params![
                    id,
                    app_name(item.app),
                    item.owner,
                    item.archived,
                    item.assignment_cleared
                ],
            )?;
            for reader in &item.readers {
                tx.execute("INSERT INTO readers VALUES(?1,?2)", params![id, reader])?;
            }
            for (index, rev) in item.versions.iter().enumerate() {
                let number = index + 1;
                tx.execute(
                    "INSERT INTO revisions VALUES(?1,?2,?3,?4,?5,?6,?7)",
                    params![
                        id,
                        number as u32,
                        i64::try_from(rev.at)?,
                        rev.actor,
                        rev.op,
                        rev.content.title,
                        bodies[&(id.clone(), number)]
                    ],
                )?;
                for (name, value) in &rev.content.fields {
                    tx.execute(
                        "INSERT INTO revision_fields VALUES(?1,?2,?3,?4)",
                        params![id, number as u32, name, value],
                    )?;
                }
            }
        }
        #[cfg(test)]
        files::fault(false)?;
        tx.commit()?;
        if stage.is_some() {
            seal_database(&db)?;
        }
        drop(db);
        if let Some(stage) = stage {
            files::publish(stage, &file)?;
        }
        if current != self.storage_plan.meta {
            let mut stage = NamedTempFile::new_in(root)?;
            if let Some(location) = &self.storage_plan.meta {
                stage.write_all(&serde_json::to_vec(location)?)?;
                stage.as_file().sync_all()?;
                stage.persist(root.join(POINTER))?;
            } else if root.join(POINTER).try_exists()? {
                fs::remove_file(root.join(POINTER))?;
            }
            core::sync_published(root)?;
        }
        if !root.join(MARKER).try_exists()? {
            files::write(&root.join(MARKER), self.instance.as_bytes())?;
        }
        core::sync_published(&target)?;
        Ok(())
    }
    pub fn configure_app_folder(&mut self, core: &Core, app: App, folder: &str) -> Result<()> {
        let mut folders = self.storage_plan.subfolders.clone();
        folders.insert(app, folder.to_owned());
        self.configure_storage_plan(core, None, None, Some(folders))
    }
    pub fn configure_storage_plan(
        &mut self,
        core: &Core,
        data: Option<&str>,
        meta: Option<&str>,
        folders: Option<BTreeMap<App, String>>,
    ) -> Result<()> {
        self.configure_plan(core, data, meta, folders, false)
    }
    pub fn reset_storage_plan(
        &mut self,
        core: &Core,
        data: Option<&str>,
        meta: Option<&str>,
        folders: Option<BTreeMap<App, String>>,
    ) -> Result<()> {
        self.configure_plan(core, data, meta, folders, true)
    }
    fn configure_plan(
        &mut self,
        core: &Core,
        data: Option<&str>,
        meta: Option<&str>,
        folders: Option<BTreeMap<App, String>>,
        reset: bool,
    ) -> Result<()> {
        if let Some(current) = &self.storage_plan.data
            && !current.available("data")
            && data.is_none_or(|path| Path::new(path) == current.path)
        {
            anyhow::bail!("configured Data folder is unavailable; reconnect it before saving");
        }
        let mut next = self.storage_plan.clone();
        if let Some(path) = data {
            next.data = if path.trim().is_empty() || Path::new(path) == core.root().join("Data") {
                None
            } else {
                Some(select_location(path, "data", core.instance()).context("Data folder")?)
            };
        }
        if let Some(path) = meta {
            next.meta = if path.trim().is_empty() || Path::new(path) == core.root().join("Meta") {
                None
            } else {
                Some(select_location(path, "meta", core.instance()).context("Library folder")?)
            };
        }
        if let Some(folders) = folders {
            for folder in folders.values() {
                ensure!(valid_subfolder(folder), "choose relative app subfolders");
            }
            next.subfolders = folders;
        }
        let data = projected_data(core.root(), &next);
        family::check_plan(core, &self.storage_plan, &next)?;
        let meta = next
            .meta
            .as_ref()
            .map(|v| v.path.clone())
            .unwrap_or_else(|| core.root().join("Meta"));
        ensure!(
            !meta.starts_with(&data) && !data.starts_with(&meta),
            "Data and Library folders must be separate"
        );
        let old_database = meta_path(core.root(), &self.storage_plan.meta, true)?.join(DATABASE);
        if (reset || next != self.storage_plan) && old_database.try_exists()? {
            let db = connection(&old_database, false)?;
            if db.table_exists(None, "photo_shared")?
                && db.query_row("SELECT EXISTS(SELECT 1 FROM photo_shared)", [], |r| {
                    r.get::<_, bool>(0)
                })?
            {
                ensure!(
                    !reset
                        && next.data == self.storage_plan.data
                        && subfolder(&next, App::Photos)
                            == subfolder(&self.storage_plan, App::Photos),
                    "Shared Photos requires its existing Originals folder"
                );
                let photos = subfolder(&next, App::Photos).to_lowercase();
                for app in APPS.iter().filter(|app| **app != App::Photos) {
                    let path = subfolder(&next, *app).to_lowercase();
                    ensure!(
                        !Path::new(&photos).starts_with(&path)
                            && !Path::new(&path).starts_with(&photos),
                        "Shared Photos requires a separate folder"
                    );
                }
            }
            drop(db);
            spaces::guard_plan(
                &connection(&old_database, false)?,
                &self.storage_plan,
                &next,
                reset,
            )?;
            large_files::guard_moving(&connection(&old_database, false)?)?;
        }
        if !reset && next != self.storage_plan && old_database.try_exists()? {
            migration::start(
                core.root(),
                &self.instance,
                &self.storage_plan,
                &next,
                &self.items,
            )?;
            self.storage_plan = next;
            return Ok(());
        }
        self.storage_plan = next;
        self.save(core)?;
        if reset {
            large_files::clear(&connection(
                &meta_path(core.root(), &self.storage_plan.meta, false)?.join(DATABASE),
                true,
            )?)?;
        }
        Ok(())
    }
    pub fn pending_storage_cleanup(core: &Core) -> Result<usize> {
        core.check_identity()?;
        cleanup::pending(core.root(), core.instance())
    }
    pub fn retry_storage_cleanup(core: &Core) -> Result<()> {
        core.check_identity()?;
        cleanup::retry(core.root(), core.instance())
    }
    pub fn stored_storage_report(core: &Core) -> Result<Value> {
        core.check_identity()?;
        let workspace = Self::open_sql(core.root(), core.instance(), false)?;
        let plan = &workspace.storage_plan;
        let data = projected_data(core.root(), plan);
        let meta = plan
            .meta
            .as_ref()
            .map(|v| v.path.clone())
            .unwrap_or_else(|| core.root().join("Meta"));
        let available = plan.data.as_ref().is_none_or(|v| v.available("data"));
        let apps:Vec<_>=APPS.iter().map(|app| {let folder=subfolder(plan,*app);json!({"app":app,"name":app_label(*app),"subfolder":folder,"path":data.join(&folder),"items":workspace.items.values().filter(|item|item.app==*app).count(),"available":available})}).collect();
        Ok(
            json!({"cleanup_pending":cleanup::pending(core.root(),core.instance())?,"data":data,"meta":meta,"default_data":core.root().join("Data"),"default_meta":core.root().join("Meta"),"database":meta.join(DATABASE),"data_configured":plan.data.is_some(),"meta_configured":plan.meta.is_some(),"available":available,"apps":apps}),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn note(db: &mut Workspace, body: &str) -> String {
        db.enabled.insert(App::Notes);
        db.change(
            App::Notes,
            "alex",
            "save",
            Change {
                op: core::token().unwrap(),
                data: Some(Content {
                    title: "Garden".into(),
                    body: body.into(),
                    fields: BTreeMap::new(),
                }),
                ..Default::default()
            },
        )
        .unwrap()["id"]
            .as_str()
            .unwrap()
            .into()
    }
    #[test]
    fn app_check_reads_current_policy_without_opening_unrelated_bodies() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().join("core");
        Core::initialize(&root)?;
        let core = Core::open(&root)?;
        let mut workspace = Workspace::open(&core)?;
        note(&mut workspace, "Original Markdown");
        workspace.enabled.insert(App::Photos);
        workspace.save(&core)?;
        let file = fs::read_dir(root.join("Data/Notes"))?
            .next()
            .unwrap()?
            .path();
        fs::rename(file, root.join("offline-note"))?;
        assert!(Workspace::open(&core).is_err());
        assert!(Workspace::app_enabled(&core, App::Photos)?);
        let db = connection(&root.join("Meta/hearth.sqlite"), true)?;
        crate::workspace::write_queue::execute(&db,"UPDATE apps SET status=0 WHERE app='photos'", [])?;
        assert!(!Workspace::app_enabled(&core, App::Photos)?);
        Ok(())
    }
    #[test]
    fn sqlite_stores_metadata_and_originals_use_simple_app_paths() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().join("core");
        Core::initialize(&root)?;
        let core = Core::open(&root)?;
        let mut ws = Workspace::open(&core)?;
        let id = note(&mut ws, "Original Markdown");
        ws.save(&core)?;
        let db = connection(&root.join("Meta/hearth.sqlite"), false)?;
        assert_eq!(
            db.query_row("SELECT title FROM revisions", [], |r| r.get::<_, String>(0))?,
            "Garden"
        );
        assert_eq!(
            db.query_row("SELECT owner FROM resources", [], |r| r.get::<_, String>(0))?,
            "alex"
        );
        let file = fs::read_dir(root.join("Data/Notes"))?
            .next()
            .unwrap()?
            .path();
        assert_eq!(fs::read_to_string(&file)?, "Original Markdown");
        drop(db);
        #[cfg(unix)]
        let inodes = {
            use std::os::unix::fs::MetadataExt;
            (
                fs::metadata(&file)?.ino(),
                fs::metadata(root.join("Meta/hearth.sqlite"))?.ino(),
            )
        };
        let data = tmp.path().join("Originals");
        let meta = tmp.path().join("Library");
        ws.configure_storage_plan(
            &core,
            Some(data.to_str().unwrap()),
            Some(meta.to_str().unwrap()),
            Some(BTreeMap::from([(App::Notes, "Writing/Notes".into())])),
        )?;
        assert!(meta.join(DATABASE).exists());
        assert!(!meta.join("notes.sqlite").exists());
        assert!(!file.try_exists()?);
        assert!(!root.join("Meta/hearth.sqlite").try_exists()?);
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            assert_eq!(
                fs::metadata(data.join("Writing/Notes").join(file.file_name().unwrap()))?.ino(),
                inodes.0
            );
            assert_eq!(fs::metadata(meta.join(DATABASE))?.ino(), inodes.1);
        }
        let ws = Workspace::open(&core)?;
        assert_eq!(ws.note("alex", &id)?.0.body, "Original Markdown");
        let report = Workspace::stored_storage_report(&core)?;
        assert_eq!(report["data"], json!(fs::canonicalize(&data)?));
        assert!(data.join("Writing/Notes").exists());
        for folder in ["../outside", "/absolute", "."] {
            assert!(!valid_subfolder(folder));
        }
        Ok(())
    }
    #[test]
    fn interrupted_move_resumes_and_app_moves_preserve_other_settings() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().join("core");
        Core::initialize(&root)?;
        let core = Core::open(&root)?;
        let mut ws = Workspace::open(&core)?;
        let first = note(&mut ws, "First body");
        let second = note(&mut ws, "Second body");
        ws.save(&core)?;
        fs::write(
            root.join("Data/Notes/unrelated.txt"),
            "Keep this untracked file",
        )?;
        let data = tmp.path().join("Originals");
        let meta = tmp.path().join("Library");
        migration::FAIL_MOVE_FILE.set(true);
        assert!(
            ws.configure_storage_plan(
                &core,
                Some(data.to_str().unwrap()),
                Some(meta.to_str().unwrap()),
                None
            )
            .is_err()
        );
        assert!(root.join("storage-move.json").exists());
        assert!(ws.save(&core).is_err());
        let mut ws = Workspace::open(&core)?;
        assert_eq!(ws.note("alex", &first)?.0.body, "First body");
        assert_eq!(ws.note("alex", &second)?.0.body, "Second body");
        assert!(!root.join("storage-move.json").exists());
        assert!(!root.join("Meta/hearth.sqlite").exists());
        assert_eq!(
            fs::read_to_string(root.join("Data/Notes/unrelated.txt"))?,
            "Keep this untracked file"
        );
        assert_eq!(fs::read_dir(root.join("Data/Notes"))?.count(), 1);
        ws.configure_app_folder(&core, App::Files, "Documents")?;
        ws.configure_app_folder(&core, App::Notes, "Journal")?;
        let report = Workspace::stored_storage_report(&core)?;
        assert_eq!(report["data"], json!(fs::canonicalize(&data)?));
        assert_eq!(report["meta"], json!(fs::canonicalize(&meta)?));
        assert_eq!(subfolder(&ws.storage_plan, App::Files), "Documents");
        assert_eq!(subfolder(&ws.storage_plan, App::Notes), "Journal");
        assert!(!data.join("Notes").exists());
        assert_eq!(fs::read_dir(data.join("Journal"))?.count(), 2);
        assert_eq!(
            Workspace::open(&core)?.note("alex", &first)?.0.body,
            "First body"
        );
        assert!(
            ws.configure_app_folder(&core, App::Notes, "../escape")
                .is_err()
        );
        let second_meta = tmp.path().join("Second Library");
        migration::FAIL_MOVE_DATABASE.set(true);
        assert!(
            ws.configure_storage_plan(&core, None, Some(second_meta.to_str().unwrap()), None)
                .is_err()
        );
        assert!(!meta.join(DATABASE).exists());
        assert!(root.join("storage-move.json").exists());
        let mut ws = Workspace::open(&core)?;
        assert_eq!(ws.note("alex", &first)?.0.body, "First body");
        assert_eq!(
            Workspace::stored_storage_report(&core)?["meta"],
            json!(fs::canonicalize(&second_meta)?)
        );
        let third_meta = tmp.path().join("Third Library");
        files::FAIL_AFTER_RENAME.set(Some(true));
        assert!(
            ws.configure_storage_plan(&core, None, Some(third_meta.to_str().unwrap()), None)
                .is_err()
        );
        assert!(root.join("storage-move.json").exists());
        let ws = Workspace::open(&core)?;
        assert_eq!(ws.note("alex", &second)?.0.body, "Second body");
        assert!(!root.join("storage-move.json").exists());
        assert_eq!(
            Workspace::stored_storage_report(&core)?["meta"],
            json!(fs::canonicalize(third_meta)?)
        );
        Ok(())
    }
    #[test]
    fn moving_out_of_nested_test_folders_removes_empty_sources() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().join("core");
        Core::initialize(&root)?;
        let core = Core::open(&root)?;
        let mut ws = Workspace::open(&core)?;
        note(&mut ws, "Body");
        ws.save(&core)?;
        let data = tmp.path().join("Originals");
        let meta = tmp.path().join("Library");
        ws.configure_storage_plan(
            &core,
            Some(data.to_str().unwrap()),
            Some(meta.to_str().unwrap()),
            None,
        )?;
        let test_data = data.join("test");
        let test_meta = meta.join("test");
        ws.configure_storage_plan(
            &core,
            Some(test_data.to_str().unwrap()),
            Some(test_meta.to_str().unwrap()),
            None,
        )?;
        ws.configure_storage_plan(
            &core,
            Some(data.to_str().unwrap()),
            Some(meta.to_str().unwrap()),
            None,
        )?;
        assert!(!test_data.exists(), "old Originals test directory remains");
        assert!(!test_meta.exists(), "old Library test directory remains");
        Ok(())
    }
    #[test]
    fn failed_empty_folder_cleanup_is_persisted_and_retried() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().join("core");
        Core::initialize(&root)?;
        let core = Core::open(&root)?;
        let mut ws = Workspace::open(&core)?;
        let id = note(&mut ws, "Body");
        ws.save(&core)?;
        let data = tmp.path().join("Originals");
        let meta = tmp.path().join("Library");
        ws.configure_storage_plan(
            &core,
            Some(data.to_str().unwrap()),
            Some(meta.to_str().unwrap()),
            None,
        )?;
        let test_data = data.join("test");
        let test_meta = meta.join("test");
        ws.configure_storage_plan(
            &core,
            Some(test_data.to_str().unwrap()),
            Some(test_meta.to_str().unwrap()),
            None,
        )?;
        cleanup::FAIL_REMOVE_ONCE.set(true);
        ws.configure_storage_plan(
            &core,
            Some(data.to_str().unwrap()),
            Some(meta.to_str().unwrap()),
            None,
        )?;
        assert!(root.join("storage-cleanup.json").exists());
        assert!(!root.join("storage-move.json").exists());
        assert!(test_data.exists() || test_meta.exists());
        assert!(cleanup::pending(core.root(), core.instance())? > 0);
        // Empty-folder cleanup must not block ordinary writes to the moved library.
        let next = note(&mut ws, "New body");
        ws.save(&core)?;
        Workspace::retry_storage_cleanup(&core)?;
        assert!(!test_data.exists());
        assert!(!test_meta.exists());
        assert!(!root.join("storage-cleanup.json").exists());
        let ws = Workspace::open(&core)?;
        assert_eq!(ws.note("alex", &id)?.0.body, "Body");
        assert_eq!(ws.note("alex", &next)?.0.body, "New body");
        Ok(())
    }
    #[test]
    fn deferred_cleanup_never_removes_a_reused_active_folder() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().join("core");
        Core::initialize(&root)?;
        let core = Core::open(&root)?;
        let mut ws = Workspace::open(&core)?;
        let id = note(&mut ws, "Keep me");
        ws.save(&core)?;
        let data = tmp.path().join("Originals");
        let meta = tmp.path().join("Library");
        ws.configure_storage_plan(
            &core,
            Some(data.to_str().unwrap()),
            Some(meta.to_str().unwrap()),
            None,
        )?;
        let test_data = data.join("test");
        let test_meta = meta.join("test");
        cleanup::DEFER_ONCE.set(true);
        ws.configure_storage_plan(
            &core,
            Some(test_data.to_str().unwrap()),
            Some(test_meta.to_str().unwrap()),
            None,
        )?;
        assert!(root.join("storage-cleanup.json").exists());
        ws.configure_storage_plan(
            &core,
            Some(data.to_str().unwrap()),
            Some(meta.to_str().unwrap()),
            None,
        )?;
        assert!(data.join("Notes").exists());
        assert!(meta.join(DATABASE).exists());
        assert!(!test_data.exists());
        assert!(!test_meta.exists());
        assert_eq!(Workspace::open(&core)?.note("alex", &id)?.0.body, "Keep me");
        Ok(())
    }
    #[cfg(unix)]
    #[test]
    fn cleanup_does_not_follow_replaced_directory_symlinks() -> Result<()> {
        use std::os::unix::fs::symlink;
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().join("core");
        Core::initialize(&root)?;
        let core = Core::open(&root)?;
        let mut ws = Workspace::open(&core)?;
        note(&mut ws, "Body");
        ws.save(&core)?;
        let data = tmp.path().join("Originals");
        let meta = tmp.path().join("Library");
        cleanup::DEFER_ONCE.set(true);
        ws.configure_storage_plan(
            &core,
            Some(data.to_str().unwrap()),
            Some(meta.to_str().unwrap()),
            None,
        )?;
        let outside = tmp.path().join("Unrelated");
        fs::create_dir(&outside)?;
        fs::remove_dir(root.join("Data/Notes"))?;
        symlink(&outside, root.join("Data/Notes"))?;
        Workspace::retry_storage_cleanup(&core)?;
        assert!(outside.is_dir());
        assert!(root.join("Data/Notes").symlink_metadata()?.is_symlink());
        assert!(!root.join("storage-cleanup.json").exists());
        Ok(())
    }
    #[test]
    fn missing_data_mount_and_database_fail_closed() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().join("core");
        Core::initialize(&root)?;
        let core = Core::open(&root)?;
        let mut ws = Workspace::open(&core)?;
        note(&mut ws, "Body");
        ws.save(&core)?;
        let data = tmp.path().join("share");
        ws.configure_storage_plan(&core, Some(data.to_str().unwrap()), None, None)?;
        fs::rename(&data, tmp.path().join("offline"))?;
        fs::create_dir(&data)?;
        assert!(Workspace::open(&core).is_err());
        assert!(ws.save(&core).is_err());
        assert_eq!(fs::read_dir(&data)?.count(), 0);
        assert_eq!(Workspace::stored_storage_report(&core)?["available"], false);
        fs::remove_dir(&data)?;
        fs::rename(tmp.path().join("offline"), &data)?;
        assert!(Workspace::open(&core).is_ok());
        fs::rename(root.join("Meta/hearth.sqlite"), root.join("held.sqlite"))?;
        assert!(Workspace::open(&core).is_err());
        assert!(ws.save(&core).is_err());
        assert!(!root.join("Meta/hearth.sqlite").exists());
        Ok(())
    }
    #[test]
    fn local_library_readers_do_not_block_committed_writes() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("catalog.sqlite");
        fs::File::create(&path)?;
        let writer = connection(&path, true)?;
        writer.execute_batch(
            "CREATE TABLE sample(id INTEGER PRIMARY KEY); INSERT INTO sample VALUES(1);",
        )?;
        let mut reader = connection(&path, false)?;
        let snapshot = reader.transaction()?;
        assert_eq!(
            snapshot.query_row("SELECT count(*) FROM sample", [], |r| r.get::<_, i64>(0))?,
            1
        );
        writer.execute("INSERT INTO sample VALUES(2)", [])?;
        assert_eq!(
            snapshot.query_row("SELECT count(*) FROM sample", [], |r| r.get::<_, i64>(0))?,
            1
        );
        let backup = dir.path().join("backup.sqlite");
        writer.backup("main", &backup, None::<fn(rusqlite::backup::Progress)>)?;
        let standalone = dir.path().join("standalone.sqlite");
        fs::copy(&backup, &standalone)?;
        assert_eq!(
            connection(&standalone, false)?
                .query_row("SELECT count(*) FROM sample", [], |r| r.get::<_, i64>(0))?,
            2
        );
        snapshot.commit()?;
        assert_eq!(
            reader.query_row("SELECT count(*) FROM sample", [], |r| r.get::<_, i64>(0))?,
            2
        );
        drop(reader);
        seal_database(&writer)?;
        drop(writer);
        let copy = dir.path().join("moved.sqlite");
        fs::rename(&path, &copy)?;
        assert_eq!(
            connection(&copy, false)?
                .query_row("SELECT count(*) FROM sample", [], |r| r.get::<_, i64>(0))?,
            2
        );
        Ok(())
    }
    #[test]
    fn failed_sqlite_transaction_and_portable_backup() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().join("core");
        Core::initialize(&root)?;
        let mut core = Core::open(&root)?;
        core.claim("Server", "alex", "long example password")?;
        let mut ws = Workspace::open(&core)?;
        let id = note(&mut ws, "Keep me");
        ws.save(&core)?;
        let data = tmp.path().join("Originals");
        files::FAIL_AFTER_RENAME.set(Some(false));
        assert!(
            ws.configure_storage_plan(&core, Some(data.to_str().unwrap()), None, None)
                .is_err()
        );
        let mut ws = Workspace::open(&core)?;
        assert!(ws.storage_plan.data.is_none());
        assert_eq!(ws.note("alex", &id)?.0.body, "Keep me");
        let meta = tmp.path().join("Library");
        ws.configure_storage_plan(
            &core,
            Some(data.to_str().unwrap()),
            Some(meta.to_str().unwrap()),
            None,
        )?;
        let backup = core.bundle()?;
        let restored = tmp.path().join("restored");
        fs::rename(&data, tmp.path().join("offline-data"))?;
        fs::rename(&meta, tmp.path().join("offline-meta"))?;
        crate::core::restore_bundle(
            &root.join("backups").join(format!("{backup}.bundle")),
            &root
                .join("recovery-keys")
                .join(format!("{backup}.bundle.key")),
            &restored,
        )?;
        let recovered = Core::open(&restored)?;
        let ws = Workspace::open(&recovered)?;
        assert_eq!(ws.items[&id].latest().body, "Keep me");
        assert_eq!(ws.storage_plan, Plan::default());
        assert!(
            restored.join("Meta/hearth.sqlite").exists() && restored.join("Data/Notes").exists()
        );
        Ok(())
    }
    #[test]
    fn library_rejects_remote_filesystems() {
        #[cfg(target_os = "macos")]
        {
            assert!(!local_filesystem(0, 0));
            assert!(local_filesystem(0, 0x1000));
        }
        #[cfg(target_os = "linux")]
        {
            assert!(!local_filesystem(0x6969, 0));
            assert!(!local_filesystem(0xFF534D42, 0));
            assert!(local_filesystem(0xEF53, 0));
        }
    }
}
