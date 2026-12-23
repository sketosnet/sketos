//! Originals shared through the system Space. Only explicit imports discover files.
use super::*;
#[path = "photo_jobs.rs"]
pub(super) mod jobs;
#[path = "photo_batch.rs"]
mod batch;
#[path = "photo_trash.rs"]
mod trash;
#[path = "photo_video_similarity.rs"]
mod video_similarity;
use large_files::{open_file, subdir};
use rustix::fs::{AtFlags, Dir, FileType, RenameFlags, renameat_with};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{Read, Seek},
    os::unix::fs::MetadataExt,
};

pub(super) const SCHEMA:&str="
CREATE TABLE IF NOT EXISTS photo_import_settings(id INTEGER PRIMARY KEY CHECK(id=1), value TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS photo_shared(id TEXT PRIMARY KEY,path TEXT UNIQUE NOT NULL,source TEXT NOT NULL,captured TEXT NOT NULL,stamp TEXT NOT NULL,digest TEXT NOT NULL,kind TEXT NOT NULL,space TEXT NOT NULL DEFAULT 'Family');
CREATE INDEX IF NOT EXISTS photo_shared_timeline ON photo_shared(space,substr(captured,1,19),id);
CREATE TABLE IF NOT EXISTS photo_shared_tags(album TEXT NOT NULL REFERENCES photos_albums(id),photo TEXT NOT NULL,position INTEGER NOT NULL,PRIMARY KEY(album,photo));
CREATE INDEX IF NOT EXISTS shared_tag_photo ON photo_shared_tags(photo);
CREATE VIEW IF NOT EXISTS photo_album_members AS
 SELECT m.album,m.photo,m.position,m.caption,0 AS shared,p.owner FROM photos_placements m JOIN photos_items p ON p.id=m.photo WHERE p.trashed=0
 UNION ALL SELECT m.album,m.photo,m.position,'',1,NULL FROM photo_shared_tags m JOIN photo_shared p ON p.id=m.photo WHERE p.space='Family';
CREATE TABLE IF NOT EXISTS shared_visual(photo TEXT PRIMARY KEY,mean INTEGER,pixels BLOB,grp TEXT,reviewed INTEGER);
CREATE INDEX IF NOT EXISTS shared_visual_mean ON shared_visual(mean);
CREATE INDEX IF NOT EXISTS shared_visual_group ON shared_visual(grp);
CREATE TABLE IF NOT EXISTS photo_upload_owners(job TEXT PRIMARY KEY REFERENCES shared_imports(job) ON DELETE CASCADE,owner TEXT NOT NULL,public INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS shared_import_rules(job TEXT PRIMARY KEY REFERENCES shared_imports(job) ON DELETE CASCADE, rules TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS shared_imports(seq INTEGER PRIMARY KEY,job TEXT UNIQUE,started INTEGER,label TEXT,upload INTEGER,state TEXT,summary TEXT);
CREATE TABLE IF NOT EXISTS shared_failures(job TEXT,path TEXT,PRIMARY KEY(job,path));
CREATE TABLE IF NOT EXISTS shared_sources(photo TEXT,scope TEXT,name TEXT,stem TEXT,PRIMARY KEY(photo,scope,name));
CREATE INDEX IF NOT EXISTS shared_stems ON shared_sources(scope,stem);
CREATE INDEX IF NOT EXISTS shared_names ON shared_sources(scope,name);
CREATE TABLE IF NOT EXISTS shared_capture(photo TEXT PRIMARY KEY,identifier TEXT NOT NULL,detail TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS shared_identifiers ON shared_capture(identifier);
-- New view names also upgrade existing catalogs without rewriting any originals.
-- Prefer the same keeper as exact cleanup. Never match by filename or capture time.
CREATE VIEW IF NOT EXISTS shared_live_pairs AS
 SELECT c.photo AS member,
    (SELECT p.id FROM shared_capture x JOIN photo_shared p ON p.id=x.photo
     WHERE x.identifier=c.identifier AND p.space='Family' AND p.kind='photo'
     ORDER BY length(p.path),p.path LIMIT 1) AS still,
    (SELECT p.id FROM shared_capture x JOIN photo_shared p ON p.id=x.photo
     WHERE x.identifier=c.identifier AND p.space='Family' AND p.kind='video'
     ORDER BY length(p.path),p.path LIMIT 1) AS motion
 FROM shared_capture c WHERE c.identifier<>'' AND
    (SELECT count(DISTINCT p.kind)=2 AND (count(*)=2 OR
        (min(length(p.digest)=64 AND p.digest NOT GLOB '*[^0-9a-f]*')=1
         AND count(DISTINCT p.kind||p.digest)=2))
     FROM shared_capture x JOIN photo_shared p ON p.id=x.photo
     WHERE x.identifier=c.identifier AND p.space='Family' AND p.kind IN ('photo','video'));
CREATE VIEW IF NOT EXISTS shared_live_wall AS
 SELECT p.*,l.motion FROM photo_shared p LEFT JOIN shared_live_pairs l ON l.member=p.id
 WHERE p.space='Family' AND p.kind IN ('photo','video') AND (l.member IS NULL OR l.still=p.id);
CREATE VIEW IF NOT EXISTS photo_space_members AS
 SELECT m.*, 'Family' AS scope FROM photo_album_members m
 UNION ALL SELECT t.album,t.photo,t.position,'',1,NULL,p.space FROM photo_shared_tags t
 JOIN photo_shared p ON p.id=t.photo WHERE p.space LIKE 'private:%' AND p.kind IN ('photo','video') AND p.id NOT IN (SELECT motion FROM private_pairs);
CREATE VIEW IF NOT EXISTS private_pairs AS
 SELECT p.space,c.identifier,
 max(CASE WHEN p.kind='photo' THEN p.id END) still,
 max(CASE WHEN p.kind='video' THEN p.id END) motion
 FROM photo_shared p JOIN shared_capture c ON c.photo=p.id
 WHERE p.space GLOB 'private:*' AND c.identifier<>'' AND p.kind IN ('photo','video')
 GROUP BY p.space,c.identifier HAVING count(*)=2 AND count(DISTINCT p.kind)=2;
CREATE INDEX IF NOT EXISTS photo_shared_digest ON photo_shared(digest);
";
pub(super) const VIDEO_MIGRATION: &str = "
CREATE TABLE IF NOT EXISTS shared_video_checks(photo TEXT PRIMARY KEY,digest TEXT NOT NULL,duration_ms INTEGER NOT NULL CHECK(duration_ms>0),has_audio INTEGER NOT NULL);
CREATE INDEX IF NOT EXISTS shared_video_duration ON shared_video_checks(duration_ms);
CREATE VIEW IF NOT EXISTS shared_visual_videos AS
 SELECT p.id,p.digest FROM photo_shared p WHERE p.space='Family' AND p.kind='video'
 AND NOT EXISTS(SELECT 1 FROM shared_live_pairs l WHERE l.member=p.id AND l.still IS NOT NULL);
";
pub(super) const TRASH_MIGRATION: &str = "
CREATE TABLE IF NOT EXISTS photo_trash_purge_items(job TEXT NOT NULL,ordinal INTEGER NOT NULL,photo TEXT NOT NULL,path TEXT NOT NULL,stamp TEXT NOT NULL,digest TEXT NOT NULL,space TEXT NOT NULL,scope TEXT NOT NULL,done INTEGER NOT NULL DEFAULT 0,removed INTEGER NOT NULL DEFAULT 0,bytes INTEGER NOT NULL DEFAULT 0,PRIMARY KEY(job,photo));
CREATE INDEX IF NOT EXISTS photo_trash_purge_order ON photo_trash_purge_items(job,done,ordinal);
";
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Naming {
    pub folder: String,
    pub filename: String,
    pub rename: bool,
    // Accept saved preferences and clients from before automatic organization was retired.
    #[serde(default, rename = "organize", skip_serializing)]
    _legacy_organize: bool,
    #[serde(default)]
    pub delete_duplicates: bool,
    #[serde(default)]
    pub reimport_deleted: bool,
}
impl Default for Naming {
    fn default() -> Self {
        Self {
            folder: "YYYY/MM".into(),
            filename: "YYYY-MM-DD HH-mm-SS-X".into(),
            rename: false,
            _legacy_organize: false,
            delete_duplicates: false,
            reimport_deleted: false,
        }
    }
}
fn valid(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 255
        && !s.starts_with('.')
        && !s.contains(['/', '\\'])
        && !s.chars().any(char::is_control)
}
fn relative(path: &str) -> bool {
    path.is_empty() || path.len() <= 3500 && path.split('/').all(valid)
}
fn join(path: &str, name: &str) -> String {
    if path.is_empty() {
        name.into()
    } else {
        format!("{path}/{name}")
    }
}
fn split(path: &str) -> (&str, &str) {
    path.rsplit_once('/').unwrap_or(("", path))
}
fn date_pattern(pattern: &str, date: &str) -> Result<String> {
    ensure!(date.is_ascii() && date.len() >= 19, "invalid date");
    let month = date[5..7].parse::<usize>()?;
    let months = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    ensure!((1..=12).contains(&month), "invalid month");
    let mut rest = pattern;
    let mut out = String::new();
    while !rest.is_empty() {
        let mut matched = false;
        for (token, value) in [
            ("YYYY", &date[..4]),
            ("MMMM", months[month - 1]),
            ("MM", &date[5..7]),
            ("DD", &date[8..10]),
            ("HH", &date[11..13]),
            ("mm", &date[14..16]),
            ("SS", &date[17..19]),
        ] {
            if let Some(r) = rest.strip_prefix(token) {
                out.push_str(value);
                rest = r;
                matched = true;
                break;
            }
        }
        if !matched {
            ensure!(rest.starts_with([' ', '-', '_', '/']), "invalid pattern");
            out.push(rest.as_bytes()[0] as char);
            rest = &rest[1..];
        }
    }
    Ok(out)
}
impl Naming {
    fn validate(&self) -> Result<()> {
        let sample = "2026:07:14 14:32:05";
        ensure!(
            self.folder.len() <= 100 && self.filename.len() <= 100,
            "too long"
        );
        let path = date_pattern(&self.folder, sample)?;
        let base = date_pattern(
            self.filename.strip_suffix("-X").unwrap_or(&self.filename),
            sample,
        )?;
        ensure!(
            relative(&path)
                && path
                    .split('/')
                    .all(|p| p.trim() == p && p.contains(char::is_alphanumeric))
                && valid(&base)
                && base.trim() == base
                && base.contains(char::is_alphanumeric),
            "invalid pattern"
        );
        Ok(())
    }
    fn target(&self, source: &str, capture: &str, n: u32) -> Result<(String, String)> {
        let (stem, ext) = source.rsplit_once('.').context("missing extension")?;
        let folder = if capture.is_empty() {
            "Undated".into()
        } else {
            date_pattern(&self.folder, capture)?
        };
        let mut name = if !capture.is_empty() && self.rename {
            date_pattern(
                self.filename.strip_suffix("-X").unwrap_or(&self.filename),
                capture,
            )?
        } else {
            stem.to_owned()
        };
        if n > 0 {
            name.push_str(&format!("-{n}"));
        }
        name.push('.');
        name.push_str(ext);
        ensure!(valid(&name), "invalid name");
        Ok((folder, name))
    }
}
fn open_folder(root: &File, path: &str) -> Result<File> {
    ensure!(relative(path), "invalid folder");
    if path.is_empty() {
        Ok(root.try_clone()?)
    } else {
        Ok(subdir(root, path, false)?)
    }
}
fn stamp(f: &File) -> Result<String> {
    let m = f.metadata()?;
    ensure!(m.is_file() && m.nlink() == 1, "linked file");
    Ok(format!(
        "{}:{}:{}:{}:{}",
        m.dev(),
        m.ino(),
        m.len(),
        m.mtime(),
        m.mtime_nsec()
    ))
}
// Overlap upcoming EXIF and small-file hash reads with the current file's
// visual sample and durable commit. Bound the speculative read-ahead.
type ImportFields = (String, String, String, bool, places::Index);
struct Prepared {
    stamp: String,
    fields: ImportFields,
    digest: Option<String>,
}
fn digest(file: &mut File) -> Result<String> {
    file.rewind()?;
    let mut hash = Sha256::new();
    std::io::copy(file, &mut hash)?;
    Ok(format!("{:x}", hash.finalize()))
}
struct MetadataRead(Option<std::thread::JoinHandle<Result<Prepared>>>);
impl MetadataRead {
    fn start(
        db: &Connection,
        root: &File,
        prefix: &str,
        path: &str,
        reader: metadata::ScanReader,
    ) -> Result<Self> {
        ensure!(
            relative(path) && !private_folder(path) && !sidecar(path),
            "not new media"
        );
        let skip = db
            .prepare_cached(
                "SELECT EXISTS(SELECT 1 FROM photo_shared WHERE path=?1)
          OR EXISTS(SELECT 1 FROM file_blobs WHERE root='originals' AND path=?2 COLLATE NOCASE)",
            )?
            .query_row(params![path, join(prefix, path)], |r| r.get::<_, bool>(0))?;
        ensure!(!skip, "already indexed");
        let root = root.try_clone()?;
        let path = path.to_owned();
        let handle = std::thread::Builder::new()
            .name("photo-metadata".into())
            .spawn(move || {
                let mut file = open_file(&root, &path, false, false)?;
                let before = stamp(&file)?;
                let fields = reader.fields(file.try_clone()?)?;
                // Keep large sequential reads out of speculative work. Bound
                // the bytes we can read ahead of a cancellation or a stream.
                let digest = if file.metadata()?.len() <= 8 * 1024 * 1024 {
                    Some(digest(&mut file)?)
                } else {
                    None
                };
                ensure!(stamp(&file)? == before, "file changed");
                Ok(Prepared {
                    stamp: before,
                    fields,
                    digest,
                })
            })?;
        Ok(Self(Some(handle)))
    }
    fn finish(mut self, expected: &str) -> Option<Prepared> {
        let read = self.0.take()?.join().ok()?.ok()?;
        (read.stamp == expected).then_some(read)
    }
}
impl Drop for MetadataRead {
    fn drop(&mut self) {
        if let Some(handle) = self.0.take() {
            let _ = handle.join();
        }
    }
}

// A digest is only a lookup key. Verify the actual shared original still exists.
fn matches_original(root: &File, path: &str, expected: &str, incoming: &mut File) -> Result<bool> {
    ensure!(relative(path), "invalid original");
    let mut original = open_file(root, path, false, false)?;
    let a = original.metadata()?;
    let b = incoming.metadata()?;
    if (a.dev(), a.ino()) == (b.dev(), b.ino())
        || a.len() == 0
        || a.len() != b.len()
        || stamp(&original)? != expected
    {
        return Ok(false);
    }
    incoming.rewind()?;
    let mut left = vec![0; 65536];
    let mut right = vec![0; 65536];
    let mut remaining = a.len();
    while remaining > 0 {
        let n = remaining.min(left.len() as u64) as usize;
        original.read_exact(&mut left[..n])?;
        incoming.read_exact(&mut right[..n])?;
        if left[..n] != right[..n] {
            return Ok(false);
        }
        remaining -= n as u64;
    }
    Ok(stamp(&original)? == expected)
}

fn sidecar(name: &str) -> bool {
    name.rsplit_once('.')
        .is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("aae") || ext.eq_ignore_ascii_case("xmp"))
}
fn previously_deleted(db: &Connection, scope: &str, hash: &str) -> Result<bool> {
    let trash=if scope=="Family" {"VisualTrash".to_owned()} else {format!("private-trash:{}",scope.strip_prefix("private:").unwrap_or(scope))};
    Ok(db.query_row("SELECT EXISTS(SELECT 1 FROM photo_shared p LEFT JOIN photo_shared parent ON p.space GLOB 'paired-trash:*' AND parent.id=substr(p.space,14)
          WHERE p.digest=?1 AND (p.space=?2 OR p.space=?3 OR parent.space=?3))",
        params![hash,format!("deleted:{scope}"),trash],|r|r.get(0))?)
}
fn source(db: &rusqlite::Connection, id: &str, scope: &str, name: &str) -> Result<()> {
    let name = name.to_lowercase();
    let stem = name.rsplit_once('.').context("extension")?.0;
    crate::workspace::write_queue::execute(&db,
        "INSERT OR IGNORE INTO shared_sources VALUES(?,?,?,?)",
        params![id, scope, name, stem],
    )?;
    Ok(())
}
fn media_name(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(_, ext)| {
        matches!(
            ext.to_ascii_lowercase().as_str(),
            "aae"
                | "xmp"
                | "jpeg"
                | "jpg"
                | "heic"
                | "heif"
                | "png"
                | "gif"
                | "webp"
                | "avif"
                | "tiff"
                | "tif"
                | "dng"
                | "cr2"
                | "nef"
                | "arw"
                | "mov"
                | "mp4"
                | "m4v"
                | "webm"
                | "mkv"
                | "avi"
        )
    })
}
fn entries(folder: &File) -> Result<Vec<(String, bool)>> {
    let mut result = vec![];
    for row in Dir::read_from(folder)? {
        let row = row?;
        let Ok(name) = row.file_name().to_str() else {
            continue;
        };
        if !valid(name) {
            continue;
        }
        let kind = match row.file_type() {
            FileType::Unknown => FileType::from_raw_mode(
                rustix::fs::statat(folder, name, AtFlags::SYMLINK_NOFOLLOW)?.st_mode,
            ),
            other => other,
        };
        if kind == FileType::Directory || kind == FileType::RegularFile && media_name(name) {
            ensure!(result.len() < 100000, "directory limit");
            result.push((name.to_owned(), kind == FileType::Directory));
        }
    }
    result.sort();
    Ok(result)
}
fn private_folder(path: &str) -> bool {
    path.split('/')
        .next()
        .is_some_and(|s| s.eq_ignore_ascii_case("Hearth Private Uploads"))
}
fn collect(root: &File, path: &str, files: &mut Vec<String>, depth: usize) -> Result<()> {
    ensure!(depth < 64, "directory depth");
    for (name, folder) in entries(&open_folder(root, path)?)? {
        let path = join(path, &name);
        // Review is only scanned when the user explicitly chooses it.
        if private_folder(&path) || path.eq_ignore_ascii_case("Review") {
            continue;
        }
        if folder {
            collect(root, &path, files, depth + 1)?
        } else {
            ensure!(files.len() < 100000, "scan limit");
            files.push(path);
        }
    }
    Ok(())
}

impl Catalog {
    pub fn naming(&self) -> Result<Naming> {
        let value: Option<String> = self
            .0
            .db()?
            .query_row(
                "SELECT value FROM photo_import_settings WHERE id=1",
                [],
                |r| r.get(0),
            )
            .optional()?;
        let value: Naming = if let Some(v) = value {
            serde_json::from_str(&v)?
        } else {
            Naming::default()
        };
        value.validate()?;
        Ok(value)
    }
    pub fn save_naming(&self, value: Naming) -> Result<Value> {
        value.validate()?;
        crate::workspace::write_queue::execute(&self.0.db()?,
            "INSERT OR REPLACE INTO photo_import_settings VALUES(1,?)",
            [serde_json::to_string(&value)?],
        )?;
        Ok(json!(value))
    }
    fn photo_root(&self) -> Result<(File, File)> {
        let (_, root) = self.0.root("originals")?;
        let folder = subdir(&root, &self.0.photos_folder()?, true)?;
        Ok((root, folder))
    }
    /// Resolve an operator's path within the configured Photos originals.
    /// The actual scanner still opens every component relative to its pinned root.
    pub fn local_photo_path(&self, path: &str, folder: bool) -> Result<String> {
        let supplied = std::path::Path::new(path);
        let base = self.0.root_path().join(self.0.photos_folder()?);
        let canonical;
        let relative_path = if supplied.is_absolute() {
            if let Ok(relative) = supplied.strip_prefix(&base) {
                relative
            } else {
                // macOS and some mount layouts expose the same path through
                // an alias. Resolve it only to a location under this root.
                canonical = supplied
                    .canonicalize()
                    .context("Path must be inside Photos originals")?;
                canonical
                    .strip_prefix(base.canonicalize()?)
                    .context("Path must be inside Photos originals")?
            }
        } else {
            supplied
        };
        let relative_path = relative_path.to_str().context("Invalid path")?;
        ensure!(
            relative(relative_path) && !private_folder(relative_path),
            "Invalid Photos path"
        );
        if folder {
            let (_, root) = self.photo_root()?;
            open_folder(&root, relative_path)?;
        }
        Ok(relative_path.to_owned())
    }
    pub fn local_photo_status(&self, path: &str) -> Result<Value> {
        let path = self.local_photo_path(path, false)?;
        let db = self.0.db()?;
        let entry = db.query_row("SELECT id,kind,space,digest FROM photo_shared WHERE path=?", [&path], |r| {
            Ok(json!({"id":r.get::<_,String>(0)?,"kind":r.get::<_,String>(1)?,"space":r.get::<_,String>(2)?,"digest":r.get::<_,String>(3)?}))
        }).optional()?;
        let other: bool = db.query_row("SELECT EXISTS(SELECT 1 FROM file_blobs WHERE root='originals' AND path=? COLLATE NOCASE)",[join(&self.0.photos_folder()?,&path)],|r|r.get(0))?;
        Ok(
            json!({"path":path,"registered":entry.is_some()||other,"entry":entry,"registered_in_files":other}),
        )
    }
    pub fn folders(&self, path: &str) -> Result<Value> {
        let (_, root) = self.photo_root()?;
        ensure!(!private_folder(path), "Reserved folder");
        let children = entries(&open_folder(&root, path)?)?
            .into_iter()
            .filter_map(|(n, d)| (d && !private_folder(&join(path, &n))).then_some(n))
            .collect::<Vec<_>>();
        Ok(
            json!({"root":self.0.photos_folder()?,"folders":children,"delete_duplicates":self.naming()?.delete_duplicates}),
        )
    }
    // Each connection gets only the current member's grants. The primary file
    // stays in its original scope when a second Space receives a tag.
    pub(super) fn visible_db(&self, only: &str) -> Result<Connection> {
        let db = self.0.db()?;
        db.execute_batch("CREATE TEMP TABLE grants(id TEXT PRIMARY KEY);
        CREATE TEMP TABLE viewer(owner TEXT, family INTEGER,selected TEXT,account TEXT);
        CREATE TEMP VIEW visible_shared AS
          SELECT w.*,0 private FROM shared_live_wall w WHERE (SELECT family FROM viewer)
            AND ((SELECT selected FROM viewer) IN ('','Family') OR EXISTS(SELECT 1 FROM photo_shared_tags t JOIN grants g ON g.id=t.album WHERE t.photo=w.id));
        CREATE TEMP VIEW visible_private AS
          SELECT p.*,l.motion,1 private FROM photo_shared p
          LEFT JOIN private_pairs l ON l.still=p.id
          WHERE p.space GLOB 'private:*' AND p.kind IN ('photo','video')
          AND p.id NOT IN (SELECT motion FROM private_pairs) AND (p.space=(SELECT owner FROM viewer) OR
            EXISTS(SELECT 1 FROM photo_shared_tags t JOIN grants g ON g.id=t.album WHERE t.photo=p.id));
        CREATE TEMP VIEW visible_wall AS SELECT * FROM visible_shared UNION ALL SELECT * FROM visible_private;")?;
        let mut owner = String::new();
        let mut family = true;
        if let Some(access) = &self.2 {
            if only.is_empty() {
                owner = access.owner.clone();
            }
            family = self.1;
            for space in &access.spaces {
                if only.is_empty() || space["id"] == only {
                    db.execute(
                        "INSERT INTO grants VALUES(?)",
                        [space["id"].as_str().unwrap()],
                    )?;
                }
            }
        }
        db.execute(
            "INSERT INTO viewer VALUES(?,?,?,?)",
            params![
                owner,
                family,
                only,
                self.2.as_ref().map_or("", |a| a.owner.as_str())
            ],
        )?;
        Ok(db)
    }
    pub(super) fn wall_count(&self, only: &str) -> Result<i64> {
        Ok(self
            .visible_db(only)?
            .query_row("SELECT count(*) FROM visible_wall", [], |r| r.get(0))?)
    }
    pub fn library_page(&self, after: &str, filter: &str, year: &str, only: &str) -> Result<Value> {
        self.place_page(after, filter, year, only, "", "")
    }
    pub fn place_page(
        &self,
        after: &str,
        filter: &str,
        year: &str,
        only: &str,
        place: &str,
        camera: &str,
    ) -> Result<Value> {
        self.place_page_part(after, filter, year, only, place, camera, "")
    }
    pub fn place_page_part(
        &self,
        after: &str,
        filter: &str,
        year: &str,
        only: &str,
        place: &str,
        camera: &str,
        part: &str,
    ) -> Result<Value> {
        ensure!(
            matches!(part, "" | "items" | "facets") && (part != "facets" || after.is_empty()),
            "Invalid photo page part"
        );
        ensure!(
            only.is_empty()
                || self
                    .2
                    .as_ref()
                    .is_some_and(|a| a.spaces.iter().any(|s| s["id"] == only)),
            "unavailable Space"
        );
        let db = self.visible_db(only)?;
        if !place.is_empty() {
            places::filter(&db, place)?;
        }
        self.wall_page(db, after, filter, year, !place.is_empty(), camera, part)
    }
    pub fn shared_page(&self, after: &str, filter: &str, year: &str) -> Result<Value> {
        self.wall_page(
            self.visible_db("Family")?,
            after,
            filter,
            year,
            false,
            "",
            "",
        )
    }
    fn wall_page(
        &self,
        db: Connection,
        after: &str,
        filter: &str,
        year: &str,
        by_place: bool,
        camera: &str,
        part: &str,
    ) -> Result<Value> {
        let kind = match filter {
            "photo" | "video" | "live" | "screenshot" | "similar" | "gps" => filter,
            _ => "",
        };
        let place_join = if by_place {
            "JOIN place_matches matched ON matched.id=w.id"
        } else {
            ""
        };
        // Keep the ordered shared and private streams separate so SQLite can
        // stop each at one page instead of sorting the entire visible library.
        let predicate = "((SELECT camera FROM media_filter)='' OR EXISTS(SELECT 1 FROM photo_cameras c WHERE c.digest=w.digest AND (SELECT camera FROM media_filter) IN ('m:'||c.model,'s:'||c.serial))) AND
            ((SELECT kind FROM media_filter)='' OR w.kind=(SELECT kind FROM media_filter) OR ((SELECT kind FROM media_filter)='live' AND w.motion IS NOT NULL) OR
            ((SELECT kind FROM media_filter)='gps' AND EXISTS(SELECT 1 FROM photo_coordinates g WHERE g.digest=w.digest AND g.lat IS NOT NULL AND g.lon IS NOT NULL)) OR
            ((SELECT kind FROM media_filter)='similar' AND w.id IN (
              SELECT photo FROM shared_visual WHERE reviewed=0 AND grp IN (
                SELECT v.grp FROM shared_visual v JOIN photo_shared m ON m.id=v.photo
                WHERE v.reviewed=0 AND m.space='Family' AND (m.kind='photo' OR EXISTS(SELECT 1 FROM shared_visual_videos eligible WHERE eligible.id=m.id))
                GROUP BY v.grp HAVING count(*)>1))) OR
            ((SELECT kind FROM media_filter)='screenshot' AND w.kind='photo' AND (lower(w.source) GLOB 'screenshot[ _-]*' OR lower(w.source) GLOB 'screen shot *' OR EXISTS(SELECT 1 FROM shared_capture c WHERE c.photo=w.id AND json_extract(c.detail,'$.screenshot')=1))))";
        db.execute_batch(&format!("CREATE TEMP TABLE media_filter(kind TEXT,camera TEXT);
          CREATE TEMP VIEW filtered_shared AS SELECT w.* FROM visible_shared w {place_join} WHERE {predicate};
          CREATE TEMP VIEW filtered_private AS SELECT w.* FROM visible_private w {place_join} WHERE {predicate};
          CREATE TEMP VIEW filtered_wall AS SELECT * FROM filtered_shared UNION ALL SELECT * FROM filtered_private;"))?;
        db.execute("INSERT INTO media_filter VALUES(?,?)", [kind, camera])?;
        let mut months = serde_json::Map::new();
        let mut total = 0i64;
        let mut years = std::collections::BTreeSet::new();
        if after.is_empty() && part != "items" {
            let mut groups =
                db.prepare("SELECT substr(captured,1,7),count(*) FROM filtered_wall GROUP BY 1")?;
            for group in
                groups.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?
            {
                let (month, count) = group?;
                let y = month.get(..4).unwrap_or("unknown");
                years.insert(y.to_owned());
                if year.is_empty() || year == y {
                    total += count;
                    months.insert(month, json!(count));
                }
            }
        }
        let (items, next) = if part == "facets" {
            (Vec::new(), Value::Null)
        } else {
            let cursor: String = if after.is_empty() {
                "~".into()
            } else {
                db.query_row(
                    "SELECT substr(captured,1,19) FROM photo_shared WHERE id=? AND ((space='VisualTrash' AND (SELECT family FROM viewer)) OR space=('private-trash:'||substr((SELECT account FROM viewer),9)) OR EXISTS(SELECT 1 FROM visible_wall w WHERE w.id=photo_shared.id))",
                    [after],
                    |r| r.get(0),
                )?
            };
            let page_order = "(substr(captured,1,19),id)<(?1,?2) AND (?3='' OR substr(captured,1,4)=?3 OR (?3='unknown' AND captured='')) ORDER BY substr(captured,1,19) DESC,id DESC LIMIT 101";
            let columns = "id,path,source,captured,kind,motion,private,space";
            let mut stmt=db.prepare(&format!("WITH family_page AS (SELECT {columns} FROM filtered_shared WHERE {page_order}),
                private_page AS (SELECT {columns} FROM filtered_private WHERE {page_order})
                SELECT id,path,source,captured,kind,motion,(SELECT count(*) FROM shared_visual v JOIN photo_shared m ON m.id=v.photo WHERE v.grp=(SELECT grp FROM shared_visual WHERE photo=candidates.id) AND v.reviewed=0 AND m.space='Family' AND (m.kind='photo' OR EXISTS(SELECT 1 FROM shared_visual_videos eligible WHERE eligible.id=m.id))),private,space=(SELECT account FROM viewer),coalesce((SELECT turns FROM photo_rotations WHERE photo=candidates.id),0)
                FROM (SELECT * FROM family_page UNION ALL SELECT * FROM private_page) candidates ORDER BY substr(captured,1,19) DESC,id DESC LIMIT 101"))?;
            let mut items=stmt.query_map(params![cursor,after,year],|r|{
            let path:String=r.get(1)?;
            Ok(json!({"id":r.get::<_,String>(0)?,"name":split(&path).1,"path":path,"source":r.get::<_,String>(2)?,"captured_at":r.get::<_,String>(3)?,"kind":r.get::<_,String>(4)?,"private":r.get::<_,bool>(7)?,"owned":r.get::<_,bool>(8)?,"similar":r.get::<_,i64>(6)?,"motion":r.get::<_,Option<String>>(5)?,"rotation":r.get::<_,i64>(9)?,"shared":true}))
        })?.collect::<rusqlite::Result<Vec<_>>>()?;
            let next = if items.len() > 100 {
                items.pop();
                items[99]["id"].clone()
            } else {
                Value::Null
            };
            places::label_page(&db, &mut items)?;
            (items, next)
        };
        let mut cameras = std::collections::BTreeSet::new();
        if after.is_empty() && part != "items" {
            let mut q=db.prepare("SELECT DISTINCT model,serial FROM visible_wall w JOIN photo_cameras c ON c.digest=w.digest")?;
            for pair in q.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
                let (model, serial) = pair?;
                if !model.is_empty() {
                    cameras.insert(format!("m:{model}"));
                }
                if !serial.is_empty() {
                    cameras.insert(format!("s:{serial}"));
                }
            }
        }
        Ok(
            json!({"part":part,"cameras":cameras,"items":items,"next":next,"months":months,"years":years,"total":total}),
        )
    }
    /// Resolve metadata using the same photo access policy as the original,
    /// using only catalog rows. No network storage open or writer admission.
    pub fn cached_original_info(&self, a:&Actor, id:&str)->Result<Value> {
        let db=if id.starts_with("shared-"){self.visible_db("")?}else{self.0.db()?};
        let (hash,bytes,captured,legacy_tags):(String,Option<i64>,String,Option<String>)=if id.starts_with("shared-"){
            let (hash,stamp,captured):(String,String,String)=db.query_row("SELECT digest,stamp,captured FROM photo_shared WHERE id=?1 AND ((space='Family' AND (SELECT family FROM viewer)) OR (space GLOB 'private:*' AND (space=(SELECT owner FROM viewer) OR EXISTS(SELECT 1 FROM photo_shared_tags t JOIN grants g ON g.id=t.album WHERE t.photo=?1) OR EXISTS(SELECT 1 FROM private_pairs l JOIN photo_shared_tags t ON t.photo=l.still JOIN grants g ON g.id=t.album WHERE l.motion=?1))))",[id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?.ok_or(FileError::Missing)?;
            (hash,stamp.split(':').nth(2).and_then(|size|size.parse().ok()),captured,None)
        }else{
            db.query_row("SELECT b.sha256,b.size,coalesce(nullif(p.taken_at,''),m.captured_at,''),CASE WHEN m.status='ready' THEN m.tags END FROM photos_items p JOIN file_entries f ON f.id=p.file JOIN file_versions v ON v.file=p.file AND v.number=p.revision JOIN file_blobs b ON b.id=v.blob LEFT JOIN photos_metadata m ON m.photo=p.id WHERE p.id=?1 AND p.owner=?2 AND f.owner=?2 AND p.trashed=0 AND f.archived=0",[id,&a.user],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).optional()?.ok_or(FileError::Missing)?
        };
        let raw:Option<String>=db.query_row("SELECT tags FROM photo_exif_cache WHERE digest=?",[&hash],|r|r.get(0)).optional()?.or(legacy_tags);
        let complete=raw.is_some();
        let mut tags=match raw{Some(raw)=>serde_json::from_str::<Value>(&raw)?,None=>json!({})};
        if let Some((model,serial))=db.query_row("SELECT model,serial FROM photo_cameras WHERE digest=?",[&hash],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?))).optional()?{
            if !model.is_empty(){tags["Hearth:CameraModel"]=json!(model);}
            if !serial.is_empty(){tags["Hearth:CameraSerial"]=json!(serial);}
        }
        if id.starts_with("shared-") && let Some((duration,has_audio))=db.query_row("SELECT duration_ms,has_audio FROM shared_video_checks WHERE photo=? AND digest=?",params![id,&hash],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,bool>(1)?))).optional()? {
            tags["Hearth:VideoDuration"]=json!(duration as f64 / 1000.0);
            tags["Hearth:HasAudio"]=json!(has_audio);
        }
        tags["Hearth:Rotation"]=json!(db.query_row("SELECT turns FROM photo_rotations WHERE photo=?",[id],|r|r.get::<_,i64>(0)).optional()?.unwrap_or(0));
        tags["Hearth:FileSize"]=json!(bytes);
        tags["Hearth:Captured"]=json!(captured);
        tags["Hearth:MetadataComplete"]=json!(complete);
        let mut location=places::location_value(&db,&hash,&tags)?;
        if !a.admin && let Some(fields)=location.as_object_mut(){fields.remove("place");}
        tags["Hearth:Location"]=location;
        Ok(tags)
    }
    /// Return only the fields used by the viewer and comparison badges.
    pub fn basic_original_info(&self, a: &Actor, id: &str) -> Result<Value> {
        let tags = self.cached_original_info(a, id)?;
        let get = |names: &[&str]| -> Value {
            names.iter().find_map(|name| {
                tags.get(format!("Composite:{name}"))
                    .or_else(|| tags.get(*name))
                    .or_else(|| tags.as_object()?.iter().find(|(key, _)| key.rsplit(':').next() == Some(*name)).map(|(_, value)| value))
                    .filter(|value| !value.is_null())
                    .cloned()
            }).unwrap_or(Value::Null)
        };
        Ok(json!({
            "Hearth:FileSize": tags["Hearth:FileSize"],
            "Hearth:Rotation": tags["Hearth:Rotation"],
            "Hearth:Captured": tags["Hearth:Captured"],
            "Hearth:Location": tags["Hearth:Location"],
            "Hearth:CameraModel": get(&["Model", "CameraModelName", "CameraModel"]),
            "Hearth:CameraMake": get(&["Make"]),
            "Hearth:CameraSerial": tags["Hearth:CameraSerial"],
            "Hearth:Width": get(&["ImageWidth", "ExifImageWidth", "SourceImageWidth"]),
            "Hearth:Height": get(&["ImageHeight", "ExifImageHeight", "SourceImageHeight"]),
        }))
    }
    pub fn original_info(&self, a: &Actor, id: &str) -> Result<Value> {
        let indexed=self.cached_original_info(a,id)?;
        if indexed["Hearth:MetadataComplete"]==true{return Ok(indexed);}
        let (file, blob, _, _, root) = self.media(a, id)?;
        let db = self.0.db()?;
        let cached: Option<String> = db
            .query_row(
                "SELECT tags FROM photo_exif_cache WHERE digest=?",
                [&blob.sha256],
                |r| r.get(0),
            )
            .optional()?;
        let mut tags = if let Some(raw) = cached {
            serde_json::from_str::<Value>(&raw)?
        } else {
            let tags = metadata::extract(file)?;
            self.check_root(&blob.root, &root)?;
            let (_, current, _, _, _) = self.media(a, id)?;
            ensure!(current.sha256 == blob.sha256, "Original changed");
            crate::workspace::write_queue::execute(&db,
                "INSERT OR IGNORE INTO photo_exif_cache VALUES(?,?)",
                params![blob.sha256, tags.to_string()],
            )?;
            tags
        };
        self.check_root(&blob.root, &root)?;
        let mut location=self.location_info(&blob.sha256,&tags)?;
        if !a.admin && let Some(fields)=location.as_object_mut(){fields.remove("place");}
        tags["Hearth:Location"]=location;
        tags["Hearth:FileSize"]=json!(blob.size);
        tags["Hearth:Captured"]=indexed["Hearth:Captured"].clone();
        for field in ["Hearth:VideoDuration","Hearth:HasAudio","Hearth:Rotation"] {
            if let Some(value)=indexed.get(field) { tags[field]=value.clone(); }
        }
        tags["Hearth:MetadataComplete"]=json!(true);
        Ok(tags)
    }
    pub(super) fn shared_media(
        &self,
        id: &str,
    ) -> Result<(File, large_files::Blob, String, u64, File)> {
        let db = self.visible_db("")?;
        let (path, expected, checksum): (String, String, String) = db.query_row(
            "SELECT path,stamp,digest FROM photo_shared WHERE id=?1 AND ((space='Family' AND (SELECT family FROM viewer)) OR (space GLOB 'private:*' AND (space=(SELECT owner FROM viewer) OR EXISTS(SELECT 1 FROM photo_shared_tags t JOIN grants g ON g.id=t.album WHERE t.photo=?1) OR EXISTS(SELECT 1 FROM private_pairs l JOIN photo_shared_tags t ON t.photo=l.still JOIN grants g ON g.id=t.album WHERE l.motion=?1))))",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        ensure!(relative(&path), "invalid path");
        let (root, folder) = self.photo_root()?;
        let mut file = open_file(&folder, &path, false, false)?;
        let current = stamp(&file)?;
        if current != expected {
            ensure!(
                digest(&mut file)? == checksum && stamp(&file)? == current,
                "Photo original changed since scan: {path}"
            );
            self.check_root("originals", &root)?;
            let updated = crate::workspace::write_queue::execute(&db,
                "UPDATE photo_shared SET stamp=? WHERE id=? AND path=? AND digest=? AND stamp=?",
                params![current, id, path, checksum, expected],
            )?;
            ensure!(updated == 1 || db.query_row("SELECT EXISTS(SELECT 1 FROM photo_shared WHERE id=? AND path=? AND digest=? AND stamp=?)",params![id,path,checksum,current],|r|r.get::<_,bool>(0))?, "Photo catalog changed during verification: {path}");
            file.rewind()?;
        }
        let size = file.metadata()?.len();
        Ok((
            file,
            large_files::Blob {
                id: id.into(),
                root: "originals".into(),
                path: join(&self.0.photos_folder()?, &path),
                size,
                sha256: checksum,
                modified: 0,
                kind: "shared-photo".into(),
            },
            split(&path).1.into(),
            1,
            root,
        ))
    }
    pub fn stage_photo(&self, name: &str) -> Result<(File, String, File)> {
        ensure!(valid(name) && media_name(name), "invalid filename");
        let (_, root) = self.photo_root()?;
        let tmp = format!(".import-{}", core::token()?);
        let file = open_file(&root, &tmp, true, true)?;
        Ok((root, tmp, file))
    }
    pub fn scan_photos<G>(
        &self,
        folder: &str,
        upload: Option<(&str, &str, &str)>,
        authorize: impl Fn() -> Result<G>,
    ) -> Result<Value> {
        self.scan_with_progress(folder, upload, &core::token()?, authorize, |_| true)
    }
    pub fn scan_with_progress<G>(
        &self,
        folder: &str,
        upload: Option<(&str, &str, &str)>,
        job: &str,
        authorize: impl Fn() -> Result<G>,
        progress: impl Fn(Value) -> bool,
    ) -> Result<Value> {
        self.scan_with_rules(folder, upload, job, self.naming()?, authorize, progress)
    }
    pub fn scan_with_rules<G>(
        &self,
        folder: &str,
        upload: Option<(&str, &str, &str)>,
        job: &str,
        config: Naming,
        authorize: impl Fn() -> Result<G>,
        progress: impl Fn(Value) -> bool,
    ) -> Result<Value> {
        let access = self
            .2
            .as_ref()
            .filter(|a| upload.is_some() && a.upload != "Family");
        let destination = access.map_or("Family", |a| a.owner.as_str());
        ensure!(!private_folder(folder), "Reserved folder");
        config.validate()?;
        let (volume, root) = self.photo_root()?;
        let db = self.0.db()?;
        // The scan connection is long-lived. Keep the frequently visited visual
        // samples and catalog indexes warm without changing the database's
        // durability or the memory budget of short interactive connections.
        if upload.is_none() {
            db.pragma_update(None, "cache_size", -64 * 1024)?;
        }
        {
            let _guard = authorize()?;
            let tx = crate::workspace::write_queue::transaction(&db)?;
            let inserted=tx.execute("INSERT OR IGNORE INTO shared_imports(job,started,label,upload,state,summary) VALUES(?,strftime('%s','now'),?,?,'interrupted','{}')",params![job,upload.map_or(folder,|v|v.1),upload.is_some()])?;
            tx.execute(
                "INSERT OR IGNORE INTO shared_import_rules VALUES(?,?)",
                params![job, serde_json::to_string(&config)?],
            )?;
            if upload.is_some()
                && let Some(a) = &self.2
            {
                ensure!(inserted == 1, "duplicate upload job");
                tx.execute(
                    "INSERT INTO photo_upload_owners VALUES(?,?,?)",
                    params![job, a.owner, access.is_none()],
                )?;
            }
            tx.commit()?;
        }
        if upload.is_none() {
            crate::workspace::write_queue::execute(&db,
                "UPDATE shared_imports SET state='interrupted' WHERE job=? AND state='queued'",
                [job],
            )?;
        }
        let manual = upload.is_none();
        let mut paths = vec![];
        let (mut added, mut moved, mut duplicates, mut processed) = (0i64, 0i64, 0i64, 0usize);
        let (mut skipped, mut failed, mut deleted_skips) = (0, 0, 0);
        if let Some((stage, _, _)) = upload {
            ensure!(
                stage.starts_with(".import-") && !stage.contains('/'),
                "invalid stage"
            );
            paths.push(stage.into());
        } else {
            // An interrupted folder inventory has not moved any originals.
            // Discard its partial listing and enumerate again.
            if db.query_row("SELECT EXISTS(SELECT 1 FROM shared_scan_inventory WHERE job=? AND complete=0)",
                [job],|r|r.get::<_,bool>(0))? {
                let tx = crate::workspace::write_queue::transaction(&db)?;
                tx.execute("DELETE FROM shared_scan_paths WHERE job=?", [job])?;
                tx.execute("DELETE FROM shared_scan_inventory WHERE job=?", [job])?;
                tx.commit()?;
            }
            let saved = db.query_row(
                "SELECT count(*) FROM shared_scan_paths WHERE job=?",
                [job],
                |r| r.get::<_, i64>(0),
            )?;
            if saved > 0 {
                paths=db.prepare("SELECT path FROM shared_scan_paths WHERE job=? AND done=0 ORDER BY ordinal")?.query_map([job],|r|r.get(0))?.collect::<rusqlite::Result<Vec<String>>>()?;
                processed = saved as usize - paths.len();
                (added,moved,duplicates)=db.query_row("SELECT sum(added),sum(moved),sum(duplicate) FROM shared_scan_paths WHERE job=?",[job],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
                (skipped,failed,deleted_skips)=db.query_row("SELECT coalesce(sum(result IN ('skipped','previously-deleted')),0),coalesce(sum(result='error'),0),coalesce(sum(result='previously-deleted'),0) FROM shared_scan_outcomes WHERE job=?",
                    [job],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
            } else {
                collect(&root, folder, &mut paths, 0)?;
                paths.sort_by_key(|path| sidecar(path));
                // Directory enumeration is outside SQLite. Keep large file
                // inventories from holding the writer for the whole listing.
                const INVENTORY_BATCH: usize = 500;
                let batches = paths.len().div_ceil(INVENTORY_BATCH);
                for (chunk,group) in paths.chunks(INVENTORY_BATCH).enumerate() {
                    let tx = crate::workspace::write_queue::transaction(&db)?;
                    if chunk==0 {
                        tx.execute("INSERT OR REPLACE INTO shared_scan_inventory VALUES(?,0)",[job])?;
                    }
                    {
                        let mut insert = tx
                            .prepare("INSERT INTO shared_scan_paths(job,ordinal,path) VALUES(?,?,?)")?;
                        for (i, path) in group.iter().enumerate() {
                            insert.execute(params![job, (chunk*INVENTORY_BATCH+i) as i64, path])?;
                        }
                    }
                    if chunk+1 == batches {
                        tx.execute("UPDATE shared_scan_inventory SET complete=1 WHERE job=?",[job])?;
                    }
                    tx.commit()?;
                }
            }
        }

        let prefix = self.0.photos_folder()?;
        let (mut processed_bytes,mut deleted_bytes,measured):(i64,i64,i64)=db.query_row("SELECT coalesce(sum(bytes),0),coalesce(sum(bytes*duplicate),0),count(*) FROM shared_scan_sizes JOIN shared_scan_paths USING(job,path) WHERE job=? AND done=1",[job],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
        let partial = measured < processed as i64;
        let total = paths.len() + processed;
        let mut stopped = false;
        let mut denied = false;
        let mut paths = paths.into_iter();
        let readers = [
            metadata::ScanReader::default(),
            metadata::ScanReader::default(),
        ];
        let lookahead =
            std::thread::available_parallelism().map_or(1, |n| n.get().min(readers.len()));
        let mut next_reader = 0;
        let mut pending = std::collections::VecDeque::new();
        let mut batch = batch::Batch::default();
        let mut single = std::collections::HashSet::new();
        let mut outcomes = Vec::new();
        let mut last_saved = None;
        // Retry a recovered group in original order with the existing single
        // file path. Never re-process a checkpoint already published.
        macro_rules! flush_batch {
            () => {{
                let (counts, retry) = batch.flush(self, &db, &root, &volume, &prefix, job, &authorize)?;
                processed += counts.processed;
                added += counts.added;
                moved += counts.moved;
                duplicates += counts.duplicates;
                processed_bytes += counts.bytes;
                deleted_bytes += counts.deleted;
                for path in retry.into_iter().rev() {
                    single.insert(path.clone());
                    pending.push_front((path, None));
                }
            }};
        }
        loop {
            if outcomes.len() >= 10 {
                batch::flush_outcomes(&db, job, &mut outcomes)?;
            }
            if batch.ready() {
                flush_batch!();
            }
            let Some((path, mut prepared)) = pending.pop_front()
                .or_else(|| paths.next().map(|path| (path, None))) else {
                if !batch.empty() {
                    flush_batch!();
                    continue;
                }
                break;
            };
            let mut snapshot = json!({"processed":processed,"total":total,"processed_bytes":processed_bytes,"duplicate_bytes":deleted_bytes,"partial_bytes":partial,"upload":upload.is_some(),"added":added,"moved":moved,"skipped":skipped,"previously_deleted":deleted_skips,"duplicates":duplicates,"failed":failed});
            if last_saved.is_none_or(|last| processed >= last + 20) {
                last_saved = Some(processed);
                crate::workspace::write_queue::execute(&db,
                    "UPDATE shared_imports SET summary=? WHERE job=?",
                    params![snapshot.to_string(), job],
                )?;
            }
            if manual {
                snapshot["current_path"] = json!(path);
            }
            if !progress(snapshot) {
                stopped = true;
                break;
            }
            // Independent readers can overlap slow NAS reads on two cores.
            // Every result is consumed in the original order and revalidated
            // against the opened source. Only this thread mutates the catalog.
            while manual && pending.len() < lookahead {
                let Some(next) = paths.next() else { break };
                let reader = readers[next_reader].clone();
                next_reader = (next_reader + 1) % lookahead;
                let work = MetadataRead::start(&db, &root, &prefix, &next, reader).ok();
                pending.push_back((next, work));
            }
            ensure!(relative(&path) || upload.is_some(), "invalid path");
            if db.query_row("SELECT EXISTS(SELECT 1 FROM file_blobs WHERE root='originals' AND path=? COLLATE NOCASE)",[join(&prefix,&path)],|r|r.get::<_,bool>(0))?{
                skipped+=1;processed+=1;
                if manual {
                    outcomes.push(batch::Outcome {path,bytes:0,failed:false,previously_deleted:false});
                }
                continue;
            }
            let (parent, name) = split(&path);
            let scope =
                upload.map_or_else(|| format!("folder:{parent}"), |v| format!("upload:{}", v.2));
            let incoming = upload.map_or(name, |v| v.1);
            if db.query_row(
                "SELECT EXISTS(SELECT 1 FROM photo_shared WHERE path=? AND space<>'Family')",
                [&path],
                |r| r.get::<_, bool>(0),
            )? {
                skipped += 1;
                processed += 1;
                if manual {
                    outcomes.push(batch::Outcome {path,bytes:0,failed:false,previously_deleted:false});
                }
                continue;
            }
            let previous: Option<(String, String, String, String, String, String)> = db
                .query_row(
                    "SELECT id,source,captured,stamp,digest,kind FROM photo_shared WHERE path=?",
                    [&path],
                    |r| {
                        Ok((
                            r.get(0)?,
                            r.get(1)?,
                            r.get(2)?,
                            r.get(3)?,
                            r.get(4)?,
                            r.get(5)?,
                        ))
                    },
                )
                .optional()?;
            let single_file = single.remove(&path);
            if manual && previous.is_none() && !sidecar(&path) && !single_file {
                if let Ok(Some(plan)) = batch.prepare(&db, &root, &config, &path, &mut prepared) {
                    batch.push(plan);
                    continue;
                }
            }
            // A sidecar or an exact match dependent on the current batch
            // needs to observe the completed group before individual import.
            if !batch.empty() {
                single.insert(path.clone());
                pending.push_front((path, prepared));
                flush_batch!();
                continue;
            }
            let mut bytes = 0i64;
            let mut attempted_stamp = None;
            let skipped_before = skipped;
            let deleted_before = deleted_skips;
            let mut attempts = 0;
            let task = loop {
                let task = (|| -> Result<()> {
                    let from = open_folder(&root, parent)?;
                    let mut file = open_file(&from, name, false, false)?;
                    let before = stamp(&file)?;
                    attempted_stamp = Some(before.clone());
                    bytes = i64::try_from(file.metadata()?.len())?;
                    let known = previous.as_ref().is_some_and(|p| p.3 == before);
                    if known {
                        let old = previous.as_ref().unwrap();
                        if old.5 == "photo"
                            && !db.query_row(
                                "SELECT EXISTS(SELECT 1 FROM shared_visual WHERE photo=?)",
                                [&old.0],
                                |r| r.get::<_, bool>(0),
                            )?
                            && let Ok(bytes) = sample(&file)
                        {
                            let matched = find_sample_match(&db, &old.0, &bytes)?;
                            let _guard = authorize()?;
                            self.check_root("originals", &volume)?;
                            ensure!(stamp(&file)? == before, "changed");
                            save_sample(&db, &old.0, &bytes, &matched)?;
                            file.rewind()?;
                        }
                        if !db.query_row(
                            "SELECT EXISTS(SELECT 1 FROM shared_capture WHERE photo=?)",
                            [&old.0],
                            |r| r.get::<_, bool>(0),
                        )? && old.5 != "sidecar"
                        {
                            let (_, _, identifier, _, _) =
                                metadata::import_fields(file.try_clone()?)?;
                            let _guard = authorize()?;
                            self.check_root("originals", &volume)?;
                            ensure!(stamp(&file)? == before, "changed");
                            crate::workspace::write_queue::execute(&db,
                                "INSERT OR IGNORE INTO shared_capture VALUES(?,?,'null')",
                                params![old.0, identifier],
                            )?;
                            source(&db, &old.0, &scope, name)?;
                        }
                        skipped += 1;
                        return Ok(());
                    }
                    let mut location = places::Index::default();
                    let mut content_id = String::new();
                    let mut detail = Value::Null;
                    let (id, source, date, _, hash, kind) = {
                        let mut prefetched_hash = None;
                        let (date, kind) = if sidecar(incoming) {
                            detail = Self::read_companion(
                                file.try_clone()?,
                                incoming,
                                file.metadata()?.len(),
                                || {
                                    file.rewind()?;
                                    Ok(
                                        json!({"status":"ready","metadata":{"tags":metadata::extract(file.try_clone()?)?}}),
                                    )
                                },
                            )?;
                            (String::new(), "sidecar".to_owned())
                        } else {
                            let (date, kind, identifier, screenshot, gps) = match prepared
                                .take()
                                .and_then(|read: MetadataRead| read.finish(&before))
                            {
                                Some(read) => {
                                    prefetched_hash = read.digest;
                                    read.fields
                                }
                                None => metadata::import_fields(file.try_clone()?)?,
                            };
                            location = gps;
                            if screenshot {
                                detail = json!({"screenshot":true});
                            }
                            content_id = identifier;
                            (date, kind)
                        };
                        let hash = match prefetched_hash {
                            Some(hash) => hash,
                            None => digest(&mut file)?,
                        };
                        (
                            format!("shared-{}", core::token()?),
                            upload.map_or(name, |v| v.1).to_owned(),
                            date,
                            before.clone(),
                            hash,
                            kind,
                        )
                    };
                    let (dir, _) = config.target(&source, &date, 0)?;
                    let mut keeper = None;
                    if kind != "sidecar" && config.delete_duplicates && previous.is_none() {
                        let mut lookup = db.prepare_cached(
                        "SELECT path,stamp,id FROM photo_shared WHERE digest=? AND space=? AND kind<>'sidecar'",
                    )?;
                        let rows = lookup.query_map(params![hash, destination], |r| {
                            Ok((
                                r.get::<_, String>(0)?,
                                r.get::<_, String>(1)?,
                                r.get::<_, String>(2)?,
                            ))
                        })?;
                        for row in rows {
                            let (other, expected, existing) = row?;
                            if matches_original(&root, &other, &expected, &mut file)
                                .unwrap_or(false)
                            {
                                keeper = Some((other, expected, existing));
                                break;
                            }
                        }
                    }
                    if !config.reimport_deleted && previous.is_none() && keeper.is_none() && previously_deleted(&db,destination,&hash)? {
                        skipped+=1;deleted_skips+=1;
                        return Ok(());
                    }
                    let pixels = if access.is_none() && kind == "photo" && keeper.is_none() {
                        sample(&file).ok()
                    } else {
                        None
                    };
                    // Compare pixels before acquiring the service or SQLite
                    // writer lock. The shared-import lease serializes publication.
                    let matched = pixels.as_deref().map(|pixels| {
                        find_sample_match(&db, previous.as_ref().map_or(id.as_str(), |old| old.0.as_str()), pixels)
                    }).transpose()?;
                    // A policy or storage change affects the whole job. Stop instead
                    // of reading and failing every remaining original.
                    denied = true;
                    let _guard = authorize()?;
                    if upload.is_some() {
                        ensure!(self.naming()? == config, "settings changed");
                    }
                    self.check_root("originals", &volume)?;
                    denied = false;
                    ensure!(
                        stamp(&open_file(&from, name, false, false)?)? == before,
                        "file changed"
                    );

                    if let Some((other, expected, existing)) = keeper {
                        if let Some(a) = access.filter(|a| !a.upload.is_empty()) {
                            crate::workspace::write_queue::execute(&db,
                                "INSERT OR IGNORE INTO photo_shared_tags VALUES(?,?,0)",
                                params![a.upload, existing],
                            )?;
                        }
                        // Upload staging is already cleaned up by Stage::drop.
                        if upload.is_none() {
                            // Move aside without overwriting anything, then verify both paths again.
                            let tmp = format!(".duplicate-{}", core::token()?);
                            // Persist the source alias and deletion intent with one
                            // durable commit before changing the filesystem.
                            let tx = crate::workspace::write_queue::transaction(&db)?;
                            self::source(&tx, &existing, &scope, &source)?;
                            jobs::record_change(
                                &tx,
                                &path,
                                &join(parent, &tmp),
                                &before,
                                &other,
                                &expected,
                            )?;
                            tx.commit()?;
                            if let Err(e) =
                                renameat_with(&from, name, &from, &*tmp, RenameFlags::NOREPLACE)
                            {
                                jobs::clear_change(&db)?;
                                return Err(e.into());
                            }
                            let remove = (|| -> Result<()> {
                                ensure!(
                                    stamp(&open_file(&from, &tmp, false, false)?)? == before,
                                    "incoming file changed"
                                );
                                ensure!(
                                    stamp(&open_file(&root, &other, false, false)?)? == expected,
                                    "original changed"
                                );
                                files::sync_storage_directory_fd(&from)?;
                                let tx = crate::workspace::write_queue::transaction(&db)?;
                                tx.execute(
                                    "INSERT OR REPLACE INTO shared_scan_sizes VALUES(?,?,?)",
                                    params![job, path, bytes],
                                )?;
                                tx.execute("UPDATE shared_scan_paths SET done=1,duplicate=1 WHERE job=? AND path=?",[job,&path])?;
                                tx.execute(
                                    "UPDATE shared_changes SET committed=1 WHERE slot=1",
                                    [],
                                )?;
                                tx.commit()?;
                                Ok(())
                            })();
                            if let Err(err) = remove {
                                renameat_with(&from, &*tmp, &from, name, RenameFlags::NOREPLACE)?;
                                jobs::clear_change(&db)?;
                                return Err(err);
                            }
                            rustix::fs::unlinkat(&from, &*tmp, AtFlags::empty())?;
                            files::sync_storage_directory_fd(&from)?;
                            jobs::clear_change(&db)?;
                        } else {
                            self::source(&db, &existing, &scope, &source)?;
                        }
                        deleted_bytes += bytes;
                        duplicates += 1;
                        return Ok(());
                    }
                    let linked = if kind == "sidecar" {
                        match_target(&db, &scope, &source)?
                    } else {
                        None
                    };
                    let dir = if let Some(ref linked) = linked {
                        split(linked).0.to_owned()
                    } else if kind == "sidecar" {
                        if upload.is_some() {
                            "Sidecars".into()
                        } else {
                            parent.to_owned()
                        }
                    } else {
                        dir
                    };
                    let dir = if let Some(a) = access {
                        join(
                            &format!(
                                "Hearth Private Uploads/{}",
                                a.owner.trim_start_matches("private:")
                            ),
                            &dir,
                        )
                    } else {
                        ensure!(!private_folder(&dir), "Reserved folder");
                        dir
                    };
                    let dest = if dir.is_empty() {
                        root.try_clone()?
                    } else {
                        subdir(&root, &dir, true)?
                    };
                    for n in 0..10000 {
                        let mut target_source = source.clone();
                        if let Some(ref linked) = linked {
                            let name = split(linked).1;
                            let (stem, ext) = source.rsplit_once('.').context("extension")?;
                            let base = if stem
                                .rsplit_once('.')
                                .is_some_and(|(_, e)| media_name(&format!("x.{e}")))
                            {
                                name
                            } else {
                                name.rsplit_once('.').context("extension")?.0
                            };
                            target_source = format!("{base}.{ext}");
                        }
                        let (_, target) = config.target(&target_source, &date, n)?;
                        let next = join(&dir, &target);
                        if path != next {
                            if db.query_row(
                                "SELECT EXISTS(SELECT 1 FROM photo_shared WHERE path=?)",
                                [&next],
                                |r| r.get::<_, bool>(0),
                            )? {
                                continue;
                            }
                            if upload.is_none() {
                                jobs::record_change(&db, &path, &next, &before, "", "")?;
                            }
                            if let Err(e) =
                                renameat_with(&from, name, &dest, &*target, RenameFlags::NOREPLACE)
                            {
                                if upload.is_none() {
                                    jobs::clear_change(&db)?;
                                }
                                if e == rustix::io::Errno::EXIST {
                                    continue;
                                }
                                return Err(e.into());
                            }
                        }
                        let write = (|| -> Result<()> {
                            let new_stamp = stamp(&open_file(&dest, &target, false, false)?)?;
                            ensure!(before == new_stamp, "file changed");
                            files::sync_storage_directory_fd(&dest)?;
                            files::sync_storage_directory_fd(&from)?;
                            let tx = crate::workspace::write_queue::transaction(&db)?;
                            if let Some(old) = &previous
                                && old.0 != id
                            {
                                tx.execute(
                                    "DELETE FROM photo_shared_tags WHERE photo=?",
                                    [&old.0],
                                )?;
                                if old.4 == hash {
                                    tx.execute("INSERT OR IGNORE INTO photo_tags(photo,tag,name) SELECT ?,tag,name FROM photo_tags WHERE photo=?",params![id,&old.0])?;
                                    tx.execute("INSERT OR IGNORE INTO photo_rotations(photo,turns) SELECT ?,turns FROM photo_rotations WHERE photo=?",params![id,&old.0])?;
                                }
                                tx.execute("DELETE FROM photo_tags WHERE photo=?", [&old.0])?;
                                tx.execute("DELETE FROM photo_rotations WHERE photo=?", [&old.0])?;
                            }
                            tx.execute("DELETE FROM photo_shared WHERE path=?", [&path])?;
                            tx.execute("INSERT INTO photo_shared(id,path,source,captured,stamp,digest,kind,space) VALUES(?,?,?,?,?,?,?,?)",params![id,next,source,date,new_stamp,hash,kind,destination])?;
                            if let Some(a) = access.filter(|a| !a.upload.is_empty()) {
                                tx.execute(
                                    "INSERT INTO photo_shared_tags VALUES(?,?,0)",
                                    params![a.upload, id],
                                )?;
                            }
                            self::source(&tx, &id, &scope, &source)?;
                            if kind != "sidecar" {
                                places::index(&tx, &hash, &location)?;
                            }
                            if let (Some(bytes), Some(matched)) = (&pixels, &matched) {
                                save_sample(&tx, &id, bytes, matched)?;
                            }
                            tx.execute(
                                "INSERT INTO shared_capture VALUES(?,?,?)",
                                params![id, content_id, detail.to_string()],
                            )?;
                            if manual {
                                tx.execute(
                                    "INSERT OR REPLACE INTO shared_scan_sizes VALUES(?,?,?)",
                                    params![job, path, bytes],
                                )?;
                                tx.execute("UPDATE shared_scan_paths SET done=1,added=1,moved=? WHERE job=? AND path=?",params![path!=next,job,path])?;
                            }
                            if upload.is_none() && path != next {
                                jobs::clear_change(&tx)?;
                            }
                            tx.commit()?;
                            Ok(())
                        })();
                        if let Err(e) = write {
                            if path != next {
                                if upload.is_none() {
                                    self.recover_photo_change()?;
                                } else {
                                    renameat_with(
                                        &dest,
                                        &*target,
                                        &from,
                                        name,
                                        RenameFlags::NOREPLACE,
                                    )?;
                                }
                            }
                            return Err(e);
                        }
                        added += 1;
                        if path != next {
                            moved += 1
                        }
                        return Ok(());
                    }
                    anyhow::bail!("too many collisions")
                })();
                // A durable move/delete intent is recovered by the job before retrying.
                // Only retry a file whose publication has not committed.
                if task.is_ok() || denied || !manual || attempts >= 2 {
                    break task;
                }
                if db.query_row("SELECT EXISTS(SELECT 1 FROM shared_changes) OR EXISTS(SELECT 1 FROM shared_scan_paths WHERE job=? AND path=? AND done=1)", params![job,path], |r|r.get::<_,bool>(0))? {
                break task;
            }
                attempts += 1;
                crate::diagnostics::write(
                    "media",
                    "WARN",
                    format_args!(
                        "Scan file retry {attempts}/2: {:#}",
                        task.as_ref().unwrap_err()
                    ),
                );
                std::thread::sleep(std::time::Duration::from_millis(200 * attempts));
                if !progress(
                    json!({"processed":processed,"total":total,"processed_bytes":processed_bytes,"duplicate_bytes":deleted_bytes,"partial_bytes":partial,"upload":false,"added":added,"moved":moved,"skipped":skipped,"previously_deleted":deleted_skips,"duplicates":duplicates,"failed":failed}),
                ) {
                    stopped = true;
                    break task;
                }
            };
            if denied || stopped {
                stopped = true;
                break;
            }
            processed_bytes += bytes;
            processed += 1;
            if task.as_ref().err().is_some_and(super::database_busy) {
                return Err(task.unwrap_err());
            }
            if let Err(error) = task {
                crate::diagnostics::write(
                    "media",
                    "WARN",
                    format_args!(
                        "Scan file failed after {} attempt(s): {error:#}",
                        attempts + 1
                    ),
                );
                if db.query_row("SELECT EXISTS(SELECT 1 FROM shared_changes)", [], |r| {
                    r.get::<_, bool>(0)
                })? {
                    return Err(error);
                }
                failed += 1;
                if manual {
                    let reviewed = if previous.is_none() && error.downcast_ref::<rusqlite::Error>().is_none() && !path.split('/').next().is_some_and(|dir|dir.eq_ignore_ascii_case("Review")) {
                        if let Some(before)=attempted_stamp.as_deref() {
                            match self.move_failed_to_review(&db,&root,&volume,&prefix,job,&path,before,bytes,&authorize) {
                                Ok(destination)=>destination,
                                Err(error)=>{
                                    // Stop when the storage or authorization itself
                                    // is gone; ordinary file errors stay retryable.
                                    drop(authorize()?);self.check_root("originals",&volume)?;
                                    if db.query_row("SELECT EXISTS(SELECT 1 FROM shared_changes)",[],|r|r.get::<_,bool>(0))? {return Err(error);}
                                    crate::diagnostics::write("media","WARN",format_args!("Could not move failed photo to Review: {error:#}"));
                                    None
                                }
                            }
                        }else{None}
                    }else{None};
                    if let Some(destination)=reviewed {
                        crate::diagnostics::write("media","INFO",format_args!("Moved unresolved scan file to {destination}"));
                    }else{
                        outcomes.push(batch::Outcome {path,bytes,failed:true,previously_deleted:false});
                    }
                } else {
                    crate::workspace::write_queue::execute(&db,
                        "INSERT OR IGNORE INTO shared_failures VALUES(?,?)",
                        [job, upload.map_or(&path, |v| v.1)],
                    )?;
                }
            } else if manual && skipped > skipped_before {
                outcomes.push(batch::Outcome {path,bytes,failed:false,previously_deleted:deleted_skips>deleted_before});
            }
        }
        batch::flush_outcomes(&db, job, &mut outcomes)?;
        let pruned = if manual && !denied {
            jobs::prune(&db, &root, job, folder, || {
                let guard = authorize()?;
                self.check_root("originals", &volume)?;
                Ok(guard)
            })?
        } else {
            0
        };
        let summary = json!({"processed":processed,"total":total,"processed_bytes":processed_bytes,"duplicate_bytes":deleted_bytes,"partial_bytes":partial,"upload":upload.is_some(),"pruned":pruned,"stopped":stopped,"denied":denied,"added":added,"duplicates":duplicates,"moved":moved,"skipped":skipped,"previously_deleted":deleted_skips,"failed":failed});
        {
            let state = if denied {
                "interrupted"
            } else if stopped {
                "stopped"
            } else if failed > 0 {
                "errors"
            } else {
                "complete"
            };
            crate::workspace::write_queue::execute(&db,
                "UPDATE shared_imports SET summary=?,state=? WHERE job=?",
                params![summary.to_string(), state, job],
            )?;
        }
        if manual {
            let tx = crate::workspace::write_queue::transaction(&db)?;
            tx.execute("DELETE FROM shared_scan_paths WHERE job=? AND NOT EXISTS(SELECT 1 FROM shared_jobs WHERE id=?)",[job,job])?;
            tx.execute("DELETE FROM shared_scan_inventory WHERE job=? AND NOT EXISTS(SELECT 1 FROM shared_jobs WHERE id=?)",[job,job])?;
            tx.commit()?;
        }
        Ok(summary)
    }

    /// Relocate only a stable, unregistered input after all ordinary retries.
    /// The rename and failed checkpoint use the same durable move intent as
    /// a regular import, so recovery either restores the input or preserves
    /// the completed Review copy.
    fn move_failed_to_review<G>(&self,db:&Connection,root:&File,volume:&File,prefix:&str,job:&str,path:&str,before:&str,bytes:i64,authorize:&impl Fn()->Result<G>)->Result<Option<String>> {
        drop(authorize()?);self.check_root("originals",volume)?;
        let (parent,name)=split(path);
        let from=open_folder(root,parent)?;
        if stamp(&open_file(&from,name,false,false)?)?!=before {
            return Ok(None);
        }
        let destination_dir=join("Review",parent);
        let dest=subdir(root,&destination_dir,true)?;
        for attempt in 0..100 {
            let name_at_destination=if attempt==0 {name.to_owned()} else {
                let ext=name.rsplit_once('.').map_or("",|(_,ext)|ext);
                format!("{}-{}.{}",name.rsplit_once('.').map_or(name,|(stem,_)|stem).chars().take(120).collect::<String>(),core::token()?,ext)
            };
            let target=join(&destination_dir,&name_at_destination);
            match rustix::fs::statat(&dest,&*name_at_destination,AtFlags::SYMLINK_NOFOLLOW) {
                Ok(_)=>continue,
                Err(rustix::io::Errno::NOENT)=>{},
                Err(err)=>return Err(err.into()),
            }
            {
                let tx=crate::workspace::write_queue::transaction(db)?;
                ensure!(!tx.query_row("SELECT EXISTS(SELECT 1 FROM photo_shared WHERE path IN (?1,?2)) OR EXISTS(SELECT 1 FROM file_blobs WHERE root='originals' AND path COLLATE NOCASE IN (?3,?4))",params![path,target,join(prefix,path),join(prefix,&target)],|r|r.get::<_,bool>(0))?,"Photo became registered");
                jobs::record_change(&tx,path,&target,before,"","")?;
                tx.commit()?;
            }
            let result=(||->Result<()>{
                drop(authorize()?);self.check_root("originals",volume)?;
                ensure!(stamp(&open_file(&from,name,false,false)?)?==before,"Source changed");
                renameat_with(&from,name,&dest,&*name_at_destination,RenameFlags::NOREPLACE)?;
                ensure!(stamp(&open_file(&dest,&name_at_destination,false,false)?)?==before,"Review destination changed");
                files::sync_storage_directory_fd(&from)?;files::sync_storage_directory_fd(&dest)?;
                let tx=crate::workspace::write_queue::transaction(db)?;
                tx.execute("INSERT OR REPLACE INTO shared_scan_sizes VALUES(?,?,?)",params![job,path,bytes])?;
                tx.execute("INSERT OR REPLACE INTO shared_scan_outcomes VALUES(?,?,'error')",params![job,path])?;
                tx.execute("INSERT OR IGNORE INTO shared_failures VALUES(?,?)",params![job,target])?;
                ensure!(tx.execute("UPDATE shared_scan_paths SET done=1 WHERE job=? AND path=? AND done=0",params![job,path])?==1,"Scan checkpoint changed");
                jobs::clear_change(&tx)?;
                tx.commit()?;
                Ok(())
            })();
            if let Err(error)=result {
                self.recover_photo_change()?;
                if error.downcast_ref::<rustix::io::Errno>()==Some(&rustix::io::Errno::EXIST){continue;}
                return Err(error);
            }
            return Ok(Some(target));
        }
        Ok(None)
    }

    pub fn import_history(&self, active: &str, job: &str, after: &str) -> Result<Value> {
        self.history_for(active, job, after, true)
    }
    pub fn history_for(
        &self,
        active: &str,
        job: &str,
        after: &str,
        include_shared: bool,
    ) -> Result<Value> {
        let db = self.0.db()?;
        let owner = self.2.as_ref().map_or("", |a| a.owner.as_str());
        db.execute_batch(
            "CREATE TEMP TABLE history_viewer(owner TEXT, shared INTEGER);
        CREATE TEMP VIEW visible_imports AS SELECT i.* FROM shared_imports i
        LEFT JOIN photo_upload_owners o ON i.job=o.job CROSS JOIN history_viewer v
        WHERE o.owner=v.owner OR (v.shared AND coalesce(o.public,1))",
        )?;
        db.execute(
            "INSERT INTO history_viewer VALUES(?,?)",
            params![owner, include_shared],
        )?;
        if !job.is_empty() {
            let mut query = db.prepare(
                "SELECT path FROM shared_failures JOIN visible_imports USING(job) WHERE job=? AND path>? ORDER BY path LIMIT 51",
            )?;
            let mut paths = query
                .query_map([job, after], |r| r.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            let next = if paths.len() > 50 {
                paths.pop();
                paths[49].clone()
            } else {
                String::new()
            };
            return Ok(json!({"paths":paths,"next":next}));
        }
        let mut query=db.prepare("SELECT seq,job,started,label,upload,state,summary,rules FROM visible_imports LEFT JOIN shared_import_rules USING(job) WHERE seq<? ORDER BY seq DESC LIMIT 21")?;
        let mut items = vec![];
        let mut next = String::new();
        for row in query.query_map([after.parse::<i64>().unwrap_or(i64::MAX)], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, bool>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, String>(6)?,
                r.get::<_, Option<String>>(7)?,
            ))
        })? {
            let (seq, id, started, label, upload, state, summary, rules) = row?;
            let settings = rules.and_then(|v| serde_json::from_str::<Naming>(&v).ok());
            let summary: Value = serde_json::from_str(&summary)?;
            items.push(json!({"id":id,"settings":settings,"started":started,"label":label,"upload":upload,"state":if id==active && state!="queued"{"running"}else{&state},"summary":summary}));
            if items.len() == 20 {
                next = seq.to_string();
            }
        }
        if items.len() > 20 {
            items.pop();
        } else {
            next.clear();
        }
        Ok(json!({"items":items,"next":next}))
    }
}

fn match_target(db: &rusqlite::Connection, scope: &str, name: &str) -> Result<Option<String>> {
    let key = name.rsplit_once('.').context("extension")?.0.to_lowercase();
    let field = if media_name(&key) { "name" } else { "stem" };
    let sql = format!(
        "SELECT CASE WHEN count(DISTINCT p.id)=1 THEN min(p.path) END FROM shared_sources s JOIN photo_shared p ON p.id=s.photo WHERE s.scope=? AND s.{field}=? AND p.kind='photo' AND p.space='Family'"
    );
    Ok(db.query_row(&sql, [scope, &key], |r| r.get(0))?)
}

impl Catalog {
    pub fn shared_companions(&self, id: &str, after: &str) -> Result<Value> {
        let db = self.0.db()?;
        let mut items: Vec<Value> = Vec::new();
        let mut next = String::new();
        if !id.is_empty()
            && self.2.is_some()
            && db.query_row(
                "SELECT EXISTS(SELECT 1 FROM photo_shared WHERE id=? AND space GLOB 'private:*')",
                [id],
                |r| r.get::<_, bool>(0),
            )?
        {
            let visible = self.visible_db("")?;
            let movie=visible.query_row("SELECT m.id,m.path,m.source FROM visible_wall v JOIN photo_shared m ON m.id=v.motion WHERE v.id=? AND v.private=1",[id],|r|{
                let path:String=r.get(1)?;
                Ok(json!({"id":r.get::<_,String>(0)?,"path":path,"name":split(&path).1,"source":r.get::<_,String>(2)?,"private":true}))
            }).optional()?;
            if let Some(movie) = movie {
                return Ok(json!({"items":[],"motion":movie["id"],"movie":movie}));
            }
            return Ok(json!({"items":[]}));
        }
        if self.2.is_some() && !self.1 {
            return Ok(json!({"items":[]}));
        }
        let mut candidates=db.prepare("SELECT DISTINCT p.id,p.path,p.source,s.scope FROM photo_shared p JOIN shared_sources s ON s.photo=p.id WHERE p.kind='sidecar' AND p.space='Family' AND p.id>?1 AND (?2='' OR EXISTS(SELECT 1 FROM shared_sources t WHERE t.photo=?2 AND t.scope=s.scope AND (s.stem=t.name OR s.stem=t.stem))) ORDER BY p.id LIMIT 51")?;
        for row in candidates.query_map([after, id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
            ))
        })? {
            let (key, path, name, scope) = row?;
            if items.len() >= 50 {
                next = items[49]["id"].as_str().unwrap_or_default().to_string();
                break;
            }
            let target = match_target(&db, &scope, &name)?;
            if !id.is_empty() && !db.query_row("SELECT EXISTS(SELECT 1 FROM photo_shared WHERE id=? AND path=? AND space='Family')",params![id,target],|r|r.get::<_,bool>(0))?{continue;}
            items.push(json!({"id":key,"path":path,"name":name,"target":target}));
        }
        // Duplicated stills can also be opened directly from an existing album.
        let movie = if id.is_empty() {
            None
        } else {
            db.query_row(
            "SELECT m.id,m.path,m.source FROM shared_live_pairs l
             JOIN photo_shared m ON m.id=l.motion
             JOIN photo_shared p ON p.id=l.member
             WHERE l.member=? AND p.kind='photo' AND p.space='Family'",
            [id],|r|{
                let path:String=r.get(1)?;
                Ok(json!({"id":r.get::<_,String>(0)?,"path":path,"name":split(&path).1,"source":r.get::<_,String>(2)?}))
            }).optional()?
        };
        let motion = movie.as_ref().map(|v| &v["id"]);
        Ok(json!({"items":items,"next":next,"motion":motion,"movie":movie}))
    }
    pub fn shared_detail(&self, id: &str) -> Result<Value> {
        let detail:String=self.0.db()?.query_row("SELECT c.detail FROM shared_capture c JOIN photo_shared p ON p.id=c.photo WHERE p.id=? AND p.space='Family' AND p.kind='sidecar'",[id],|r|r.get(0))?;
        Ok(serde_json::from_str(&detail)?)
    }
}
// Small, orientation-correct RGB samples are suggestions only. No similarity
// decision is allowed to enter the exact-copy deletion path.
fn sample(file: &File) -> Result<Vec<u8>> {
    let mut input = file.try_clone()?;
    input.rewind()?;
    let (mut output, len) = preview::render(input, 0)?;
    ensure!(len == 432, "invalid sample");
    let mut bytes = vec![0; 432];
    output.read_exact(&mut bytes)?;
    Ok(bytes)
}
const SAMPLE_BYTES: usize = 432;
struct VisualMatch {
    mean: i64,
    distance: u32,
    photo: Option<String>,
}
impl VisualMatch {
    fn consider(&mut self, id: &str, mean: i64, bytes: &[u8], candidate: &[u8]) {
        if self.mean.abs_diff(mean) > 6 {
            return;
        }
        if let Some(distance) = closer_sample(bytes, candidate, self.distance) {
            self.photo = Some(id.to_owned());
            self.distance = distance;
        }
    }
}
fn closer_sample(bytes: &[u8], candidate: &[u8], best: u32) -> Option<u32> {
    if candidate.len() != SAMPLE_BYTES {
        return None;
    }
    let mut distance = 0;
    for (a, &b) in bytes.iter().zip(candidate) {
        distance += u32::from(a.abs_diff(b));
        if distance >= best {
            return None;
        }
    }
    (distance < best).then_some(distance)
}
/// Read and compare candidate pixels without taking a writer permit. Only
/// look up the original's visibility when a candidate improves the best
/// distance, instead of performing thousands of random catalog lookups.
fn find_sample_match(db: &Connection, exclude: &str, bytes: &[u8]) -> Result<VisualMatch> {
    ensure!(bytes.len() == SAMPLE_BYTES, "invalid sample");
    let mean = bytes.iter().map(|&v| i64::from(v)).sum::<i64>() / SAMPLE_BYTES as i64;
    let mut matched = VisualMatch { mean, distance: (SAMPLE_BYTES * 7) as u32, photo: None };
    let mut query = db.prepare_cached(
        "SELECT photo,pixels FROM shared_visual WHERE mean BETWEEN ?1-6 AND ?1+6 AND reviewed=0 AND photo<>?2 AND length(pixels)=432"
    )?;
    let mut eligible = db.prepare_cached(
        "SELECT EXISTS(SELECT 1 FROM photo_shared WHERE id=? AND space='Family')"
    )?;
    let mut candidates = query.query(params![mean, exclude])?;
    while let Some(row) = candidates.next()? {
        let pixels = row.get_ref(1)?.as_blob()?;
        if let Some(distance) = closer_sample(bytes, pixels, matched.distance) {
            let candidate = row.get_ref(0)?.as_str()?;
            if eligible.query_row([candidate], |r| r.get::<_, bool>(0))? {
                matched.photo = Some(candidate.to_owned());
                matched.distance = distance;
                if distance == 0 {
                    break;
                }
            }
        }
    }
    Ok(matched)
}
/// Publish only a small indexed lookup and insert. If someone reviewed or
/// trashed the selected photo during comparison, don't recreate that group.
fn save_sample(db: &Connection, id: &str, bytes: &[u8], matched: &VisualMatch) -> Result<()> {
    crate::workspace::write_queue::execute(db,
        "INSERT OR IGNORE INTO shared_visual(photo,mean,pixels,grp,reviewed)
         VALUES(?1,?2,?3,coalesce((SELECT v.grp FROM shared_visual v
         JOIN photo_shared p ON p.id=v.photo WHERE v.photo=?4 AND v.reviewed=0
         AND p.space='Family'),?1),0)",
        params![id, matched.mean, bytes, matched.photo.as_deref()],
    )?;
    Ok(())
}

fn visual_members(db: &rusqlite::Connection, id: &str) -> Result<Vec<Value>> {
    let mut stmt=db.prepare("SELECT p.id,p.path,p.source,p.captured,p.kind,coalesce((SELECT turns FROM photo_rotations WHERE photo=p.id),0) FROM shared_visual v JOIN photo_shared p ON p.id=v.photo
        WHERE v.grp=(SELECT grp FROM shared_visual WHERE photo=?1 AND reviewed=0)
        AND p.space='Family' AND p.kind=(SELECT kind FROM photo_shared WHERE id=?1)
        AND (p.kind='photo' OR EXISTS(SELECT 1 FROM shared_visual_videos eligible WHERE eligible.id=p.id))
        AND v.reviewed=0 ORDER BY p.id")?;
    let mut items = Vec::new();
    for row in stmt.query_map([id],|r|{
        let path:String=r.get(1)?;
        Ok(json!({"id":r.get::<_,String>(0)?,"name":split(&path).1,"path":path,"source":r.get::<_,String>(2)?,"captured_at":r.get::<_,String>(3)?,"kind":r.get::<_,String>(4)?,"rotation":r.get::<_,i64>(5)?,"shared":true}))
    })?{
        items.push(row?);
    }
    ensure!(items.iter().any(|v| v["id"] == id), "missing group");
    Ok(items)
}

impl Catalog {
    pub fn similar(&self, id: &str) -> Result<Value> {
        let db = self.0.db()?;
        let mut items = visual_members(&db, id)?;
        places::label_page(&db, &mut items)?;
        Ok(json!({"items":items}))
    }
    pub fn review_similar(&self, id: &str, expected: &[String], keep: &[String]) -> Result<Value> {
        // This is a reversible catalog change. Review the saved group; a
        // remounted NAS may give the same originals different inode numbers.
        // Physical deletion separately verifies the original's contents.
        let db = self.0.db()?;
        let tx = crate::workspace::write_queue::transaction(&db)?;
        let items = visual_members(&tx, id)?;
        let ids = items
            .iter()
            .map(|v| v["id"].as_str().unwrap_or_default().to_owned())
            .collect::<Vec<_>>();
        ensure!(
            ids == expected
                && ids.len() > 1
                && !keep.is_empty()
                && keep.iter().all(|v| ids.contains(v)),
            "changed matches"
        );
        let group: String = tx.query_row("SELECT grp FROM shared_visual WHERE photo=? AND reviewed=0", [id], |r| r.get(0))?;
        let mut undo_members = Vec::with_capacity(ids.len());
        for key in &ids {
            let digest: String = tx.query_row("SELECT digest FROM photo_shared WHERE id=? AND space='Family'", [key], |r|r.get(0))?;
            let space = if keep.contains(key) { "Family" } else { "VisualTrash" };
            if space == "VisualTrash" {
                tx.execute(
                    "UPDATE photo_shared SET space='VisualTrash' WHERE id=?",
                    [key],
                )?;
            }
            tx.execute(
                "UPDATE shared_visual SET reviewed=1,grp=photo WHERE photo=?",
                [key],
            )?;
            undo_members.push((key, space, digest));
        }
        // The receipt and review are committed together. Older libraries
        // acquire this small, short-lived table on their first review.
        tx.execute_batch("CREATE TABLE IF NOT EXISTS shared_visual_review_undo(id TEXT PRIMARY KEY,created INTEGER NOT NULL,grp TEXT NOT NULL,members TEXT NOT NULL);")?;
        tx.execute("DELETE FROM shared_visual_review_undo WHERE created<strftime('%s','now')-3600", [])?;
        let undo = core::token()?;
        tx.execute(
            "INSERT INTO shared_visual_review_undo VALUES(?,strftime('%s','now'),?,?)",
            params![undo,group,serde_json::to_string(&undo_members)?],
        )?;
        tx.commit()?;
        Ok(json!({"ok":true,"undo":undo}))
    }
    pub fn undo_similar_review(&self, undo: &str) -> Result<Value> {
        let db = self.0.db()?;
        let tx = crate::workspace::write_queue::transaction(&db)?;
        let (group, members): (String, String) = tx.query_row(
            "SELECT grp,members FROM shared_visual_review_undo WHERE id=? AND created>=strftime('%s','now')-3600",
            [undo], |r| Ok((r.get(0)?,r.get(1)?)),
        )?;
        let members: Vec<(String,String,String)> = serde_json::from_str(&members)?;
        // Refuse to overwrite a later review, restore, deletion or replacement.
        for (id, space, digest) in &members {
            ensure!(tx.execute(
                "UPDATE photo_shared SET space='Family' WHERE id=? AND space=? AND digest=?",
                params![id,space,digest],
            )?==1, "A photo changed after the review");
            ensure!(tx.execute(
                "UPDATE shared_visual SET grp=?,reviewed=0 WHERE photo=? AND reviewed=1 AND grp=photo",
                params![group,id],
            )?==1, "A photo was reviewed again");
        }
        ensure!(tx.execute("DELETE FROM shared_visual_review_undo WHERE id=?", [undo])?==1, "Review already undone");
        tx.commit()?;
        Ok(json!({"ok":true}))
    }
    pub fn trash_photo(&self, actor: &Actor, id: &str) -> Result<Value> {
        let db = self.0.db()?;
        let tx = crate::workspace::write_queue::transaction(&db)?;
        let owner = format!("private:{}", actor.user);
        let scope: String = tx.query_row(
            "SELECT space FROM photo_shared WHERE id=? AND kind IN ('photo','video')",
            [id],
            |r| r.get(0),
        )?;
        ensure!(
            (scope == "Family" && actor.admin && self.1) || scope == owner,
            FileError::Forbidden
        );
        let pair: Option<(String, String)> = if scope == "Family" {
            tx.query_row("SELECT still,motion FROM shared_live_pairs WHERE member=?1 AND (still=?1 OR motion=?1) AND still IS NOT NULL AND motion IS NOT NULL", [id], |r| Ok((r.get(0)?,r.get(1)?))).optional()?
        } else {
            tx.query_row(
                "SELECT still,motion FROM private_pairs WHERE space=? AND (still=?2 OR motion=?2)",
                params![scope, id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?
        };
        let (primary, companion) = pair.map_or((id.to_owned(), None), |(still, motion)| {
            (still, Some(motion))
        });
        let trash = if scope == "Family" {
            "VisualTrash".to_owned()
        } else {
            format!("private-trash:{}", actor.user)
        };
        ensure!(
            tx.execute(
                "UPDATE photo_shared SET space=? WHERE id=? AND space=?",
                params![trash, primary, scope]
            )? == 1,
            "Photo changed"
        );
        let mut ids = vec![primary.clone()];
        if let Some(motion) = companion {
            ensure!(
                tx.execute(
                    "UPDATE photo_shared SET space=? WHERE id=? AND space=?",
                    params![format!("paired-trash:{primary}"), motion, scope]
                )? == 1,
                "Live Photo changed"
            );
            ids.push(motion);
        }
        tx.commit()?;
        Ok(json!({"id":primary,"ids":ids}))
    }
    pub fn visual_trash(&self, actor: &Actor, after: &str) -> Result<Value> {
        let db = self.0.db()?;
        let mut stmt=db.prepare("SELECT id,path FROM photo_shared WHERE (space=?2 OR (space='VisualTrash' AND ?3)) AND id>?1 ORDER BY id LIMIT 51")?;
        let mut items = stmt
            .query_map(
                params![
                    after,
                    format!("private-trash:{}", actor.user),
                    actor.admin && self.1
                ],
                |r| Ok(json!({"id":r.get::<_,String>(0)?,"path":r.get::<_,String>(1)?})),
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let next = if items.len() > 50 {
            items.pop();
            items[49]["id"].clone()
        } else {
            Value::Null
        };
        let usage = self.trash_usage(actor)?;
        Ok(json!({"items":items,"next":next,"usage":usage}))
    }
    pub fn restore_visual(&self, actor: &Actor, id: &str) -> Result<Value> {
        let db = self.0.db()?;
        let tx = crate::workspace::write_queue::transaction(&db)?;
        let trash: String =
            tx.query_row("SELECT space FROM photo_shared WHERE id=?", [id], |r| {
                r.get(0)
            })?;
        let scope = if trash == "VisualTrash" && actor.admin && self.1 {
            "Family".to_owned()
        } else {
            ensure!(
                trash == format!("private-trash:{}", actor.user),
                FileError::Forbidden
            );
            format!("private:{}", actor.user)
        };
        ensure!(
            tx.execute(
                "UPDATE photo_shared SET space=? WHERE id=? AND space=?",
                params![scope, id, trash]
            )? == 1,
            "already restored"
        );
        tx.execute(
            "UPDATE photo_shared SET space=? WHERE space=?",
            params![scope, format!("paired-trash:{id}")],
        )?;
        tx.commit()?;
        Ok(json!({"ok":true}))
    }
}
struct Pair {
    id: String,
    path: String,
    stamp: String,
    keeper: String,
    original: String,
    expected: String,
}
impl Pair {
    fn verify(&self, root: &File) -> Result<u64> {
        ensure!(relative(&self.path), "invalid copy");
        let mut copy = open_file(root, &self.path, false, false)?;
        ensure!(
            stamp(&copy)? == self.stamp
                && matches_original(root, &self.original, &self.expected, &mut copy)?
                && stamp(&copy)? == self.stamp,
            "changed"
        );
        Ok(copy.metadata()?.len())
    }
}

impl Catalog {
    fn duplicate_candidates(
        db: &rusqlite::Connection,
        after: &str,
        remove: Option<(&str, &str)>,
    ) -> Result<Vec<Pair>> {
        // Keep the shortest path in each group. Never infer equality from a suffix.
        let pairs=db.prepare_cached("SELECT d.id,d.path,d.stamp,k.id,k.path,k.stamp FROM photo_shared d
          JOIN photo_shared k ON k.id=(SELECT id FROM photo_shared WHERE digest=d.digest AND space='Family' AND kind<>'sidecar' ORDER BY length(path),path LIMIT 1)
          WHERE d.space='Family' AND d.kind<>'sidecar' AND length(d.digest)=64 AND d.id<>k.id AND d.id>=?1 AND d.id<>?2 AND (?3 IS NULL OR d.id=?3)
          ORDER BY d.id LIMIT 21")?.query_map(rusqlite::params![remove.map_or(after,|p|p.0),after,remove.map(|p|p.0)],|r|Ok(Pair{id:r.get(0)?,path:r.get(1)?,stamp:r.get(2)?,keeper:r.get(3)?,original:r.get(4)?,expected:r.get(5)?}))?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(pairs)
    }
    // The callback returns the live authorization guard, or None to stop.
    // Compare outside the service mutex and recheck access before each commit.
    pub fn cleanup_duplicates<G>(
        &self,
        mut checkpoint: impl FnMut(u64, u64, u64) -> Result<Option<G>>,
        mut completed: impl FnMut(Value) -> Result<()>,
    ) -> Result<bool> {
        let (volume, root) = self.photo_root()?;
        let mut db = self.0.db()?;
        let mut after = String::new();
        let (mut removed, mut bytes, mut skipped) = (0, 0, 0);
        loop {
            if checkpoint(removed, bytes, skipped)?.is_none() {
                return Ok(false);
            }
            let pairs = Self::duplicate_candidates(&db, &after, None)?;
            let more = pairs.len() > 20;
            for pair in pairs.into_iter().take(20) {
                after.clone_from(&pair.id);
                let verified = pair.verify(&root);
                let result;
                {
                    let Some(_guard) = checkpoint(removed, bytes, skipped)? else {
                        return Ok(false);
                    };
                    self.check_root("originals", &volume)?;
                    if let Ok(length) = verified {
                        self.delete_pair(&mut db, &root, &pair, true)?;
                        removed += 1;
                        bytes += length;
                        result = json!({"id":pair.id,"path":pair.path,"result":"duplicate","bytes":length});
                    } else {
                        skipped += 1;
                        result = json!({"id":pair.id,"path":pair.path,"result":"skipped"});
                    }
                }
                completed(result)?;
            }
            if !more {
                return Ok(checkpoint(removed, bytes, skipped)?.is_some());
            }
        }
    }
    pub fn duplicate_review<G>(
        &self,
        after: &str,
        remove: Option<(&str, &str)>,
        authorize: impl FnOnce() -> Result<G>,
    ) -> Result<Value> {
        let (volume, root) = self.photo_root()?;
        let mut db = self.0.db()?;
        let pairs = Self::duplicate_candidates(&db, after, remove)?;
        let Some((_, keeper)) = remove else {
            let mut items = vec![];
            let mut skipped = 0;
            for pair in pairs.iter().take(20) {
                match pair.verify(&root){
                    Ok(bytes)=>items.push(json!({"id":pair.id,"path":pair.path,"keeper":pair.keeper,"original":pair.original,"bytes":bytes})),
                    Err(_)=>skipped+=1,
                }
            }
            let _guard = authorize()?;
            self.check_root("originals", &volume)?;
            let next = if pairs.len() > 20 {
                &pairs[19].id[..]
            } else {
                ""
            };
            return Ok(json!({"items":items,"skipped":skipped,"next":next}));
        };
        let pair = pairs.first().context("missing copy")?;
        ensure!(pair.keeper == keeper, "keeper changed");
        let bytes = pair.verify(&root)?;
        let _guard = authorize()?;
        self.check_root("originals", &volume)?;
        self.delete_pair(&mut db, &root, pair, false)?;
        Ok(json!({"removed":bytes}))
    }
    fn delete_pair(
        &self,
        db: &mut rusqlite::Connection,
        root: &File,
        pair: &Pair,
        background: bool,
    ) -> Result<()> {
        let keeper = pair.keeper.as_str();
        let prefix = self.0.photos_folder()?;
        let (parent, name) = split(&pair.path);
        let from = open_folder(root, parent)?;
        let tmp = format!(".duplicate-{}", core::token()?);
        let length = open_file(&from, name, false, false)?.metadata()?.len();
        jobs::record_change(
            db,
            &pair.path,
            &join(parent, &tmp),
            &pair.stamp,
            &pair.original,
            &pair.expected,
        )?;
        let tx = crate::workspace::write_queue::transaction(&db)?;
        for (id, path, expected) in [
            (&pair.id, &pair.path, &pair.stamp),
            (&pair.keeper, &pair.original, &pair.expected),
        ] {
            ensure!(tx.query_row("SELECT EXISTS(SELECT 1 FROM photo_shared WHERE id=? AND path=? AND stamp=? AND space='Family') AND NOT EXISTS(SELECT 1 FROM file_blobs WHERE root='originals' AND path=? COLLATE NOCASE)",[id,path,expected,&join(&prefix,path)],|r|r.get::<_,bool>(0))?,"registration changed");
        }
        tx.execute("INSERT OR IGNORE INTO photo_shared_tags(album,photo,position) SELECT album,?,position FROM photo_shared_tags WHERE photo=?",[keeper,&pair.id])?;
        tx.execute("DELETE FROM photo_shared_tags WHERE photo=?", [&pair.id])?;
        tx.execute("INSERT OR IGNORE INTO photo_tags(photo,tag,name) SELECT ?,tag,name FROM photo_tags WHERE photo=?",params![keeper,&pair.id])?;
        tx.execute("DELETE FROM photo_tags WHERE photo=?", [&pair.id])?;
        tx.execute("INSERT OR IGNORE INTO shared_sources SELECT ?,scope,name,stem FROM shared_sources WHERE photo=?",[keeper,&pair.id])?;
        tx.execute("DELETE FROM shared_sources WHERE photo=?", [&pair.id])?;
        tx.execute("DELETE FROM shared_visual WHERE photo=?", [&pair.id])?;
        tx.execute("DELETE FROM shared_video_checks WHERE photo=?", [&pair.id])?;
        tx.execute("DELETE FROM photo_rotations WHERE photo=?", [&pair.id])?;
        tx.execute("DELETE FROM shared_capture WHERE photo=?", [&pair.id])?;
        tx.execute("DELETE FROM photo_shared WHERE id=?", [&pair.id])?;
        tx.execute("UPDATE shared_changes SET committed=1 WHERE slot=1", [])?;
        if background {
            tx.execute("UPDATE shared_jobs SET removed=removed+1,recovered=recovered+? WHERE kind='cleanup' AND active=1",[length as i64])?;
        }
        renameat_with(&from, name, &from, &*tmp, RenameFlags::NOREPLACE)?;
        let commit = (|| -> Result<()> {
            ensure!(
                stamp(&open_file(&from, &tmp, false, false)?)? == pair.stamp
                    && stamp(&open_file(root, &pair.original, false, false)?)? == pair.expected,
                "files changed"
            );
            files::sync_storage_directory_fd(&from)?;
            tx.commit()?;
            Ok(())
        })();
        if let Err(err) = commit {
            renameat_with(&from, &*tmp, &from, name, RenameFlags::NOREPLACE)?;
            return Err(err);
        }
        rustix::fs::unlinkat(&from, &*tmp, AtFlags::empty())?;
        files::sync_storage_directory_fd(&from)?;
        jobs::clear_change(db)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scan_lookahead_requires_matching_stamp() -> Result<()> {
        if std::process::Command::new("exiftool")
            .arg("-ver")
            .output()
            .is_err()
        {
            return Ok(());
        }
        let db = Connection::open_in_memory()?;
        crate::workspace::write_queue::execute_batch(&db,
            "CREATE TABLE photo_shared(path TEXT); CREATE TABLE file_blobs(root TEXT,path TEXT);",
        )?;
        let dir = tempfile::tempdir()?;
        let root = File::open(dir.path())?;
        let path = dir.path().join("input.jpg");
        let bytes = include_bytes!("../../tests/fixtures/photos-live.jpg");
        std::fs::write(&path, bytes)?;
        let expected = stamp(&File::open(&path)?)?;
        let reader = metadata::ScanReader::default();
        let start = || MetadataRead::start(&db, &root, "Photos", "input.jpg", reader.clone());
        let prepared = start()?.finish(&expected).context("missing lookahead")?;
        assert_eq!(
            prepared.digest,
            Some(format!("{:x}", Sha256::digest(bytes)))
        );
        assert_eq!(
            prepared.fields,
            metadata::import_fields(File::open(&path)?)?
        );
        assert!(start()?.finish("changed").is_none());
        File::options()
            .write(true)
            .open(&path)?
            .set_len(8 * 1024 * 1024 + 1)?;
        let big = stamp(&File::open(&path)?)?;
        assert!(
            start()?
                .finish(&big)
                .context("missing metadata")?
                .digest
                .is_none()
        );
        Ok(())
    }
    #[test]
    fn verify_bytes_even_with_a_digest_match() -> Result<()> {
        let t = tempfile::tempdir()?;
        let root = File::open(t.path())?;
        let bytes = vec![1u8; 65537];
        std::fs::write(t.path().join("keeper"), &bytes)?;
        let expected = stamp(&File::open(t.path().join("keeper"))?)?;
        let mut incoming = tempfile::tempfile_in(t.path())?;
        std::io::Write::write_all(&mut incoming, &bytes)?;
        assert!(matches_original(&root, "keeper", &expected, &mut incoming)?);
        incoming.seek(std::io::SeekFrom::End(-1))?;
        std::io::Write::write_all(&mut incoming, &[2])?;
        assert!(!matches_original(
            &root,
            "keeper",
            &expected,
            &mut incoming
        )?);
        std::fs::rename(t.path().join("keeper"), t.path().join("old"))?;
        assert!(matches_original(&root, "keeper", &expected, &mut incoming).is_err());
        std::fs::write(t.path().join("keeper"), bytes)?;
        assert!(!matches_original(
            &root,
            "keeper",
            &expected,
            &mut incoming
        )?);
        Ok(())
    }
    #[test]
    fn shared_timeline_pages_by_capture_time() -> Result<()> {
        let t = tempfile::tempdir()?;
        let root = t.path().join("core");
        Core::initialize(&root)?;
        let mut core = Core::open(&root)?;
        core.claim("Fixture", "steve", &core::token()?)?;
        let mut ws = Workspace::open(&core)?;
        ws.enabled.insert(App::Photos);
        ws.save(&core)?;
        let c = Catalog::open(&core)?;
        let db = c.0.db()?;
        crate::workspace::write_queue::execute(&db,"WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<103)
           INSERT INTO photo_shared(id,path,source,captured,stamp,digest,kind)
           SELECT 'id'||i,'file'||i,'',CASE i WHEN 1 THEN '2025:06:01 00:00:00' WHEN 2 THEN '' ELSE '2024:02:12 00:00:00' END,'','',CASE i WHEN 1 THEN 'video' ELSE 'photo' END FROM n",[])?;
        let page = c.shared_page("", "", "")?;
        assert_eq!(page["items"][0]["id"], "id1");
        assert_eq!(page["months"]["2024:02"], 101);
        let items = c.place_page_part("", "", "", "", "", "", "items")?;
        let facets = c.place_page_part("", "", "", "", "", "", "facets")?;
        assert_eq!(items["items"], page["items"]);
        assert_eq!(facets["months"], page["months"]);
        assert!(facets["items"].as_array().unwrap().is_empty());
        let rest = c.shared_page(page["next"].as_str().unwrap(), "", "")?;
        assert_eq!(rest["items"].as_array().unwrap().len(), 3);
        assert_eq!(rest["items"][2]["id"], "id2");
        assert_eq!(c.shared_page("", "photo", "unknown")?["total"], 1);
        assert_eq!(c.shared_page("", "video", "2024")?["total"], 0);
        Ok(())
    }
    #[test]
    fn unchanged_original_with_stale_filesystem_identity_is_repaired() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("core");
        Core::initialize(&path)?;
        let core = Core::open(&path)?;
        let mut workspace = Workspace::open(&core)?;
        workspace.enabled.insert(App::Photos);
        workspace.save(&core)?;
        let c = Catalog::open(&core)?;
        let (_, folder) = c.photo_root()?;
        let name = "repair.jpg";
        let mut original = open_file(&folder, name, true, true)?;
        std::io::Write::write_all(&mut original, b"unchanged bytes")?;
        let checksum = digest(&mut original)?;
        let db = c.0.db()?;
        crate::workspace::write_queue::execute(&db,"INSERT INTO photo_shared(id,path,source,captured,stamp,digest,kind) VALUES('shared-fixture',?1,?1,'','stale',?2,'photo')", params![name,checksum])?;
        let (_, blob, _, _, _) = c.shared_media("shared-fixture")?;
        assert_eq!(blob.sha256, checksum);
        assert_eq!(
            db.query_row(
                "SELECT stamp FROM photo_shared WHERE id='shared-fixture'",
                [],
                |r| r.get::<_, String>(0)
            )?,
            stamp(&original)?
        );
        original.rewind()?;
        std::io::Write::write_all(&mut original, b"different byte")?;
        crate::workspace::write_queue::execute(&db,"UPDATE photo_shared SET stamp='stale'", [])?;
        assert!(c.shared_media("shared-fixture").is_err());
        Ok(())
    }
    #[test]
    fn patterns_and_undated_collisions() -> Result<()> {
        let mut cfg = Naming {
            rename: true,
            folder: "YYYY/MM - MMMM/DD".into(),
            ..Default::default()
        };
        cfg.validate()?;
        assert_eq!(
            cfg.target("A.JPG", "2024:06:30 14:03:01-07:00", 1)?,
            (
                "2024/06 - June/30".into(),
                "2024-06-30 14-03-01-1.JPG".into()
            )
        );
        assert_eq!(
            cfg.target("A.JPG", "", 2)?,
            ("Undated".into(), "A-2.JPG".into())
        );
        cfg.folder = "../YYYY".into();
        assert!(cfg.validate().is_err());
        cfg.folder = "YYYY".into();
        cfg.filename = "HH:mm".into();
        assert!(cfg.validate().is_err());
        Ok(())
    }
    #[test]
    fn cleanup_verifies_current_files_and_merges_album_tags() -> Result<()> {
        let t = tempfile::tempdir()?;
        let root = t.path().join("core");
        Core::initialize(&root)?;
        let mut core = Core::open(&root)?;
        core.claim("Fixture", "steve", &core::token()?)?;
        let mut ws = Workspace::open(&core)?;
        ws.enabled.insert(App::Photos);
        ws.save(&core)?;
        let c = Catalog::open(&core)?;
        let (_, dir) = c.photo_root()?;
        let path = root.join("Data/Photos");
        let db = c.0.db()?;
        for (id, data) in [
            ("a.jpg", "same"),
            ("a-1.jpg", "same"),
            ("a-2.jpg", "diff"),
            ("a-3.jpg", "same"),
        ] {
            std::fs::write(path.join(id), data)?;
            crate::workspace::write_queue::execute(&db,
                "INSERT INTO photo_shared VALUES(?1,?1,?1,'',?2,?3,'photo','Family')",
                [
                    id,
                    &stamp(&open_file(&dir, id, false, false)?)?,
                    &"a".repeat(64),
                ],
            )?;
        }
        crate::workspace::write_queue::execute_batch(&db,
            "INSERT INTO photos_albums VALUES('1','steve','A'),('2','steve','B');
         INSERT INTO photo_shared_tags VALUES('1','a.jpg',0),('1','a-1.jpg',1),('2','a-1.jpg',2);",
        )?;
        assert_eq!(
            c.duplicate_review("", None, || Ok(()))?["items"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        // A stop between comparison and commit must leave every file intact.
        let mut calls = 0;
        assert!(!c.cleanup_duplicates(|_, _, _| {
            calls += 1;
            Ok((calls == 1).then_some(()))
        }, |_| Ok(()))?);
        assert!(path.join("a-1.jpg").exists());
        let remove = |id| c.duplicate_review("", Some((id, "a.jpg")), || Ok(()));
        assert!(remove("a-2.jpg").is_err());
        std::fs::write(path.join("a-3.jpg"), "changed")?;
        assert!(remove("a-3.jpg").is_err());
        assert_eq!(remove("a-1.jpg")?["removed"], 4);
        assert!(!path.join("a-1.jpg").exists());
        let mut totals = (0, 0, 0);
        assert!(c.cleanup_duplicates(|count, bytes, skipped| {
            totals = (count, bytes, skipped);
            Ok(Some(()))
        }, |_| Ok(()))?);
        assert_eq!(totals, (0, 0, 2));
        assert!(path.join("a-2.jpg").exists() && path.join("a-3.jpg").exists());
        assert_eq!(std::fs::read(path.join("a.jpg"))?, b"same");
        assert_eq!(
            db.query_row(
                "SELECT count(*) FROM photo_shared_tags WHERE photo='a.jpg'",
                [],
                |r| r.get::<_, i64>(0)
            )?,
            2
        );
        Ok(())
    }
    #[test]
    fn duplicate_live_components_form_one_tile_without_removing_originals() -> Result<()> {
        let t = tempfile::tempdir()?;
        let root = t.path().join("core");
        Core::initialize(&root)?;
        let mut core = Core::open(&root)?;
        core.claim("Fixture", "steve", &core::token()?)?;
        let mut ws = Workspace::open(&core)?;
        ws.enabled.insert(App::Photos);
        ws.save(&core)?;
        let catalog = Catalog::open(&core)?;
        let db = catalog.0.db()?;
        let add = |id: &str, kind: &str, hash: &str, when: &str| -> Result<()> {
            crate::workspace::write_queue::execute(&db,
                "INSERT INTO photo_shared VALUES(?1,?1,?2,?3,'stamp',?4,?5,'Family')",
                [id, &format!("source-{id}"), when, &hash.repeat(64), kind],
            )?;
            crate::workspace::write_queue::execute(&db,
                "INSERT INTO shared_capture VALUES(?,'live-id','null')",
                [id],
            )?;
            Ok(())
        };
        for id in ["m-3.MOV", "m-1.MOV", "m-2.MOV", "m.MOV"] {
            add(id, "video", "a", "2020:01:11 12:31:48")?;
        }
        assert_eq!(catalog.shared_page("", "", "")?["total"], 4);
        for id in ["s-1.heic", "s.heic"] {
            add(id, "photo", "b", "2020:01:11 12:31:49")?;
        }
        // Simulate upgrading a catalog that already has rows and old view names.
        crate::workspace::write_queue::execute_batch(&db,
            "DROP VIEW shared_live_wall; DROP VIEW shared_live_pairs;
            CREATE VIEW shared_motion AS SELECT 'old' still, 'old' motion;
            CREATE VIEW shared_wall AS SELECT * FROM photo_shared;",
        )?;
        let catalog = Catalog::open(&core)?;
        let wall = catalog.shared_page("", "", "")?;
        assert_eq!(wall["total"], 1);
        assert_eq!(wall["items"][0]["id"], "s.heic");
        assert_eq!(wall["items"][0]["motion"], "m.MOV");
        assert_eq!(catalog.shared_page("", "video", "")?["total"], 0);
        let links = catalog.shared_companions("s-1.heic", "")?;
        assert_eq!(links["movie"]["source"], "source-m.MOV");
        assert_eq!(links["motion"], "m.MOV");
        assert_eq!(
            db.query_row("SELECT count(*) FROM photo_shared", [], |r| r
                .get::<_, i64>(0))?,
            6
        );
        add("edit.mov", "video", "c", "2020:01:11 12:31:48")?;
        assert_eq!(catalog.shared_page("", "", "")?["total"], 7);
        assert!(catalog.shared_companions("s.heic", "")?["motion"].is_null());
        crate::workspace::write_queue::execute(&db,
            "UPDATE photo_shared SET space='Trash' WHERE id='edit.mov'",
            [],
        )?;
        assert_eq!(catalog.shared_page("", "", "")?["total"], 1);
        Ok(())
    }
    #[test]
    fn shared_pairs_require_unique_identifiers_and_scoped_sources() -> Result<()> {
        let t = tempfile::tempdir()?;
        let root = t.path().join("core");
        Core::initialize(&root)?;
        let mut core = Core::open(&root)?;
        core.claim("Fixture", "steve", &core::token()?)?;
        let mut ws = Workspace::open(&core)?;
        ws.enabled.insert(App::Photos);
        ws.save(&core)?;
        let c = Catalog::open(&core)?;
        let db = c.0.db()?;
        let add =
            |id: &str, name: &str, kind: &str, folder: &str, identifier: &str| -> Result<()> {
                crate::workspace::write_queue::execute(&db,
                    "INSERT INTO photo_shared VALUES(?1,?1,?2,'','stamp','digest',?3,'Family')",
                    [id, name, kind],
                )?;
                crate::workspace::write_queue::execute(&db,
                    "INSERT INTO shared_capture VALUES(?,?,'null')",
                    [id, identifier],
                )?;
                source(&db, id, folder, name)
            };
        add("edits", "A.AAE", "sidecar", "left", "")?;
        add("wrong", "a.JPG", "photo", "right", "")?;
        assert!(c.shared_companions("", "")?["items"][0]["target"].is_null());
        add("still", "a.JPG", "photo", "left", "apple")?;
        add("movie", "different.MOV", "video", "left", "apple")?;
        let links = c.shared_companions("still", "")?;
        assert_eq!(links["motion"], "movie");
        assert_eq!(links["items"][0]["target"], "still");
        assert_eq!(c.shared_page("", "", "")?["total"], 2);
        add("ambiguous", "A.HEIC", "photo", "left", "apple")?;
        assert_eq!(c.shared_page("", "", "")?["total"], 4);
        assert!(c.shared_companions("still", "")?["motion"].is_null());
        assert!(c.shared_companions("", "")?["items"][0]["target"].is_null());
        assert_eq!(
            match_target(&db, "left", "A.jpg.xmp")?.as_deref(),
            Some("still")
        );
        Ok(())
    }
    #[test]
    fn visual_matching_reads_without_writer_and_rechecks_reviewed_candidates() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("visual.sqlite");
        let db = Connection::open(&path)?;
        db.execute_batch("PRAGMA journal_mode=WAL;
            CREATE TABLE photo_shared(id TEXT PRIMARY KEY,space TEXT);
            CREATE TABLE shared_visual(photo TEXT PRIMARY KEY,mean INTEGER,pixels BLOB,grp TEXT,reviewed INTEGER);
            CREATE INDEX shared_visual_mean ON shared_visual(mean);")?;
        let pixels = [60u8; SAMPLE_BYTES];
        for (id, space, color) in [("trashed","VisualTrash",60u8),("keeper","Family",61u8),("new","Family",60u8)] {
            db.execute("INSERT INTO photo_shared VALUES(?,?)", [id, space])?;
            if id != "new" {
                db.execute("INSERT INTO shared_visual VALUES(?,?,?,?,0)", params![id,i64::from(color),&[color; SAMPLE_BYTES][..],id])?;
            }
        }
        let tx = crate::workspace::write_queue::transaction(&db)?;
        tx.execute("UPDATE shared_visual SET reviewed=1 WHERE photo='keeper'", [])?;
        let reader = Connection::open(&path)?;
        let matched = find_sample_match(&reader, "new", &pixels)?;
        assert_eq!(matched.photo.as_deref(), Some("keeper"));
        tx.commit()?;
        save_sample(&db, "new", &pixels, &matched)?;
        let group: String = db.query_row("SELECT grp FROM shared_visual WHERE photo='new'", [], |r| r.get(0))?;
        assert_eq!(group, "new");
        Ok(())
    }
    #[test]
    fn visible_matches_and_history_survive_reopening() -> Result<()> {
        let t = tempfile::tempdir()?;
        let root = t.path().join("core");
        Core::initialize(&root)?;
        let mut core = Core::open(&root)?;
        core.claim("Fixture", "steve", &core::token()?)?;
        let mut ws = Workspace::open(&core)?;
        ws.enabled.insert(App::Photos);
        ws.save(&core)?;
        let c = Catalog::open(&core)?;
        let (_, dir) = c.photo_root()?;
        let db = c.0.db()?;
        for (id, color) in [("a.jpg", 60), ("b.jpg", 62), ("other.jpg", 140)] {
            std::fs::write(root.join("Data/Photos").join(id), id)?;
            crate::workspace::write_queue::execute(&db,
                "INSERT INTO photo_shared VALUES(?1,?1,?1,'',?2,'digest','photo','Family')",
                [id, &stamp(&open_file(&dir, id, false, false)?)?],
            )?;
            let pixels = [color; SAMPLE_BYTES];
            let matched = find_sample_match(&db, id, &pixels)?;
            save_sample(&db, id, &pixels, &matched)?;
        }
        let expected = vec!["a.jpg".to_owned(), "b.jpg".to_owned()];
        assert_eq!(c.similar("a.jpg")?["items"].as_array().unwrap().len(), 2);
        assert!(c.review_similar("a.jpg", &expected, &[]).is_err());
        assert!(
            c.review_similar("a.jpg", &expected[..1], &expected[..1])
                .is_err()
        );
        assert_eq!(c.shared_page("", "similar", "")?["total"], 2);
        db.execute("UPDATE photo_shared SET stamp='old-mount' WHERE id='a.jpg'",[])?;
        let receipt=c.review_similar("a.jpg", &expected, &expected[..1])?;
        assert_eq!(c.shared_page("", "similar", "")?["total"], 0);
        c.undo_similar_review(receipt["undo"].as_str().unwrap())?;
        assert_eq!(c.shared_page("", "similar", "")?["total"], 2);
        assert!(c.undo_similar_review(receipt["undo"].as_str().unwrap()).is_err());
        let receipt=c.review_similar("a.jpg", &expected, &expected)?;
        c.undo_similar_review(receipt["undo"].as_str().unwrap())?;
        assert_eq!(c.shared_page("", "similar", "")?["total"], 2);
        c.review_similar("a.jpg", &expected, &expected)?;
        assert_eq!(c.shared_page("", "similar", "")?["total"], 0);
        c.scan_with_progress("", None, "fixture", || Ok(()), |_| false)?;
        drop(db);
        drop(c);
        let c = Catalog::open(&core)?;
        assert!(c.similar("a.jpg").is_err());
        assert_eq!(c.shared_page("", "", "")?["total"], 3);
        assert_eq!(
            c.import_history("", "", "")?["items"][0]["state"],
            "stopped"
        );
        Ok(())
    }
    #[test]
    fn restart_repairs_moves_and_only_prunes_emptied_directories() -> Result<()> {
        let t = tempfile::tempdir()?;
        let core_path = t.path().join("core");
        Core::initialize(&core_path)?;
        let mut core = Core::open(&core_path)?;
        core.claim("Fixture", "steve", &core::token()?)?;
        let mut ws = Workspace::open(&core)?;
        ws.enabled.insert(App::Photos);
        ws.save(&core)?;
        let c = Catalog::open(&core)?;
        let (_, root) = c.photo_root()?;
        let path = core_path.join("Data/Photos");
        let db = c.0.db()?;
        let original = "Drop/in.jpg";
        let dest = "saved.jpg";
        std::fs::create_dir_all(path.join("Drop"))?;
        std::fs::write(path.join(original), b"same")?;
        let before = stamp(&open_file(&root, original, false, false)?)?;
        jobs::record_change(&db, original, dest, &before, "", "")?;
        std::fs::rename(path.join(original), path.join(dest))?;
        c.recover_photo_change()?;
        assert_eq!(std::fs::read(path.join(original))?, b"same");
        assert!(!path.join(dest).exists());
        std::fs::write(path.join(dest), b"same")?;
        let expected = stamp(&open_file(&root, dest, false, false)?)?;
        let tmp = "Drop/.duplicate-fixture";
        jobs::record_change(&db, original, tmp, &before, dest, &expected)?;
        std::fs::rename(path.join(original), path.join(tmp))?;
        crate::workspace::write_queue::execute(&db,"UPDATE shared_changes SET committed=1", [])?;
        c.recover_photo_change()?;
        c.recover_photo_change()?;
        assert!(!path.join(tmp).exists());
        assert_eq!(std::fs::read(path.join(dest))?, b"same");
        // A restart may find a replaced source before its move committed.
        // Continue without discarding the file or requiring manual DB edits.
        std::fs::write(path.join(original), b"new source")?;
        jobs::record_change(&db, original, "unused.jpg", &before, "", "")?;
        c.recover_photo_change()?;
        assert_eq!(std::fs::read(path.join(original))?, b"new source");
        assert!(!path.join("unused.jpg").exists());
        jobs::record_change(&db, original, tmp, &before, dest, &expected)?;
        std::fs::write(path.join(tmp), b"unfinished staged copy")?;
        c.recover_photo_change()?;
        assert_eq!(std::fs::read(path.join(original))?, b"new source");
        assert!(!path.join(tmp).exists());
        let recovered = std::fs::read_dir(path.join("Drop"))?
            .filter_map(|entry| entry.ok())
            .find(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with("Recovered-")
            })
            .context("missing recovered staged file")?;
        assert_eq!(std::fs::read(recovered.path())?, b"unfinished staged copy");
        let changed_destination="changed-destination.jpg";
        let changed_before=stamp(&open_file(&root,original,false,false)?)?;
        jobs::record_change(&db,original,changed_destination,&changed_before,"","")?;
        std::fs::rename(path.join(original),path.join(changed_destination))?;
        std::fs::write(path.join(changed_destination),b"changed destination bytes")?;
        c.recover_photo_change()?;
        assert_eq!(std::fs::read(path.join(original))?,b"changed destination bytes");
        assert!(!path.join(changed_destination).exists());
        let purge_source="Drop/purge.jpg";let purge_stage="Drop/.purge-test";
        std::fs::write(path.join(purge_stage),b"verified deleted original")?;
        let purge_hash=digest(&mut open_file(&root,purge_stage,false,false)?)?;
        jobs::record_change(&db,purge_source,purge_stage,"old-mount","",&purge_hash)?;
        db.execute("UPDATE shared_changes SET committed=1 WHERE slot=1",[])?;
        c.recover_photo_change()?;
        assert!(!path.join(purge_stage).exists());
        std::fs::create_dir_all(path.join("untouched"))?;
        std::fs::write(path.join("Drop/.hidden"), b"keep")?;
        crate::workspace::write_queue::execute(&db,
            "INSERT INTO shared_scan_paths(job,ordinal,path,moved) VALUES('job',0,?,1)",
            [original],
        )?;
        assert_eq!(jobs::prune(&db, &root, "job", "", || Ok(()))?, 0);
        assert!(path.join("Drop/.hidden").exists());
        assert!(path.join("untouched").is_dir());
        Ok(())
    }

    #[test]
    fn legacy_organization_preference_cannot_move_registered_originals() -> Result<()> {
        let t = tempfile::tempdir()?;
        let root = t.path().join("core");
        Core::initialize(&root)?;
        let mut core = Core::open(&root)?;
        core.claim("Fixture", "steve", &core::token()?)?;
        let mut ws = Workspace::open(&core)?;
        ws.enabled.insert(App::Photos);
        ws.save(&core)?;
        let c = Catalog::open(&core)?;
        let (_, dir) = c.photo_root()?;
        let path = root.join("Data/Photos");
        std::fs::write(path.join("new.jpg"), b"not yet imported")?;
        std::fs::write(path.join("old.jpg"), b"managed")?;
        let file = open_file(&dir, "old.jpg", false, false)?;
        c.0.db()?.execute("INSERT INTO photo_shared VALUES('shared-unit','old.jpg','camera.jpg','2021:11:10 09:08:07',?,'fixture','photo','Family')",[stamp(&file)?])?;
        let mut legacy = json!(Naming::default());
        legacy["rename"] = json!(true);
        legacy["organize"] = json!(true);
        c.0.db()?.execute(
            "INSERT OR REPLACE INTO photo_import_settings VALUES(1,?)",
            [legacy.to_string()],
        )?;
        assert!(c.naming()?.rename);
        assert!(json!(c.naming()?).get("organize").is_none());
        assert_eq!(c.scan_photos("", None, || Ok(()))?["moved"], 0);
        assert_eq!(std::fs::read(path.join("old.jpg"))?, b"managed");
        assert!(c.folders("../").is_err());
        Ok(())
    }
}
