//! Metadata-only file catalog. Payloads are streamed or registered in place.
use super::*;
#[path = "audiobooks.rs"]
mod audiobooks;
#[path = "music.rs"]
mod music;
#[path = "drive_import.rs"]
mod drive_import;
pub use drive_import::DriveImport;
use rusqlite::Row;
use rustix::fs::{Mode, OFlags, mkdirat, open, openat};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    time::UNIX_EPOCH,
};
pub const CHUNK: u64 = 4 * 1024 * 1024;
pub const MAX_FILE: u64 = 1024 * 1024 * 1024 * 1024;
pub const RESERVE: u64 = 1024 * 1024 * 1024;
const STAGING: &str = ".hearth-uploads";
const SCHEMA:&str="
CREATE TABLE IF NOT EXISTS file_roots(id TEXT PRIMARY KEY,label TEXT NOT NULL,path TEXT NOT NULL UNIQUE,marker TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS file_entries(id TEXT PRIMARY KEY,owner TEXT NOT NULL,name TEXT NOT NULL,head INTEGER NOT NULL,archived INTEGER NOT NULL DEFAULT 0,created INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS file_blobs(id TEXT PRIMARY KEY,root TEXT NOT NULL,path TEXT NOT NULL,size INTEGER NOT NULL,sha256 TEXT NOT NULL,modified INTEGER NOT NULL,kind TEXT NOT NULL,UNIQUE(root,path));
CREATE TABLE IF NOT EXISTS file_versions(file TEXT NOT NULL REFERENCES file_entries(id),number INTEGER NOT NULL,blob TEXT NOT NULL REFERENCES file_blobs(id),name TEXT NOT NULL,at INTEGER NOT NULL,PRIMARY KEY(file,number));
CREATE TABLE IF NOT EXISTS file_readers(file TEXT NOT NULL REFERENCES file_entries(id),person TEXT NOT NULL,PRIMARY KEY(file,person));
CREATE TABLE IF NOT EXISTS file_jobs(id TEXT PRIMARY KEY,owner TEXT NOT NULL,operation TEXT NOT NULL,intent TEXT NOT NULL,kind TEXT NOT NULL,name TEXT NOT NULL,root TEXT NOT NULL,path TEXT NOT NULL,total INTEGER NOT NULL,offset INTEGER NOT NULL DEFAULT 0,progress INTEGER NOT NULL DEFAULT 0,state TEXT NOT NULL,sha256 TEXT NOT NULL,target TEXT NOT NULL,revision INTEGER NOT NULL,file TEXT NOT NULL DEFAULT '',error TEXT NOT NULL DEFAULT '',created INTEGER NOT NULL,UNIQUE(owner,operation));
CREATE TABLE IF NOT EXISTS app_activity(id TEXT PRIMARY KEY,at INTEGER NOT NULL,title TEXT NOT NULL,state TEXT NOT NULL,removed INTEGER,bytes INTEGER);
CREATE INDEX IF NOT EXISTS app_activity_time ON app_activity(at);
CREATE INDEX IF NOT EXISTS file_jobs_created ON file_jobs(created);
CREATE INDEX IF NOT EXISTS file_entries_owner ON file_entries(owner,created,id);
CREATE INDEX IF NOT EXISTS file_versions_blob ON file_versions(blob);
";
#[derive(Debug)]
pub enum FileError {
    Invalid(&'static str),
    Forbidden,
    Missing,
    Conflict(&'static str),
    Full,
}
impl std::fmt::Display for FileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Invalid(s) | Self::Conflict(s) => f.write_str(s),
            Self::Forbidden => f.write_str("Access denied."),
            Self::Missing => f.write_str("File or upload not found."),
            Self::Full => f.write_str(
                "Not enough unreserved storage. Free space or cancel unfinished uploads.",
            ),
        }
    }
}
impl std::error::Error for FileError {}
fn require(ok: bool, error: FileError) -> Result<()> {
    if ok { Ok(()) } else { Err(error.into()) }
}
#[derive(Clone, Debug)]
pub struct Actor {
    pub user: String,
    pub admin: bool,
}
#[derive(Clone, Debug)]
pub struct Catalog {
    core: PathBuf,
    instance: String,
    meta: PathBuf,
    data: PathBuf,
    marker: Option<String>,
    folder: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Blob {
    pub id: String,
    pub root: String,
    pub path: String,
    pub size: u64,
    pub sha256: String,
    pub modified: i64,
    pub kind: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Job {
    pub id: String,
    pub owner: String,
    pub operation: String,
    pub source_name: String,
    pub source_modified: u64,
    pub kind: String,
    pub name: String,
    pub root: String,
    pub path: String,
    pub total: u64,
    pub offset: u64,
    pub progress: u64,
    pub state: String,
    pub sha256: String,
    pub target: String,
    pub revision: u64,
    pub file: String,
    pub error: String,
}
#[derive(Clone, Debug, Deserialize, Serialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct Begin {
    pub operation: String,
    pub source_name: String,
    pub source_modified: u64,
    pub name: String,
    pub size: u64,
    pub sha256: String,
    pub target: String,
    pub revision: u64,
    pub root: String,
    pub path: String,
}
#[derive(Clone, Debug, Serialize)]
pub struct Root {
    pub id: String,
    pub label: String,
    pub path: PathBuf,
}
fn relative(path: &str) -> Result<()> {
    require(
        !path.is_empty()
            && path.len() <= 4096
            && !path.chars().any(char::is_control)
            && Path::new(path)
                .components()
                .all(|c| matches!(c, Component::Normal(_))),
        FileError::Invalid("Choose a relative file path within the approved folder."),
    )
}
fn title(name: &str) -> Result<()> {
    require(
        !name.trim().is_empty() && name.len() <= 180 && !name.chars().any(char::is_control),
        FileError::Invalid("Choose a file name up to 180 bytes."),
    )
}
fn id(value: &str) -> Result<()> {
    require(
        valid_token(value),
        FileError::Invalid("Invalid file identifier."),
    )
}
pub(super) fn dir(path: &Path) -> Result<File> {
    require(
        path.is_absolute(),
        FileError::Invalid("Choose an absolute folder."),
    )?;
    let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let mut fd = open("/", flags, Mode::empty())?;
    for part in path.components() {
        match part {
            Component::RootDir => {}
            Component::Normal(name) => fd = openat(&fd, name, flags, Mode::empty())?,
            _ => return Err(FileError::Invalid("Invalid folder path.").into()),
        }
    }
    Ok(fd.into())
}
pub(crate) fn subdir(root: &File, path: &str, create: bool) -> Result<File> {
    relative(path)?;
    let mut current = root.try_clone()?;
    for part in Path::new(path).components() {
        let Component::Normal(name) = part else {
            unreachable!()
        };
        if create {
            match mkdirat(&current, name, Mode::from_raw_mode(0o700)) {
                Ok(()) => files::sync_storage_directory_fd(&current)?,
                Err(rustix::io::Errno::EXIST) => {}
                Err(e) => return Err(e.into()),
            }
        }
        current = openat(
            &current,
            name,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )?
        .into();
    }
    Ok(current)
}
pub(crate) fn open_file(root: &File, path: &str, write: bool, create: bool) -> Result<File> {
    relative(path)?;
    let path = Path::new(path);
    let parent = path.parent().filter(|p| !p.as_os_str().is_empty());
    let parent = if let Some(parent) = parent {
        subdir(root, parent.to_str().context("Invalid file path")?, create)?
    } else {
        root.try_clone()?
    };
    let mut flags = OFlags::NONBLOCK
        | OFlags::NOFOLLOW
        | OFlags::CLOEXEC
        | if write { OFlags::RDWR } else { OFlags::RDONLY };
    if create {
        flags |= OFlags::CREATE | OFlags::EXCL;
    }
    let file: File = openat(
        &parent,
        path.file_name().unwrap(),
        flags,
        Mode::from_raw_mode(0o600),
    )?
    .into();
    require(
        file.metadata()?.is_file(),
        FileError::Invalid("Choose a regular file."),
    )?;
    Ok(file)
}
fn modified(file: &File) -> Result<i64> {
    let time = file.metadata()?.modified()?;
    let nanos = match time.duration_since(UNIX_EPOCH) {
        Ok(v) => i128::try_from(v.as_nanos())?,
        Err(e) => -i128::try_from(e.duration().as_nanos())?,
    };
    Ok(i64::try_from(nanos)?)
}
fn same_root(a: &File, b: &File) -> Result<bool> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let a = a.metadata()?;
        let b = b.metadata()?;
        Ok(a.dev() == b.dev() && a.ino() == b.ino())
    }
    #[cfg(not(unix))]
    {
        let _ = (a, b);
        Ok(true)
    }
}
fn number(row: &Row<'_>, index: usize) -> rusqlite::Result<u64> {
    let n: i64 = row.get(index)?;
    u64::try_from(n).map_err(|_| rusqlite::Error::IntegralValueOutOfRange(index, n))
}
fn job(row: &Row<'_>) -> rusqlite::Result<Job> {
    let intent: String = row.get(16)?;
    let intent: Value = serde_json::from_str(&intent).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(16, rusqlite::types::Type::Text, Box::new(e))
    })?;
    Ok(Job {
        id: row.get(0)?,
        owner: row.get(1)?,
        operation: row.get(2)?,
        source_name: intent
            .get(8)
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or(row.get(4)?),
        source_modified: intent.get(9).and_then(Value::as_u64).unwrap_or(0),
        kind: row.get(3)?,
        name: row.get(4)?,
        root: row.get(5)?,
        path: row.get(6)?,
        total: number(row, 7)?,
        offset: number(row, 8)?,
        progress: number(row, 9)?,
        state: row.get(10)?,
        sha256: row.get(11)?,
        target: row.get(12)?,
        revision: number(row, 13)?,
        file: row.get(14)?,
        error: row.get(15)?,
    })
}
const JOB_COLUMNS: &str = "id,owner,operation,kind,name,root,path,total,offset,progress,state,sha256,target,revision,file,error,intent";
fn blob(row: &Row<'_>) -> rusqlite::Result<Blob> {
    Ok(Blob {
        id: row.get(0)?,
        root: row.get(1)?,
        path: row.get(2)?,
        size: number(row, 3)?,
        sha256: row.get(4)?,
        modified: row.get(5)?,
        kind: row.get(6)?,
    })
}
impl Catalog {
    pub fn stored_count(core: &Core) -> Result<u64> {
        let pointer = read_pointer(core.root())?;
        let path = pointer
            .as_ref()
            .map(|v| v.path.clone())
            .unwrap_or_else(|| core.root().join("Meta"))
            .join(DATABASE);
        if !path.try_exists()? {
            return Ok(0);
        }
        let db = connection(&path, false)?;
        if !exists(&db)? {
            return Ok(0);
        }
        let files: u64 = db.query_row("SELECT count(*) FROM file_entries", [], |r| number(r, 0))?;
        let photos:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='photos_albums')",[],|r|r.get(0))?;
        let albums = if photos {
            db.query_row("SELECT count(*) FROM photos_albums", [], |r| number(r, 0))?
        } else {
            0
        };
        let shared = if db.table_exists(None, "photo_shared")? {
            db.query_row("SELECT count(*) FROM photo_shared", [], |r| number(r, 0))?
        } else {
            0
        };
        Ok(files + albums + shared)
    }

    pub fn open(core: &Core) -> Result<Self> {
        Self::open_inner(core, true)
    }
    /// Catalog browsing only needs the local Library. Serving original bytes
    /// still requires a separately checked Originals root.
    pub fn open_metadata(core: &Core) -> Result<Self> {
        Self::open_inner(core, false)
    }
    fn open_inner(core: &Core, require_data: bool) -> Result<Self> {
        core.check_identity()?;
        migration::recover(core.root(), core.instance())?;
        let pointer = read_pointer(core.root())?;
        let meta = meta_path(core.root(), &pointer, false)?;
        let db = connection(&meta.join(DATABASE), true)?;
        let owner: String =
            db.query_row("SELECT value FROM settings WHERE key='instance'", [], |r| {
                r.get(0)
            })?;
        ensure!(owner == core.instance(), "Library identity changed");
        let plan: String =
            db.query_row("SELECT value FROM settings WHERE key='plan'", [], |r| {
                r.get(0)
            })?;
        let plan: Plan = serde_json::from_str(&plan)?;
        ensure!(plan.meta == pointer, "Library location changed");
        let data = projected_data(core.root(), &plan);
        if require_data && plan.data.is_none() && !data.try_exists()? {
            private_dir(&data, true)?;
        }
        if require_data && let Some(location) = &plan.data {
            ensure!(
                location.available("data"),
                "Originals volume is unavailable"
            );
        }
        let folder = subfolder(&plan, App::Files);
        ensure!(valid_subfolder(&folder), "Invalid Files folder");
        let tables: i64=db.query_row("SELECT count(*) FROM sqlite_master WHERE (type='table' AND name IN ('file_roots','file_entries','file_blobs','file_versions','file_readers','file_jobs','app_activity')) OR (type='index' AND name IN ('app_activity_time','file_jobs_created','file_entries_owner'))",[],|r|r.get(0))?;
        if tables != 10 {
            crate::workspace::write_queue::execute_batch(&db,SCHEMA)?;
        }
        Ok(Self {
            core: core.root().to_owned(),
            instance: core.instance().into(),
            meta,
            data,
            marker: plan.data.map(|v| v.marker),
            folder,
        })
    }
    pub(crate) fn db(&self) -> Result<Connection> {
        let pointer = read_pointer(&self.core)?;
        let current = meta_path(&self.core, &pointer, false)?;
        require(
            current == self.meta,
            FileError::Conflict("Library location changed. Retry the operation."),
        )?;
        let db = connection(&self.meta.join(DATABASE), true)?;
        let owner: String =
            db.query_row("SELECT value FROM settings WHERE key='instance'", [], |r| {
                r.get(0)
            })?;
        ensure!(owner == self.instance, "Library identity changed");
        let plan: String =
            db.query_row("SELECT value FROM settings WHERE key='plan'", [], |r| {
                r.get(0)
            })?;
        let plan: Plan = serde_json::from_str(&plan)?;
        require(
            projected_data(&self.core, &plan) == self.data
                && subfolder(&plan, App::Files) == self.folder,
            FileError::Conflict("Originals location changed. Retry the operation."),
        )?;
        Ok(db)
    }
    pub(crate) fn photos_folder(&self) -> Result<String> {
        let db = self.db()?;
        let plan: String =
            db.query_row("SELECT value FROM settings WHERE key='plan'", [], |r| {
                r.get(0)
            })?;
        let plan: Plan = serde_json::from_str(&plan)?;
        let folder = subfolder(&plan, App::Photos);
        ensure!(
            valid_subfolder(&folder) && !folder.split('/').any(|p| p.starts_with('.')),
            "invalid Photos folder"
        );
        let lower = folder.to_lowercase();
        ensure!(
            !["shared", "documents"]
                .iter()
                .any(|s| Path::new(&lower).starts_with(s)),
            "reserved folder"
        );
        for app in APPS.iter().filter(|app| **app != App::Photos) {
            let other = subfolder(&plan, *app).to_lowercase();
            let root = folder.to_lowercase();
            ensure!(
                !Path::new(&other).starts_with(&root) && !Path::new(&root).starts_with(&other),
                "overlapping storage"
            );
        }
        Ok(folder)
    }
    pub fn music_enabled(&self) -> Result<bool> {
        Ok(self
            .db()?
            .query_row("SELECT status FROM apps WHERE app='music'", [], |r| {
                r.get(0)
            })
            .optional()?
            .unwrap_or(false))
    }
    pub fn enabled(&self) -> Result<bool> {
        Ok(self
            .db()?
            .query_row("SELECT status FROM apps WHERE app='files'", [], |r| {
                r.get(0)
            })
            .optional()?
            .unwrap_or(false))
    }
    pub fn roots(&self, actor: &Actor) -> Result<Vec<Root>> {
        require(actor.admin, FileError::Forbidden)?;
        let db = self.db()?;
        let mut rows = vec![Root {
            id: "originals".into(),
            label: "Originals".into(),
            path: self.data.clone(),
        }];
        for row in db
            .prepare("SELECT id,label,path FROM file_roots ORDER BY label,id")?
            .query_map([], |r| {
                Ok(Root {
                    id: r.get(0)?,
                    label: r.get(1)?,
                    path: PathBuf::from(r.get::<_, String>(2)?),
                })
            })?
        {
            rows.push(row?);
        }
        Ok(rows)
    }
    pub fn add_root(&self, actor: &Actor, path: &Path, label: &str) -> Result<Root> {
        require(actor.admin, FileError::Forbidden)?;
        title(label)?;
        let path = fs::canonicalize(path).context("Resolve approved folder")?;
        self.allowed_root(&path)?;
        let root = dir(&path).context("Open approved folder")?;
        let db = self.db()?;
        if let Some(id) = db
            .query_row(
                "SELECT id FROM file_roots WHERE path=?1",
                [path.to_str().context("Invalid folder")?],
                |r| r.get::<_, String>(0),
            )
            .optional()?
        {
            crate::workspace::write_queue::execute(&db,
                "UPDATE file_roots SET label=?1 WHERE id=?2",
                params![label, id],
            )?;
            return Ok(Root {
                id,
                label: label.into(),
                path,
            });
        }
        require(
            db.query_row::<u64, _, _>("SELECT COUNT(*) FROM file_roots", [], |r| number(r, 0))?
                < 32,
            FileError::Invalid("At most 32 existing-file folders can be approved."),
        )?;
        let id = format!("s_{}", core::token()?);
        let marker = format!("{}:{}", self.instance, core::token()?);
        let name = format!(".hearth-source-{id}");
        let mut file = open_file(&root, &name, true, true)?;
        file.write_all(marker.as_bytes())?;
        files::sync_storage(&file)?;
        files::sync_storage_directory_fd(&root)?;
        crate::workspace::write_queue::execute(&db,
            "INSERT INTO file_roots VALUES(?1,?2,?3,?4)",
            params![id, label, path.to_str(), marker],
        )?;
        Ok(Root {
            id,
            label: label.into(),
            path,
        })
    }
    fn allowed_root(&self, path: &Path) -> Result<()> {
        let core = fs::canonicalize(&self.core)?;
        require(
            !path.starts_with(&core)
                && !core.starts_with(path)
                && !path.starts_with(&self.meta)
                && !self.meta.starts_with(path),
            FileError::Invalid(
                "Choose a folder outside Sketos's private Core and Library locations.",
            ),
        )
    }
    pub fn root(&self, id: &str) -> Result<(PathBuf, File)> {
        let (path, name, marker) = if id == "originals" {
            (
                self.data.clone(),
                location_marker(&self.data, "data")
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .into_owned(),
                self.marker.clone(),
            )
        } else {
            let db = self.db()?;
            let (path, marker): (String, String) = db
                .query_row(
                    "SELECT path,marker FROM file_roots WHERE id=?1",
                    [id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?
                .ok_or(FileError::Missing)?;
            let path = PathBuf::from(path);
            self.allowed_root(&path)?;
            (path, format!(".hearth-source-{id}"), Some(marker))
        };
        let fd = dir(&path)?;
        if let Some(expected) = marker {
            let mut bytes = Vec::new();
            open_file(&fd, &name, false, false)?
                .take(1024)
                .read_to_end(&mut bytes)?;
            require(
                bytes == expected.as_bytes(),
                FileError::Conflict("The approved folder is missing or belongs to another volume."),
            )?;
        }
        Ok((path, fd))
    }
    pub fn check_root(&self, root: &str, opened: &File) -> Result<()> {
        let (_, fresh) = self.root(root)?;
        require(
            same_root(opened, &fresh)?,
            FileError::Conflict("Storage was disconnected or replaced."),
        )
    }
    pub fn root_path(&self) -> &Path {
        &self.data
    }
    pub fn database_path(&self) -> PathBuf {
        self.meta.join(DATABASE)
    }
    pub fn active_uploads(&self) -> Result<u64> {
        Ok(self.db()?.query_row("SELECT COUNT(*) FROM file_jobs WHERE kind='upload' AND state NOT IN ('complete','cancelled')",[],|r|number(r,0))?)
    }
    pub fn count(&self) -> Result<u64> {
        Ok(self
            .db()?
            .query_row("SELECT COUNT(*) FROM file_entries", [], |r| number(r, 0))?)
    }
    fn space(&self, additional: u64, except: &str) -> Result<()> {
        let reserved:u64=self.db()?.query_row("SELECT COALESCE(SUM(total-offset),0) FROM file_jobs WHERE kind='upload' AND state IN ('uploading','verifying') AND id!=?1",[except],|r|number(r,0))?;
        let available = files::available_storage(&self.data)?;
        require(
            additional
                .checked_add(reserved)
                .and_then(|v| v.checked_add(RESERVE))
                .is_some_and(|need| need <= available),
            FileError::Full,
        )
    }
    pub fn get_job(&self, actor: &Actor, id: &str) -> Result<Job> {
        id_check(id)?;
        let db = self.db()?;
        let result = db
            .query_row(
                &format!("SELECT {JOB_COLUMNS} FROM file_jobs WHERE id=?1 AND owner=?2"),
                params![id, actor.user],
                job,
            )
            .optional()?
            .ok_or(FileError::Missing)?;
        Ok(result)
    }
    // Store app-level outcomes only. File names, paths and session keys stay out of the feed.
    pub fn record_job(&self, title: &str, state: &str) -> Result<()> {
        crate::workspace::write_queue::execute(&self.db()?,
            "INSERT INTO app_activity(id,at,title,state) VALUES(?,?,?,?)",
            params![core::token()?, core::now() as i64, title, state],
        )?;
        crate::diagnostics::write(
            if title == "Measure storage" {
                "storage"
            } else {
                "media"
            },
            if state == "error" { "WARN" } else { "INFO" },
            format_args!("{title}: {state}"),
        );
        Ok(())
    }

    pub fn recent_jobs(&self) -> Result<Vec<Value>> {
        let db = self.db()?;
        let mut query = db.prepare(
            "SELECT id,at,title,state,removed,bytes FROM app_activity
          UNION ALL SELECT 'file:'||id,created,CASE WHEN kind='register' THEN 'File registration'
          WHEN id GLOB 'mu_*' THEN 'Music upload' ELSE 'File upload' END,state,NULL,NULL
          FROM file_jobs WHERE state IN ('complete','cancelled') ORDER BY 2 DESC LIMIT 100",
        )?;
        let rows = query.query_map([], |r| {
            Ok(json!({"id":r.get::<_,String>(0)?,"time":r.get::<_,i64>(1)?,
            "title":r.get::<_,String>(2)?,"state":r.get::<_,String>(3)?,
            "removed":r.get::<_,Option<i64>>(4)?,"bytes":r.get::<_,Option<i64>>(5)?}))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn operation_jobs(&self) -> Result<Vec<Job>> {
        let db = self.db()?;
        let mut stmt=db.prepare(&format!("SELECT {JOB_COLUMNS} FROM file_jobs WHERE state NOT IN ('complete','cancelled') ORDER BY created,id"))?;
        Ok(stmt
            .query_map([], job)?
            .collect::<rusqlite::Result<Vec<_>>>()?)
    }
    pub fn jobs(&self, actor: &Actor) -> Result<Vec<Job>> {
        let db = self.db()?;
        let rows=db.prepare(&format!("SELECT {JOB_COLUMNS} FROM file_jobs WHERE owner=?1 AND state NOT IN ('complete','cancelled') ORDER BY created,id LIMIT 100"))?.query_map([&actor.user],job)?.collect::<std::result::Result<Vec<_>,_>>()?;
        Ok(rows)
    }
    pub fn begin(&self, actor: &Actor, request: &Begin, register: bool) -> Result<Job> {
        self.begin_in(actor, request, register, false)
    }
    fn begin_in(
        &self,
        actor: &Actor,
        request: &Begin,
        register: bool,
        family_music: bool,
    ) -> Result<Job> {
        id(&request.operation)?;
        title(&request.name)?;
        if !request.source_name.is_empty() {
            title(&request.source_name)?;
        }
        require(
            request.revision < 256 && (!request.target.is_empty() || request.revision == 0),
            FileError::Invalid("Choose a valid target revision."),
        )?;
        require(
            request.size <= MAX_FILE,
            FileError::Invalid("The file exceeds the 1 TiB limit."),
        )?;
        require(
            request.sha256.is_empty()
                || (request.sha256.len() == 64
                    && request.sha256.bytes().all(|v| v.is_ascii_hexdigit())),
            FileError::Invalid("Expected SHA-256 must contain 64 hexadecimal characters."),
        )?;
        let intent = serde_json::to_string(&(
            register,
            &request.name,
            request.size,
            request.sha256.to_lowercase(),
            &request.target,
            request.revision,
            &request.root,
            &request.path,
            &request.source_name,
            request.source_modified,
        ))?;
        let db = self.db()?;
        if let Some(old) = db
            .query_row(
                &format!("SELECT {JOB_COLUMNS} FROM file_jobs WHERE owner=?1 AND operation=?2"),
                params![actor.user, request.operation],
                job,
            )
            .optional()?
        {
            let previous: String =
                db.query_row("SELECT intent FROM file_jobs WHERE id=?1", [&old.id], |r| {
                    r.get(0)
                })?;
            require(
                previous == intent && family_music == Self::family_upload(&old.id),
                FileError::Conflict("This operation ID was already used for a different file."),
            )?;
            return Ok(old);
        }
        if !request.target.is_empty() {
            self.owned_head(actor, &request.target, request.revision)?;
        }
        require(db.query_row::<u64,_,_>("SELECT COUNT(*) FROM file_jobs WHERE owner=?1 AND state NOT IN ('complete','cancelled')",[&actor.user],|r|number(r,0))?<8,FileError::Invalid("Finish or cancel an existing file operation first."))?;
        let id = format!(
            "{}_{}",
            if register {
                "r"
            } else if family_music {
                "mu"
            } else {
                "u"
            },
            core::token()?
        );
        let (root, path, total, state) = if register {
            require(actor.admin, FileError::Forbidden)?;
            relative(&request.path)?;
            require(
                !Path::new(&request.path)
                    .components()
                    .any(|c| c.as_os_str().to_string_lossy().starts_with(".hearth-")),
                FileError::Invalid("Server-private files cannot be registered."),
            )?;
            let (_, folder) = self.root(&request.root)?;
            let file = open_file(&folder, &request.path, false, false)?;
            let size = file.metadata()?.len();
            require(
                size <= MAX_FILE,
                FileError::Invalid("The file exceeds the 1 TiB limit."),
            )?;
            if request.size != 0 {
                require(
                    size == request.size,
                    FileError::Conflict("The existing file has a different size."),
                )?;
            }
            (
                request.root.clone(),
                request.path.clone(),
                size,
                "verifying",
            )
        } else {
            self.space(request.size, "")?;
            let (_, folder) = self.root("originals")?;
            let path = format!("{STAGING}/{id}.part");
            let stage = open_file(&folder, &path, true, true)?;
            files::sync_storage(&stage)?;
            files::sync_storage_directory_fd(&subdir(&folder, STAGING, false)?)?;
            ("originals".into(), path, request.size, "uploading")
        };
        crate::workspace::write_queue::execute(&db,"INSERT INTO file_jobs(id,owner,operation,intent,kind,name,root,path,total,state,sha256,target,revision,created) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14)",params![id,actor.user,request.operation,intent,if register{"register"}else{"upload"},request.name,root,path,(total as i64),state,request.sha256.to_lowercase(),request.target,(request.revision as i64),(core::now() as i64)])?;
        self.get_job(actor, &id)
    }
    pub fn append(&self, actor: &Actor, id: &str, offset: u64, bytes: &[u8]) -> Result<Job> {
        let job = self.get_job(actor, id)?;
        require(
            job.kind == "upload" && job.state == "uploading",
            FileError::Conflict("This upload is not accepting data."),
        )?;
        require(
            offset == job.offset,
            FileError::Conflict("Upload offset changed; request HEAD before retrying."),
        )?;
        require(
            bytes.len() as u64 <= CHUNK
                && offset
                    .checked_add(bytes.len() as u64)
                    .is_some_and(|end| end <= job.total),
            FileError::Invalid("The upload chunk exceeds the declared file length or chunk limit."),
        )?;
        self.space(bytes.len() as u64, id)?;
        let (_, folder) = self.root(&job.root)?;
        let mut file = open_file(&folder, &job.path, true, false)?;
        require(
            file.metadata()?.len() >= offset,
            FileError::Conflict("Upload staging data is missing. Cancel and start again."),
        )?;
        file.set_len(offset)?;
        file.seek(SeekFrom::Start(offset))?;
        file.write_all(bytes)?;
        files::sync_storage(&file)?;
        self.check_root(&job.root, &folder)?;
        require(crate::workspace::write_queue::execute(&self.db()?, "UPDATE file_jobs SET offset=?1,progress=?1 WHERE id=?2 AND offset=?3 AND state='uploading'",params![((offset+bytes.len() as u64) as i64),id,(offset as i64)])?==1,FileError::Conflict("The upload changed. Request HEAD before retrying."))?;
        self.get_job(actor, id)
    }
    pub fn family_upload(id: &str) -> bool {
        id.starts_with("mu_")
    }
    fn destination(&self, job: &Job) -> String {
        let family_folder = format!("{}/Music", family::ROOT);
        format!(
            "{}/b_{}/original.{}",
            if Self::family_upload(&job.id) {
                &family_folder
            } else {
                &self.folder
            },
            job.id,
            Path::new(&job.name)
                .extension()
                .and_then(|v| v.to_str())
                .filter(|s| s.len() <= 12 && s.bytes().all(|b| b.is_ascii_alphanumeric()))
                .unwrap_or("bin")
        )
    }
    fn pending_file(&self, folder: &File, job: &Job) -> Result<File> {
        match open_file(folder, &job.path, false, false) {
            Ok(file) => Ok(file),
            Err(error)
                if job.kind == "upload"
                    && error.downcast_ref::<rustix::io::Errno>()
                        == Some(&rustix::io::Errno::NOENT) =>
            {
                open_file(folder, &self.destination(job), false, false)
            }
            Err(error) => Err(error),
        }
    }
    pub fn prepare_verify(&self, actor: &Actor, id: &str) -> Result<Job> {
        let job = self.get_job(actor, id)?;
        if job.state == "complete" {
            return Ok(job);
        }
        require(
            job.state != "cancelled" && (job.kind == "register" || job.offset == job.total),
            FileError::Conflict("Upload is incomplete or cancelled."),
        )?;
        crate::workspace::write_queue::execute(&self.db()?,
            "UPDATE file_jobs SET state='verifying',error='',progress=0 WHERE id=?1",
            [id],
        )?;
        self.get_job(actor, id)
    }
    pub fn verify(
        &self,
        actor: &Actor,
        id: &str,
        mut progress: impl FnMut(u64) -> Result<()>,
    ) -> Result<(File, File, String, i64)> {
        let job = self.get_job(actor, id)?;
        let (_, folder) = self.root(&job.root)?;
        let mut file = self.pending_file(&folder, &job)?;
        let before = file.metadata()?;
        let stamp = modified(&file)?;
        require(
            before.len() == job.total,
            FileError::Conflict("File length changed."),
        )?;
        let mut hash = Sha256::new();
        let mut buffer = vec![0u8; 128 * 1024];
        let mut done = 0;
        let mut last = std::time::Instant::now();
        loop {
            let n = file.read(&mut buffer)?;
            if n == 0 {
                break;
            }
            hash.update(&buffer[..n]);
            done += n as u64;
            require(
                done <= job.total,
                FileError::Conflict("The original changed during verification."),
            )?;
            if last.elapsed() >= Duration::from_millis(250) {
                progress(done)?;
                crate::workspace::write_queue::execute(&self.db()?,
                    "UPDATE file_jobs SET progress=?1 WHERE id=?2 AND state='verifying'",
                    params![(done as i64), id],
                )?;
                last = std::time::Instant::now();
            }
        }
        let digest = format!("{:x}", hash.finalize());
        require(
            done == job.total && modified(&file)? == stamp && file.metadata()?.len() == job.total,
            FileError::Conflict("The original changed during verification."),
        )?;
        if !job.sha256.is_empty() {
            require(
                digest == job.sha256,
                FileError::Conflict("SHA-256 did not match. The original was not registered."),
            )?;
        }
        self.check_root(&job.root, &folder)?;
        progress(done)?;
        Ok((folder, file, digest, stamp))
    }
    pub fn complete(
        &self,
        actor: &Actor,
        id: &str,
        folder: &File,
        file: &File,
        digest: &str,
        stamp: i64,
    ) -> Result<Value> {
        let job = self.get_job(actor, id)?;
        if job.state == "complete" {
            return self.info(actor, &job.file);
        }
        require(
            job.state == "verifying",
            FileError::Conflict("This file operation is no longer verifying."),
        )?;
        self.check_root(&job.root, folder)?;
        require(
            same_root(file, &self.pending_file(folder, &job)?)?,
            FileError::Conflict("The original path changed during verification."),
        )?;
        require(
            modified(file)? == stamp && file.metadata()?.len() == job.total,
            FileError::Conflict("The original changed before registration."),
        )?;
        if !job.target.is_empty() {
            self.owned_head(actor, &job.target, job.revision)?;
        }
        let db = self.db()?;
        // Same-owner re-import of an unchanged registered path returns the existing file.
        if job.kind == "register" && job.target.is_empty() {
            let existing:Option<String>=db.query_row("SELECT e.id FROM file_entries e JOIN file_versions v ON v.file=e.id AND v.number=e.head JOIN file_blobs b ON b.id=v.blob WHERE e.owner=?1 AND e.archived=0 AND b.root=?2 AND b.path=?3 AND b.sha256=?4 AND b.size=?5 LIMIT 1",params![actor.user,job.root,job.path,digest,(job.total as i64)],|r|r.get(0)).optional()?;
            if let Some(existing) = existing {
                crate::workspace::write_queue::execute(&db,
                    "UPDATE file_blobs SET modified=?1 WHERE root=?2 AND path=?3 AND sha256=?4",
                    params![stamp, job.root, job.path, digest],
                )?;
                crate::workspace::write_queue::execute(&db,
                    "UPDATE file_jobs SET state='complete',file=?1,progress=total WHERE id=?2",
                    params![existing, id],
                )?;
                return self.info(actor, &existing);
            }
        }
        let blob_id = format!("b_{}", job.id);
        let final_path = if job.kind == "upload" {
            self.destination(&job)
        } else {
            job.path.clone()
        };
        let stored_stamp = if job.kind == "upload" {
            let parent = Path::new(&final_path).parent().unwrap();
            let parent_fd = subdir(folder, parent.to_str().unwrap(), true)?;
            match open_file(folder, &job.path, false, false) {
                Ok(stage) => {
                    require(
                        same_root(file, &stage)?,
                        FileError::Conflict("Staging file changed."),
                    )?;
                    let source_parent = subdir(folder, STAGING, false)?;
                    let source_name = Path::new(&job.path).file_name().unwrap();
                    let target_name = Path::new(&final_path).file_name().unwrap();
                    match rustix::fs::renameat_with(
                        &source_parent,
                        source_name,
                        &parent_fd,
                        target_name,
                        rustix::fs::RenameFlags::NOREPLACE,
                    ) {
                        Ok(()) => {}
                        Err(error)
                            if error == rustix::io::Errno::NOTSUP
                                || error == rustix::io::Errno::OPNOTSUPP
                                || error == rustix::io::Errno::NOSYS =>
                        {
                            // Some SMB servers lack exclusive-rename support. The destination
                            // is in this job's private, unpredictable directory. Never replace
                            // an existing original; use the OS's ordinary same-volume rename.
                            match open_file(folder, &final_path, false, false) {
                                Err(error)
                                    if error.downcast_ref::<rustix::io::Errno>()
                                        == Some(&rustix::io::Errno::NOENT) => {}
                                _ => {
                                    return Err(FileError::Conflict(
                                        "An original already occupies the upload destination.",
                                    )
                                    .into());
                                }
                            }
                            rustix::fs::renameat(
                                &source_parent,
                                source_name,
                                &parent_fd,
                                target_name,
                            )?;
                        }
                        Err(error) => return Err(error.into()),
                    }
                    require(
                        same_root(file, &open_file(folder, &final_path, false, false)?)?,
                        FileError::Conflict("Upload destination changed."),
                    )?;
                    files::sync_storage_directory_fd(&subdir(folder, STAGING, false)?)?;
                    files::sync_storage_directory_fd(&parent_fd)?;
                }
                Err(error)
                    if error.downcast_ref::<rustix::io::Errno>()
                        == Some(&rustix::io::Errno::NOENT) =>
                {
                    require(
                        same_root(file, &open_file(folder, &final_path, false, false)?)?,
                        FileError::Conflict("Unpublished original changed."),
                    )?;
                }
                Err(error) => return Err(error),
            }
            modified(file)?
        } else {
            stamp
        };
        let entry = if job.target.is_empty() {
            format!("f_{}", core::token()?)
        } else {
            job.target.clone()
        };
        let number = if job.target.is_empty() {
            1
        } else {
            job.revision + 1
        };
        let tx = crate::workspace::write_queue::transaction(&db)?;
        let old:Option<Blob>=tx.query_row("SELECT id,root,path,size,sha256,modified,kind FROM file_blobs WHERE root=?1 AND path=?2",params![job.root,final_path],blob).optional()?;
        let blob_id = if let Some(old) = old {
            require(
                old.sha256 == digest && old.size == job.total,
                FileError::Conflict(
                    "This registered original has changed. Preserve it at a new path before registering another version.",
                ),
            )?;
            tx.execute(
                "UPDATE file_blobs SET modified=?1 WHERE id=?2",
                params![stored_stamp, old.id],
            )?;
            old.id
        } else {
            tx.execute(
                "INSERT INTO file_blobs VALUES(?1,?2,?3,?4,?5,?6,?7)",
                params![
                    blob_id,
                    job.root,
                    final_path,
                    (job.total as i64),
                    digest,
                    (stored_stamp as i64),
                    if job.kind == "upload" {
                        "uploaded"
                    } else {
                        "existing"
                    }
                ],
            )?;
            blob_id
        };
        if job.target.is_empty() {
            tx.execute(
                "INSERT INTO file_entries VALUES(?1,?2,?3,1,0,?4)",
                params![entry, actor.user, job.name, (core::now() as i64)],
            )?;
        } else {
            require(
                tx.execute(
                    "UPDATE file_entries SET head=?1,name=?2 WHERE id=?3 AND owner=?4 AND head=?5",
                    params![
                        (number as i64),
                        job.name,
                        entry,
                        actor.user,
                        (job.revision as i64)
                    ],
                )? == 1,
                FileError::Conflict("This file changed while uploading."),
            )?;
        }
        tx.execute(
            "INSERT INTO file_versions VALUES(?1,?2,?3,?4,?5)",
            params![
                entry,
                (number as i64),
                blob_id,
                job.name,
                (core::now() as i64)
            ],
        )?;
        tx.execute(
            "UPDATE file_jobs SET state='complete',file=?1,progress=total WHERE id=?2",
            params![entry, id],
        )?;
        tx.commit()?;
        self.info(actor, &entry)
    }
    pub fn fail(&self, actor: &Actor, id: &str, message: &str) -> Result<()> {
        self.get_job(actor, id)?;
        crate::workspace::write_queue::execute(&self.db()?,
            "UPDATE file_jobs SET state='error',error=?1 WHERE id=?2 AND state!='complete'",
            params![message, id],
        )?;
        Ok(())
    }
    pub fn cancel(&self, actor: &Actor, id: &str) -> Result<()> {
        let job = self.get_job(actor, id)?;
        require(
            job.state != "complete",
            FileError::Conflict("This file is already registered."),
        )?;
        if job.kind == "upload" {
            let (_, folder) = self.root(&job.root)?;
            for candidate in [&job.path, &self.destination(&job)] {
                let path = Path::new(candidate);
                let parent = match subdir(&folder, path.parent().unwrap().to_str().unwrap(), false)
                {
                    Ok(parent) => parent,
                    Err(error)
                        if error.downcast_ref::<rustix::io::Errno>()
                            == Some(&rustix::io::Errno::NOENT) =>
                    {
                        continue;
                    }
                    Err(error) => return Err(error),
                };
                match rustix::fs::unlinkat(
                    &parent,
                    path.file_name().unwrap(),
                    rustix::fs::AtFlags::empty(),
                ) {
                    Ok(()) => files::sync_storage_directory_fd(&parent)?,
                    Err(rustix::io::Errno::NOENT) => {}
                    Err(error) => return Err(error.into()),
                }
            }
        }
        crate::workspace::write_queue::execute(&self.db()?, "UPDATE file_jobs SET state='cancelled' WHERE id=?1", [id])?;
        Ok(())
    }
    fn owned_head(&self, actor: &Actor, file: &str, revision: u64) -> Result<()> {
        id(file)?;
        let head: Option<u64> = self
            .db()?
            .query_row(
                "SELECT head FROM file_entries WHERE id=?1 AND owner=?2",
                params![file, actor.user],
                |r| number(r, 0),
            )
            .optional()?;
        require(head.is_some(), FileError::Forbidden)?;
        require(
            head == Some(revision) && revision < 256,
            FileError::Conflict("This file changed, or its revision limit was reached."),
        )
    }
    fn readable(&self, actor: &Actor, file: &str) -> Result<(String, u64, bool, String)> {
        id(file)?;
        self.db()?.query_row("SELECT owner,head,archived,name FROM file_entries e WHERE id=?1 AND (owner=?2 OR (archived=0 AND EXISTS(SELECT 1 FROM file_readers WHERE file=e.id AND person=?2)))",params![file,actor.user],|r|Ok((r.get(0)?,number(r,1)?,r.get(2)?,r.get(3)?))).optional()?.ok_or_else(||FileError::Missing.into())
    }
    pub fn content(
        &self,
        actor: &Actor,
        file: &str,
        revision: u64,
    ) -> Result<(File, Blob, String, u64, File)> {
        let (owner, head, _, _) = self.readable(actor, file)?;
        let number = if revision == 0 { head } else { revision };
        require(number == head || owner == actor.user, FileError::Forbidden)?;
        let blob=self.db()?.query_row("SELECT b.id,b.root,b.path,b.size,b.sha256,b.modified,b.kind FROM file_versions v JOIN file_blobs b ON b.id=v.blob WHERE v.file=?1 AND v.number=?2",params![file,(number as i64)],blob).optional()?.ok_or(FileError::Missing)?;
        let name: String = self.db()?.query_row(
            "SELECT name FROM file_versions WHERE file=?1 AND number=?2",
            params![file, number as i64],
            |r| r.get(0),
        )?;
        let (_, folder) = self.root(&blob.root)?;
        let expected = |file: File| -> Result<File> {
            require(
                file.metadata()?.len() == blob.size && modified(&file)? == blob.modified,
                FileError::Conflict("The original was modified outside Sketos."),
            )?;
            Ok(file)
        };
        let opened = match open_file(&folder, &blob.path, false, false).and_then(expected) {
            Ok(file) => file,
            Err(original_error) => {
                use std::os::unix::fs::MetadataExt;
                let mut found = None;
                for (path, device, inode) in music::organizer_read_fallback(&self.db()?, &blob)? {
                    if let Ok(candidate) =
                        open_file(&folder, &path, false, false).and_then(expected)
                        && let Ok(meta) = candidate.metadata()
                        && meta.dev() == device
                        && meta.ino() == inode
                    {
                        found = Some(candidate);
                        break;
                    }
                }
                found.ok_or(original_error)?
            }
        };
        self.check_root(&blob.root, &folder)?;
        Ok((opened, blob, name, number, folder))
    }
    pub fn list(&self, actor: &Actor, after: &str) -> Result<Value> {
        let db = self.db()?;
        let mut stmt=db.prepare("SELECT e.id,e.owner,e.name,e.head,e.archived,e.created,b.size,b.sha256 FROM file_entries e JOIN file_versions v ON v.file=e.id AND v.number=e.head JOIN file_blobs b ON b.id=v.blob WHERE e.id>?1 AND (e.owner=?2 OR (e.archived=0 AND EXISTS(SELECT 1 FROM file_readers WHERE file=e.id AND person=?2))) ORDER BY e.id LIMIT 101")?;
        let mut rows=stmt.query_map(params![after,actor.user],|r|Ok(json!({"id":r.get::<_,String>(0)?,"owner":r.get::<_,String>(1)?,"title":r.get::<_,String>(2)?,"revision":number(r,3)?,"archived":r.get::<_,bool>(4)?,"at":number(r,5)?*1000,"size":number(r,6)?,"sha256":r.get::<_,String>(7)?,"kind":"files","fields":{},"storage":"streamed"})))?.collect::<std::result::Result<Vec<_>,_>>()?;
        let more = rows.len() > 100;
        rows.truncate(100);
        let next = if more {
            rows.last()
                .and_then(|r| r["id"].as_str())
                .map(str::to_owned)
        } else {
            None
        };
        Ok(json!({"items":rows,"next":next}))
    }
    pub fn info(&self, actor: &Actor, file: &str) -> Result<Value> {
        let (owner, head, archived, name) = self.readable(actor, file)?;
        let db = self.db()?;
        let mut versions = Vec::new();
        for row in db.prepare("SELECT v.number,v.name,v.at,b.size,b.sha256,b.root,b.path,b.kind FROM file_versions v JOIN file_blobs b ON b.id=v.blob WHERE file=?1 ORDER BY number DESC")?.query_map([file],|r|Ok((number(r,0)?,r.get::<_,String>(1)?,number(r,2)?,number(r,3)?,r.get::<_,String>(4)?,r.get::<_,String>(5)?,r.get::<_,String>(6)?,r.get::<_,String>(7)?)))?{let (number,title,at,size,sha,root,path,kind)=row?;if number!=head&&owner!=actor.user{continue;}let mut version=json!({"number":number,"name":title,"at":at*1000,"size":size,"sha256":sha,"source":kind});if owner==actor.user{version["root"]=json!(root);version["path"]=json!(path);}versions.push(version);}
        let readers: Vec<String> = if owner == actor.user {
            db.prepare("SELECT person FROM file_readers WHERE file=?1 ORDER BY person")?
                .query_map([file], |r| r.get(0))?
                .collect::<std::result::Result<_, _>>()?
        } else {
            Vec::new()
        };
        Ok(
            json!({"id":file,"owner":owner,"mine":owner==actor.user,"name":name,"head":head,"archived":archived,"versions":versions,"readers":readers}),
        )
    }
    pub fn edit(
        &self,
        actor: &Actor,
        file: &str,
        action: &str,
        name: &str,
        person: &str,
        enabled: bool,
    ) -> Result<Value> {
        let (owner, head, archived, current) = self.readable(actor, file)?;
        require(
            action == "archive" || !archived,
            FileError::Conflict("Restore the file before editing or sharing it."),
        )?;
        require(owner == actor.user, FileError::Forbidden)?;
        let db = self.db()?;
        match action {
            "rename" => {
                title(name)?;
                require(
                    head < 256,
                    FileError::Conflict("The revision limit was reached."),
                )?;
                let tx = crate::workspace::write_queue::transaction(&db)?;
                tx.execute("INSERT INTO file_versions SELECT file,number+1,blob,?1,?2 FROM file_versions WHERE file=?3 AND number=?4",params![name,(core::now() as i64),file,(head as i64)])?;
                tx.execute(
                    "UPDATE file_entries SET name=?1,head=head+1 WHERE id=?2",
                    params![name, file],
                )?;
                tx.commit()?;
            }
            "archive" => {
                let tx = crate::workspace::write_queue::transaction(&db)?;
                tx.execute(
                    "UPDATE file_entries SET archived=?1 WHERE id=?2",
                    params![enabled, file],
                )?;
                if enabled {
                    tx.execute("DELETE FROM file_readers WHERE file=?1", [file])?;
                }
                tx.commit()?;
            }
            "grant" => {
                require(
                    core::valid_id(person) && person != actor.user,
                    FileError::Invalid("Choose another household member."),
                )?;
                if enabled {
                    require(
                        db.query_row::<u64, _, _>(
                            "SELECT COUNT(*) FROM file_readers WHERE file=?1",
                            [file],
                            |r| number(r, 0),
                        )? < 16,
                        FileError::Invalid("The sharing limit was reached."),
                    )?;
                    crate::workspace::write_queue::execute(&db,
                        "INSERT OR IGNORE INTO file_readers VALUES(?1,?2)",
                        params![file, person],
                    )?;
                } else {
                    crate::workspace::write_queue::execute(&db,
                        "DELETE FROM file_readers WHERE file=?1 AND person=?2",
                        params![file, person],
                    )?;
                }
            }
            _ => return Err(FileError::Invalid("Unknown file action.").into()),
        };
        let _ = current;
        self.info(actor, file)
    }
    pub fn snapshot(&self, target: &Path) -> Result<()> {
        let db = self.db()?;
        db.backup("main", target, None::<fn(rusqlite::backup::Progress)>)?;
        Ok(())
    }
}
fn id_check(value: &str) -> Result<()> {
    id(value)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct Relocation {
    pub id: String,
    pub source: String,
    pub target: String,
    pub size: u64,
    pub sha256: String,
    pub modified: i64,
}
pub(super) fn validate_relocation(entry: &Relocation) -> Result<()> {
    id(&entry.id)?;
    relative(&entry.source)?;
    relative(&entry.target)?;
    ensure!(
        entry.size <= MAX_FILE
            && entry.sha256.len() == 64
            && entry.sha256.bytes().all(|b| b.is_ascii_hexdigit()),
        "Invalid file move metadata"
    );
    Ok(())
}
pub(super) fn exists(db: &Connection) -> Result<bool> {
    Ok(db.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='file_entries'",
        [],
        |r| r.get::<_, i64>(0),
    )? != 0)
}
pub(super) fn guard_moving(db: &Connection) -> Result<()> {
    if db.table_exists(None, "music_organizer_intent")? {
        ensure!(
            !db.query_row(
                "SELECT EXISTS(SELECT 1 FROM music_organizer_intent)",
                [],
                |r| r.get::<_, bool>(0)
            )?,
            "Music has an unfinished original update"
        );
    }
    if exists(db)? {
        ensure!(
            db.query_row(
                "SELECT COUNT(*) FROM file_jobs WHERE state NOT IN ('complete','cancelled')",
                [],
                |r| r.get::<_, i64>(0)
            )? == 0,
            "Finish or cancel unfinished file operations before moving storage"
        );
    }
    Ok(())
}
pub(super) fn relocations(db: &Connection, from: &Plan, to: &Plan) -> Result<Vec<Relocation>> {
    if !exists(db)? {
        return Ok(Vec::new());
    }
    guard_moving(db)?;
    let mut result = Vec::new();
    let old = subfolder(from, App::Files);
    let new = subfolder(to, App::Files);
    for row in db
        .prepare("SELECT id,path,size,sha256,modified,kind FROM file_blobs WHERE root='originals'")?
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                number(r, 2)?,
                r.get::<_, String>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, String>(5)?,
            ))
        })?
    {
        let (id, path, size, sha256, modified, kind) = row?;
        relative(&path)?;
        let target = if kind == "uploaded"
            && !Catalog::family_upload(id.strip_prefix("b_").unwrap_or_default())
            && old != new
        {
            let suffix = Path::new(&path)
                .strip_prefix(&old)
                .context("Uploaded original outside its app folder")?;
            Path::new(&new)
                .join(suffix)
                .to_str()
                .context("Invalid original path")?
                .to_owned()
        } else {
            path.clone()
        };
        if from.data != to.data || path != target {
            result.push(Relocation {
                id,
                source: path,
                target,
                size,
                sha256,
                modified,
            });
        }
    }
    Ok(result)
}
pub(super) fn check_moving(path: &Path, entry: &Relocation, hash: bool) -> Result<()> {
    let parent = dir(path.parent().context("Missing original parent")?)?;
    let mut file = open_file(
        &parent,
        path.file_name()
            .and_then(|v| v.to_str())
            .context("Invalid original")?,
        false,
        false,
    )?;
    ensure!(
        file.metadata()?.len() == entry.size && (hash || modified(&file)? == entry.modified),
        "Original changed outside Sketos"
    );
    if hash {
        let mut sha = Sha256::new();
        let mut buf = vec![0; 128 * 1024];
        loop {
            let n = file.read(&mut buf)?;
            if n == 0 {
                break;
            }
            sha.update(&buf[..n]);
        }
        ensure!(
            format!("{:x}", sha.finalize()) == entry.sha256,
            "Move destination contains different data"
        );
    }
    Ok(())
}
pub(super) fn clear(db: &Connection) -> Result<()> {
    if exists(db)? {
        let tx = crate::workspace::write_queue::transaction(db)?;
        music::clear(&tx)?;
        audiobooks::clear(&tx)?;
        if db.table_exists(None, "app_activity")? {
            crate::workspace::write_queue::execute(&db,"DELETE FROM app_activity", [])?;
        }
        tx.execute_batch("DELETE FROM file_readers;DELETE FROM file_versions;DELETE FROM file_entries;DELETE FROM file_blobs;DELETE FROM file_jobs;")?;
        tx.commit()?;
    }
    Ok(())
}

