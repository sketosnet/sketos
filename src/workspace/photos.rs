//! Typed, private Photos metadata. Originals remain in the shared file catalog.
use super::*;
use large_files::{Actor, FileError};
use rusqlite::{Connection, OptionalExtension, params};
#[derive(Clone)]
pub struct Catalog(large_files::Catalog, bool, Option<PhotoAccess>);
#[derive(Clone)]
struct PhotoAccess {
    owner: String,
    spaces: Vec<Value>,
    upload: String,
}
#[path = "photos_albums.rs"]
mod albums;
#[path = "photos_browse.rs"]
mod browse;
#[path = "photo_import.rs"]
mod import;
#[path = "photos_library.rs"]
mod library;
pub use import::Naming;
#[path = "photos_coverage.rs"]
mod coverage;
#[path = "photos_metadata.rs"]
mod metadata;
#[path = "photos_places.rs"]
mod places;
#[path = "photos_preview.rs"]
mod preview;
pub use coverage::Coverage;
/// SQLite contention is recoverable; the durable scan can resume unchanged.
pub fn database_busy(error: &anyhow::Error) -> bool {
    matches!(error.downcast_ref::<rusqlite::Error>(),
        Some(rusqlite::Error::SqliteFailure(code,_)) if matches!(code.code,
            rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked))
}