pub(super) fn check_directory(path: &Path) -> Result<()> {
    dir(path)?;
    Ok(())
}

pub(super) fn moved_stamp(path: &Path) -> Result<i64> {
    let parent = dir(path.parent().context("Missing original parent")?)?;
    modified(&open_file(
        &parent,
        path.file_name()
            .and_then(|s| s.to_str())
            .context("Invalid original")?,
        false,
        false,
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{MetadataExt, symlink};
    fn setup() -> Result<(tempfile::TempDir, Core, Catalog, Actor)> {
        let t = tempfile::tempdir()?;
        let path = t.path().join("core");
        Core::initialize(&path)?;
        let c = Core::open(&path)?;
        let mut w = Workspace::open(&c)?;
        w.enabled.insert(App::Files);
        w.save(&c)?;
        let catalog = Catalog::open(&c)?;
        Ok((
            t,
            c,
            catalog,
            Actor {
                user: "alex".into(),
                admin: true,
            },
        ))
    }
    fn finish(c: &Catalog, a: &Actor, j: &Job) -> Result<Value> {
        c.prepare_verify(a, &j.id)?;
        let (root, file, hash, stamp) = c.verify(a, &j.id, |_| Ok(()))?;
        c.complete(a, &j.id, &root, &file, &hash, stamp)
    }
    #[test]
    fn mounted_smb_large_originals_and_registration() -> Result<()> {
        let Some(base) = std::env::var_os("HEARTH_TEST_SMB_ROOT") else {
            return Ok(());
        };
        let nas = tempfile::Builder::new()
            .prefix(".hearth-large-test-")
            .tempdir_in(base)?;
        let (_local, core, _catalog, a) = setup()?;
        let data = nas.path().join("Originals");
        fs::create_dir(&data)?;
        Workspace::open(&core)?.configure_storage_plan(
            &core,
            Some(data.to_str().unwrap()),
            None,
            None,
        )?;
        let c = Catalog::open(&core)?;
        let bytes = vec![23; CHUNK as usize + 31];
        let j = c.begin(
            &a,
            &Begin {
                operation: core::token()?,
                name: "nas.bin".into(),
                size: bytes.len() as u64,
                ..Default::default()
            },
            false,
        )?;
        c.append(&a, &j.id, 0, &bytes[..CHUNK as usize])?;
        c.append(&a, &j.id, CHUNK, &bytes[CHUNK as usize..])?;
        let info = finish(&c, &a, &j)?;
        let id = info["id"].as_str().unwrap();
        assert_eq!(c.content(&a, id, 0)?.1.size, bytes.len() as u64);
        let existing = nas.path().join("Existing");
        fs::create_dir(&existing)?;
        let raw = existing.join("old.mp4");
        fs::write(&raw, &bytes)?;
        let before = fs::metadata(&raw)?;
        let root = c.add_root(&a, &existing, "Mounted share")?;
        let job = c.begin(
            &a,
            &Begin {
                operation: core::token()?,
                name: "old.mp4".into(),
                root: root.id,
                path: "old.mp4".into(),
                ..Default::default()
            },
            true,
        )?;
        let info = finish(&c, &a, &job)?;
        assert_eq!(
            c.info(&a, info["id"].as_str().unwrap())?["versions"][0]["source"],
            "existing"
        );
        assert_eq!(before.ino(), fs::metadata(&raw)?.ino());
        Ok(())
    }
    #[test]
    fn resumable_chunks_publication_recovery_and_metadata_isolation() -> Result<()> {
        let (_t, core, c, a) = setup()?;
        let bytes = vec![57; CHUNK as usize + 123];
        let sha = format!("{:x}", Sha256::digest(&bytes));
        let request = Begin {
            operation: core::token()?,
            name: "movie.mp4".into(),
            size: bytes.len() as u64,
            sha256: sha,
            ..Default::default()
        };
        let j = c.begin(&a, &request, false)?;
        assert_eq!(j.id, c.begin(&a, &request, false)?.id);
        assert!(c.append(&a, &j.id, 1, b"bad").is_err());
        assert!(c.append(&a, &j.id, 0, &bytes).is_err());
        c.append(&a, &j.id, 0, &bytes[..CHUNK as usize])?;
        // A crash can leave uncommitted bytes beyond SQLite's durable offset.
        let (_, root) = c.root("originals")?;
        let tail = open_file(&root, &j.path, true, false)?;
        tail.set_len(CHUNK + 100)?;
        drop(tail);
        let reopened = Catalog::open(&core)?;
        reopened.append(&a, &j.id, CHUNK, &bytes[CHUNK as usize..])?;
        c.prepare_verify(&a, &j.id)?;
        let (root, file, hash, stamp) = c.verify(&a, &j.id, |_| Ok(()))?;
        let final_path = c.destination(&j);
        subdir(
            &root,
            Path::new(&final_path).parent().unwrap().to_str().unwrap(),
            true,
        )?;
        rustix::fs::renameat_with(
            &root,
            &j.path,
            &root,
            &final_path,
            rustix::fs::RenameFlags::NOREPLACE,
        )?;
        // Recover a crash between the OS rename and catalog commit.
        let (root, file2, hash2, stamp2) = c.verify(&a, &j.id, |_| Ok(()))?;
        assert!(same_root(&file, &file2)?);
        assert_eq!(hash, hash2);
        assert_eq!(stamp, stamp2);
        let item = c.complete(&a, &j.id, &root, &file2, &hash2, stamp2)?;
        let id = item["id"].as_str().unwrap();
        assert_eq!(finish(&c, &a, &j)?["id"], id);
        let mut w = Workspace::open(&core)?;
        w.enabled.insert(App::Notes);
        w.save(&core)?;
        assert_eq!(c.info(&a, id)?["head"], 1);
        let (mut f, b, _, _, _) = c.content(&a, id, 0)?;
        let mut saved = Vec::new();
        f.read_to_end(&mut saved)?;
        assert_eq!(saved, bytes);
        assert_eq!(b.size, CHUNK + 123);
        let revision = Begin {
            operation: core::token()?,
            name: "replacement.bin".into(),
            size: 3,
            target: id.into(),
            revision: 1,
            ..Default::default()
        };
        let next = c.begin(&a, &revision, false)?;
        c.append(&a, &next.id, 0, b"new")?;
        assert_eq!(finish(&c, &a, &next)?["head"], 2);
        assert_eq!(c.begin(&a, &revision, false)?.id, next.id); // Receipt survives the changed head.
        assert_eq!(c.content(&a, id, 1)?.2, "movie.mp4");
        assert_eq!(c.content(&a, id, 0)?.2, "replacement.bin");
        Ok(())
    }
    #[test]
    fn registration_preserves_originals_and_rejects_replacements_and_escapes() -> Result<()> {
        let (t, _core, c, a) = setup()?;
        let source = t.path().join("nas");
        fs::create_dir(&source)?;
        let path = source.join("music.flac");
        fs::write(&path, vec![7; 5 * 1024 * 1024])?;
        let before = fs::metadata(&path)?;
        let root = c.add_root(&a, &source, "Synology")?;
        let r = Begin {
            operation: core::token()?,
            name: "music.flac".into(),
            root: root.id.clone(),
            path: "music.flac".into(),
            ..Default::default()
        };
        let j = c.begin(&a, &r, true)?;
        let item = finish(&c, &a, &j)?;
        let id = item["id"].as_str().unwrap();
        let after = fs::metadata(&path)?;
        assert_eq!(before.ino(), after.ino());
        assert_eq!(before.mtime(), after.mtime());
        assert_eq!(before.len(), after.len());
        assert_eq!(fs::read_dir(c.root_path())?.count(), 0);
        let mut again = r.clone();
        again.operation = core::token()?;
        let j = c.begin(&a, &again, true)?;
        assert_eq!(finish(&c, &a, &j)?["id"], id);
        assert_eq!(c.count()?, 1);
        let reader = Actor {
            user: "bea".into(),
            admin: false,
        };
        assert!(c.info(&reader, id).is_err());
        c.edit(&a, id, "grant", "", "bea", true)?;
        assert_eq!(c.info(&reader, id)?["mine"], false);
        assert!(c.begin(&reader, &again, true).is_err());
        c.edit(&a, id, "grant", "", "bea", false)?;
        assert!(c.content(&reader, id, 0).is_err());
        c.edit(&a, id, "grant", "", "bea", true)?;
        c.edit(&a, id, "archive", "", "", true)?;
        c.edit(&a, id, "archive", "", "", false)?;
        assert!(c.info(&a, id)?["readers"].as_array().unwrap().is_empty());
        assert!(c.content(&reader, id, 0).is_err());
        again.operation = core::token()?;
        let j = c.begin(&a, &again, true)?;
        let (root_fd, f, hash, stamp) = c.verify(&a, &j.id, |_| Ok(()))?;
        fs::rename(&path, source.join("old.flac"))?;
        fs::write(&path, vec![7; 5 * 1024 * 1024])?;
        assert!(c.complete(&a, &j.id, &root_fd, &f, &hash, stamp).is_err());
        c.cancel(&a, &j.id)?;
        assert!(path.exists());
        for bad in ["../outside", "/etc/passwd", ".hearth-private"] {
            again.operation = core::token()?;
            again.path = bad.into();
            assert!(c.begin(&a, &again, true).is_err());
        }
        symlink(source.join("old.flac"), source.join("link.flac"))?;
        again.operation = core::token()?;
        again.path = "link.flac".into();
        assert!(c.begin(&a, &again, true).is_err());
        fs::rename(
            source.join(format!(".hearth-source-{}", r.root)),
            source.join("marker-away"),
        )?;
        assert!(c.content(&a, id, 0).is_err());
        Ok(())
    }
    #[test]
    fn moves_preserve_catalog_and_reset_keeps_registered_originals() -> Result<()> {
        let (t, core, c, a) = setup()?;
        let bytes = b"an uploaded original";
        let j = c.begin(
            &a,
            &Begin {
                operation: core::token()?,
                name: "example.bin".into(),
                size: bytes.len() as u64,
                ..Default::default()
            },
            false,
        )?;
        c.append(&a, &j.id, 0, bytes)?;
        let new_data = t.path().join("Originals");
        let new_meta = t.path().join("Library");
        fs::create_dir(&new_data)?;
        fs::create_dir(&new_meta)?;
        assert!(
            Workspace::open(&core)?
                .configure_storage_plan(
                    &core,
                    Some(new_data.to_str().unwrap()),
                    Some(new_meta.to_str().unwrap()),
                    None
                )
                .is_err()
        );
        let item = finish(&c, &a, &j)?;
        let id = item["id"].as_str().unwrap();
        let ino = c.content(&a, id, 0)?.0.metadata()?.ino();
        Workspace::open(&core)?.configure_storage_plan(
            &core,
            Some(new_data.to_str().unwrap()),
            Some(new_meta.to_str().unwrap()),
            None,
        )?;
        let c = Catalog::open(&core)?;
        assert_eq!(c.content(&a, id, 0)?.0.metadata()?.ino(), ino);
        Workspace::open(&core)?.configure_app_folder(&core, App::Files, "Documents")?;
        let c = Catalog::open(&core)?;
        assert!(
            c.info(&a, id)?["versions"][0]["path"]
                .as_str()
                .unwrap()
                .starts_with("Documents/")
        );
        assert_eq!(c.content(&a, id, 0)?.0.metadata()?.ino(), ino);
        let raw = c.content(&a, id, 0)?.1.path;
        c.snapshot(&t.path().join("backup.sqlite"))?;
        let db = Connection::open(t.path().join("backup.sqlite"))?;
        assert_eq!(
            db.query_row("SELECT count(*) FROM file_entries", [], |r| r
                .get::<_, i64>(0))?,
            1
        );
        Workspace::open_for_storage_reset(&core)?.reset_storage_plan(&core, None, None, None)?;
        let c = Catalog::open(&core)?;
        assert_eq!(c.count()?, 0);
        assert!(new_data.join(raw).exists());
        Ok(())
    }
}