#[path = "photos_relationships.rs"]
mod relationships;
#[path = "photos_tags.rs"]
mod tags;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS photos_migrations(version INTEGER PRIMARY KEY);
CREATE TABLE IF NOT EXISTS photos_items(id TEXT PRIMARY KEY,owner TEXT NOT NULL,file TEXT NOT NULL,revision INTEGER NOT NULL,kind TEXT NOT NULL CHECK(kind IN ('photo','video','other')),caption TEXT NOT NULL DEFAULT '',taken_at TEXT NOT NULL DEFAULT '',trashed INTEGER NOT NULL DEFAULT 0 CHECK(trashed IN(0,1)),FOREIGN KEY(file,revision) REFERENCES file_versions(file,number),UNIQUE(owner,file,revision));
CREATE INDEX IF NOT EXISTS photos_owner_page ON photos_items(owner,trashed,id);
CREATE TABLE IF NOT EXISTS photos_space_keys(id TEXT PRIMARY KEY);
CREATE TABLE IF NOT EXISTS photos_albums(id TEXT PRIMARY KEY,owner TEXT NOT NULL,title TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS photos_placements(album TEXT NOT NULL REFERENCES photos_albums(id),photo TEXT NOT NULL REFERENCES photos_items(id),position INTEGER NOT NULL,caption TEXT NOT NULL DEFAULT '',PRIMARY KEY(album,photo));
CREATE INDEX IF NOT EXISTS photos_album_order ON photos_placements(album,position,photo);
INSERT OR IGNORE INTO photos_migrations VALUES(1);";
fn text(s: &str, max: usize) -> Result<()> {
    ensure!(
        s.len() <= max && !s.chars().any(|c| c.is_control() && c != '\n'),
        "Invalid text"
    );
    Ok(())
}
impl Catalog {
    /// Set by the server after checking the current actor's shared Photos access.
    pub fn with_shared_albums(mut self, allowed: bool) -> Self {
        self.1 = allowed;
        self
    }
    pub fn open(core: &Core) -> Result<Self> {
        Self::initialize(large_files::Catalog::open(core)?)
    }
    pub fn open_metadata(core: &Core) -> Result<Self> {
        Self::initialize(large_files::Catalog::open_metadata(core)?)
    }
    fn initialize(files: large_files::Catalog) -> Result<Self> {
        let c = Self(files, false, None);
        let db = c.0.db()?;
        // Initialized catalogs need no DDL on browse requests. Migrate under an
        // immediate writer transaction only when the schema version changes.
        if db.table_exists(None, "photos_migrations")? {
            let version: i64 =
                db.query_row("SELECT MAX(version) FROM photos_migrations", [], |r| {
                    r.get(0)
                })?;
            if version == 10 {
                let views:i64=db.query_row("SELECT count(*) FROM sqlite_master WHERE type='view' AND name IN ('photo_album_members','shared_live_pairs','shared_live_wall','photo_space_members','private_pairs','shared_visual_videos')",[],|r|r.get(0))?;
                if views == 6 {
                    return Ok(c);
                }
            }
            ensure!((1..=10).contains(&version), "Unsupported Photos schema");
        }
        let tx = crate::workspace::write_queue::transaction(&db)?;
        let exists: bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='photos_migrations')",[],|r|r.get(0))?;
        if exists {
            let version: i64 =
                tx.query_row("SELECT MAX(version) FROM photos_migrations", [], |r| {
                    r.get(0)
                })?;
            ensure!((1..=10).contains(&version), "Unsupported Photos schema");
        }
        tx.execute_batch(SCHEMA)?;
        tx.execute_batch(import::SCHEMA)?;
        tx.execute_batch(places::SCHEMA)?;
        tx.execute_batch(import::jobs::SCHEMA)?;
        let v: i64 = tx.query_row("SELECT MAX(version) FROM photos_migrations", [], |r| {
            r.get(0)
        })?;
        if v == 1 {
            tx.execute_batch(metadata::SCHEMA)?;
            tx.execute("INSERT INTO photos_migrations VALUES(2)", [])?;
        }
        if v < 3 {
            relationships::migrate(&tx)?;
            tx.execute("INSERT INTO photos_migrations VALUES(3)", [])?;
        }
        if v < 4 {
            tx.execute_batch(browse::SCHEMA)?;
            tx.execute("INSERT INTO photos_migrations VALUES(4)", [])?;
        }
        if v < 5 {
            tx.execute_batch(import::jobs::QUEUE_MIGRATION)?;
            tx.execute("INSERT INTO photos_migrations VALUES(5)", [])?;
        }
        if v < 6 {
            tx.execute_batch(tags::SCHEMA)?;
            tx.execute("INSERT INTO photos_migrations VALUES(6)", [])?;
        }
        if v < 7 {
            tx.execute_batch(import::jobs::BATCH_MIGRATION)?;
            tx.execute("INSERT INTO photos_migrations VALUES(7)", [])?;
        }
        if v < 8 {
            tx.execute_batch(import::jobs::FILE_WINDOW_MIGRATION)?;
            tx.execute("INSERT INTO photos_migrations VALUES(8)", [])?;
        }
        if v < 9 {
            if !tx.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_xinfo('photo_shared') WHERE name='state')",[],|r|r.get::<_,bool>(0))? {
                tx.execute_batch("ALTER TABLE photo_shared ADD COLUMN state TEXT GENERATED ALWAYS AS (CASE WHEN space GLOB 'deleted:*' THEN 'deleted' WHEN space='VisualTrash' OR space GLOB 'private-trash:*' OR space GLOB 'paired-trash:*' THEN 'trash' ELSE 'active' END) VIRTUAL")?;
            }
            if !tx.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_xinfo('photo_shared') WHERE name='original_path')",[],|r|r.get::<_,bool>(0))? {
                tx.execute_batch("ALTER TABLE photo_shared ADD COLUMN original_path TEXT GENERATED ALWAYS AS (CASE WHEN space GLOB 'deleted:*' THEN NULL ELSE path END) VIRTUAL")?;
            }
            tx.execute_batch(import::TRASH_MIGRATION)?;
            tx.execute("INSERT INTO photos_migrations VALUES(9)", [])?;
        }
        if v < 10 {
            tx.execute_batch(import::VIDEO_MIGRATION)?;
            tx.execute_batch("CREATE TABLE IF NOT EXISTS photo_rotations(photo TEXT PRIMARY KEY,turns INTEGER NOT NULL CHECK(turns BETWEEN 1 AND 3))")?;
            tx.execute("INSERT INTO photos_migrations VALUES(10)", [])?;
        }
        tx.commit()?;
        Ok(c)
    }
    /// Save a reversible, additional clockwise display rotation. Derivatives
    /// stay reusable and the immutable original is never rewritten.
    pub fn rotate_photo(&self, a: &Actor, id: &str, turns: i64) -> Result<Value> {
        ensure!((0..=3).contains(&turns), "Invalid rotation");
        let db=self.0.db()?;
        let tx=crate::workspace::write_queue::transaction(&db)?;
        let allowed=if id.starts_with("shared-") {
            tx.query_row("SELECT EXISTS(SELECT 1 FROM photo_shared WHERE id=?1 AND kind='photo' AND (space=?2 OR (space='Family' AND ?3)))",params![id,format!("private:{}",a.user),a.admin&&self.1],|r|r.get::<_,bool>(0))?
        }else{
            tx.query_row("SELECT EXISTS(SELECT 1 FROM photos_items WHERE id=? AND owner=? AND kind='photo' AND trashed=0)",params![id,a.user],|r|r.get::<_,bool>(0))?
        };
        ensure!(allowed,FileError::Forbidden);
        if turns==0 {tx.execute("DELETE FROM photo_rotations WHERE photo=?",[id])?;}
        else {tx.execute("INSERT INTO photo_rotations VALUES(?,?) ON CONFLICT(photo) DO UPDATE SET turns=excluded.turns",params![id,turns])?;}
        tx.commit()?;
        Ok(json!({"id":id,"rotation":turns}))
    }
    fn owned(db: &Connection, a: &Actor, id: &str) -> Result<()> {
        ensure!(
            db.query_row(
                "SELECT 1 FROM photos_items WHERE id=?1 AND owner=?2",
                params![id, a.user],
                |_| Ok(())
            )
            .optional()?
            .is_some(),
            FileError::Forbidden
        );
        Ok(())
    }
    /// Resolve the immutable original only for its current Photos owner.
    /// Trashed items deliberately cannot be streamed or previewed until restored.
    pub fn media(
        &self,
        a: &Actor,
        id: &str,
    ) -> Result<(std::fs::File, large_files::Blob, String, u64, std::fs::File)> {
        if id.starts_with("shared-") {
            return self.shared_media(id);
        }
        let db = self.0.db()?;
        let (file, revision): (String, i64) = db.query_row(
            "SELECT p.file,p.revision FROM photos_items p JOIN file_entries f ON f.id=p.file WHERE p.id=?1 AND p.owner=?2 AND f.owner=?2 AND p.trashed=0 AND f.archived=0",
            params![id,a.user], |r| Ok((r.get(0)?,r.get(1)?))
        ).optional()?.ok_or(FileError::Missing)?;
        self.0.content(a, &file, revision.try_into()?)
    }
    /// Generate an orientation-aware JPEG without modifying or copying the original.
    /// Callers must bound concurrent generation and recheck live authorization before serving.
    pub fn preview(
        &self,
        a: &Actor,
        id: &str,
        thumbnail: bool,
    ) -> Result<(std::fs::File, u64, bool)> {
        let (original, blob, _, _, root) = self.media(a, id)?;
        self.preview_opened(original, &blob, &root, thumbnail, false)
    }
    /// Reuse an original already opened and authorized for this request.
    pub fn preview_opened(
        &self,
        original: std::fs::File,
        blob: &large_files::Blob,
        root: &std::fs::File,
        thumbnail: bool,
        refresh: bool,
    ) -> Result<(std::fs::File, u64, bool)> {
        let edge = if thumbnail { 320 } else { 1600 };
        let result = if refresh {
            preview::refreshed(original, &self.database_path(), &blob.sha256, edge)?
        } else {
            preview::cached(original, &self.database_path(), &blob.sha256, edge)?
        };
        self.0.check_root(&blob.root, root)?;
        Ok(result)
    }
    pub fn check_root(&self, root: &str, opened: &std::fs::File) -> Result<()> {
        self.0.check_root(root, opened)
    }
    pub fn database_path(&self) -> std::path::PathBuf {
        self.0.database_path()
    }
    pub fn list(&self, a: &Actor, after: &str, trash: bool) -> Result<Value> {
        let db = self.0.db()?;
        let mut q=db.prepare("SELECT p.id,p.file,p.revision,p.kind,p.caption,p.taken_at,p.trashed,v.name,COALESCE(m.captured_at,''),COALESCE(m.offset,''),coalesce((SELECT turns FROM photo_rotations WHERE photo=p.id),0) FROM photos_items p JOIN file_entries f ON f.id=p.file JOIN file_versions v ON v.file=p.file AND v.number=p.revision LEFT JOIN photos_metadata m ON m.photo=p.id AND m.status='ready' WHERE p.owner=?1 AND f.owner=?1 AND p.trashed=?2 AND p.id>?3 ORDER BY p.id LIMIT 101")?;
        let mut rows=q.query_map(params![a.user,trash,after],|r|Ok(json!({"id":r.get::<_,String>(0)?,"file":r.get::<_,String>(1)?,"revision":r.get::<_,i64>(2)?,"kind":r.get::<_,String>(3)?,"caption":r.get::<_,String>(4)?,"taken_at":r.get::<_,String>(5)?,"trashed":r.get::<_,bool>(6)?,"name":r.get::<_,String>(7)?,"captured_at":r.get::<_,String>(8)?,"offset":r.get::<_,String>(9)?,"rotation":r.get::<_,i64>(10)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
        let next = if rows.len() > 100 {
            rows.truncate(100);
            rows.last().unwrap()["id"].clone()
        } else {
            Value::Null
        };
        Ok(json!({"items":rows,"next":next}))
    }
    pub fn files(&self, a: &Actor, after: &str) -> Result<Value> {
        let db = self.0.db()?;
        let mut q=db.prepare("SELECT id,name,head FROM file_entries WHERE owner=?1 AND archived=0 AND id>?2 ORDER BY id LIMIT 101")?;
        let mut items=q.query_map(params![a.user,after],|r|Ok(json!({"id":r.get::<_,String>(0)?,"name":r.get::<_,String>(1)?,"revision":r.get::<_,i64>(2)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
        let next = if items.len() > 100 {
            items.truncate(100);
            items.last().unwrap()["id"].clone()
        } else {
            Value::Null
        };
        Ok(json!({"items":items,"next":next}))
    }
    pub fn attach(&self, a: &Actor, file: &str, revision: u64, kind: &str) -> Result<Value> {
        let revision = i64::try_from(revision)?;
        ensure!(
            matches!(kind, "photo" | "video" | "other"),
            "Invalid media kind"
        );
        let db = self.0.db()?;
        let tx = crate::workspace::write_queue::transaction(&db)?;
        ensure!(tx.query_row("SELECT 1 FROM file_entries f JOIN file_versions v ON v.file=f.id WHERE f.id=?1 AND v.number=?2 AND f.owner=?3 AND f.archived=0",params![file,revision,a.user],|_|Ok(())).optional()?.is_some(),FileError::Forbidden);
        let id: String = tx.query_row("SELECT lower(hex(randomblob(16)))", [], |r| r.get(0))?;
        tx.execute("INSERT OR IGNORE INTO photos_items(id,owner,file,revision,kind) VALUES(?1,?2,?3,?4,?5)",params![id,a.user,file,revision,kind])?;
        let id: String = tx.query_row(
            "SELECT id FROM photos_items WHERE owner=?1 AND file=?2 AND revision=?3",
            params![a.user, file, revision],
            |r| r.get(0),
        )?;
        tx.commit()?;
        Ok(json!({"id":id}))
    }
    pub fn edit(
        &self,
        a: &Actor,
        id: &str,
        caption: &str,
        taken_at: &str,
        trashed: bool,
    ) -> Result<Value> {
        text(caption, 8192)?;
        text(taken_at, 64)?;
        let db = self.0.db()?;
        let tx = crate::workspace::write_queue::transaction(&db)?;
        Self::owned(&tx, a, id)?;
        let was_trashed: bool =
            tx.query_row("SELECT trashed FROM photos_items WHERE id=?1", [id], |r| {
                r.get(0)
            })?;
        if was_trashed != trashed {
            Self::cascade_trash(&tx, a, id, trashed)?;
        }
        tx.execute(
            "UPDATE photos_items SET caption=?1,taken_at=?2,trashed=?3 WHERE id=?4",
            params![caption, taken_at, trashed, id],
        )?;
        tx.commit()?;
        Ok(json!({"id":id}))
    }
    pub fn create_album(&self, a: &Actor, title: &str) -> Result<Value> {
        text(title, 180)?;
        ensure!(!title.trim().is_empty(), "Album title required");
        let db = self.0.db()?;
        let id: String = db.query_row("SELECT lower(hex(randomblob(16)))", [], |r| r.get(0))?;
        crate::workspace::write_queue::execute(&db,
            "INSERT INTO photos_albums VALUES(?1,?2,?3)",
            params![id, a.user, title],
        )?;
        Ok(json!({"id":id}))
    }
    pub fn place(
        &self,
        a: &Actor,
        album: &str,
        photo: &str,
        position: i64,
        caption: &str,
    ) -> Result<Value> {
        text(caption, 8192)?;
        let db = self.0.db()?;
        let tx = crate::workspace::write_queue::transaction(&db)?;
        Self::owned(&tx, a, photo)?;
        ensure!(
            tx.query_row(
                "SELECT 1 FROM photos_albums WHERE id=?1 AND owner=?2",
                params![album, a.user],
                |_| Ok(())
            )
            .optional()?
            .is_some(),
            FileError::Forbidden
        );
        tx.execute("INSERT INTO photos_placements VALUES(?1,?2,?3,?4) ON CONFLICT(album,photo) DO UPDATE SET position=excluded.position,caption=excluded.caption",params![album,photo,position,caption])?;
        tx.commit()?;
        Ok(json!({"album":album,"photo":photo}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn empty_album_blocks_lossy_bundle_and_future_schema_is_untouched() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("core");
        Core::initialize(&path)?;
        let core = Core::open(&path)?;
        Workspace::open(&core)?.save(&core)?;
        let c = Catalog::open(&core)?;
        let a = Actor {
            user: "alex".into(),
            admin: true,
        };
        assert_eq!(large_files::Catalog::stored_count(&core)?, 0);
        c.create_album(&a, "Empty but valuable")?;
        assert_eq!(large_files::Catalog::stored_count(&core)?, 1);
        let db = c.0.db()?;
        crate::workspace::write_queue::execute(&db,"UPDATE photos_migrations SET version=99 WHERE version=(SELECT MAX(version) FROM photos_migrations)", [])?;
        assert!(Catalog::open(&core).is_err());
        assert_eq!(
            db.query_row("SELECT count(*) FROM photos_migrations", [], |r| r
                .get::<_, i64>(0))?,
            10
        );
        Ok(())
    }
    #[test]
    fn initialized_photos_can_browse_during_a_catalog_write() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("core");
        Core::initialize(&path)?;
        let mut core = Core::open(&path)?;
        core.claim("Fixture", "owner", &core::token()?)?;
        let mut ws = Workspace::open(&core)?;
        ws.enabled.insert(App::Photos);
        ws.save(&core)?;
        let catalog = Catalog::open(&core)?.for_user(&core, "owner");
        catalog.prepare_spaces()?;
        let db = catalog.0.db()?;
        let tx = crate::workspace::write_queue::transaction(&db)?;
        // A reserved writer lock permits other readers, but not schema or space writes.
        let browsing = Catalog::open(&core)?.for_user(&core, "owner");
        browsing.prepare_spaces()?;
        assert_eq!(browsing.shared_page("", "", "")?["total"], 0);
        tx.rollback()?;
        Ok(())
    }
    #[test]
    fn private_pinned_originals_trash_and_restart() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("core");
        Core::initialize(&path)?;
        let core = Core::open(&path)?;
        let mut ws = Workspace::open(&core)?;
        ws.enabled.insert(App::Files);
        ws.save(&core)?;
        let files = large_files::Catalog::open(&core)?;
        let a = Actor {
            user: "alex".into(),
            admin: true,
        };
        let b = Actor {
            user: "bea".into(),
            admin: true,
        };
        let j = files.begin(
            &a,
            &large_files::Begin {
                operation: core::token()?,
                name: "pixel.jpg".into(),
                size: 3,
                ..Default::default()
            },
            false,
        )?;
        files.append(&a, &j.id, 0, b"abc")?;
        files.prepare_verify(&a, &j.id)?;
        let (root, file, hash, stamp) = files.verify(&a, &j.id, |_| Ok(()))?;
        files.complete(&a, &j.id, &root, &file, &hash, stamp)?;
        let job = files.get_job(&a, &j.id)?;
        let c = Catalog::open(&core)?;
        assert!(c.attach(&b, &job.file, 1, "photo").is_err());
        let photo = c.attach(&a, &job.file, 1, "photo")?;
        let id = photo["id"].as_str().unwrap();
        assert_eq!(photo, c.attach(&a, &job.file, 1, "photo")?);
        assert!(c.edit(&b, id, "private", "", false).is_err());
        assert!(c.media(&b, id).is_err());
        assert_eq!(c.media(&a, id)?.3, 1);
        assert_eq!(c.list(&b, "", false)?["items"].as_array().unwrap().len(), 0);
        c.edit(&a, id, "caption", "2026-01-02T03:04:05+00:00", true)?;
        assert_eq!(c.list(&a, "", false)?["items"].as_array().unwrap().len(), 0);
        assert_eq!(c.list(&a, "", true)?["items"][0]["caption"], "caption");
        assert!(c.media(&a, id).is_err());
        let album = c.create_album(&a, "Family")?;
        let album = album["id"].as_str().unwrap();
        c.place(&a, album, id, 10, "placement caption")?;
        assert!(c.place(&b, album, id, 0, "").is_err());
        drop(c);
        let c = Catalog::open(&core)?;
        c.edit(&a, id, "caption", "", false)?;
        assert_eq!(c.list(&a, "", false)?["items"][0]["revision"], 1);
        assert_eq!(c.files(&a, "")?["items"].as_array().unwrap().len(), 1);
        assert_eq!(c.files(&b, "")?["items"].as_array().unwrap().len(), 0);
        Ok(())
    }
}
