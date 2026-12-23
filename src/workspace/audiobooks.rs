//! Shared audiobook editions, chapter media, and individual listening progress.
use super::*;
use rustix::fs::{RenameFlags, renameat_with};
use std::collections::{HashMap, HashSet};
use std::io::Write;

const BOOKS: &str = "
CREATE TABLE IF NOT EXISTS audiobook_imports(digest TEXT PRIMARY KEY);
CREATE TABLE IF NOT EXISTS audiobook_books(id TEXT PRIMARY KEY,author TEXT NOT NULL,title TEXT NOT NULL,series TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS audiobook_recordings(id TEXT PRIMARY KEY,book TEXT NOT NULL REFERENCES audiobook_books(id),version TEXT NOT NULL,year TEXT NOT NULL,narrators TEXT NOT NULL,cover TEXT REFERENCES file_entries(id),UNIQUE(book,version));
CREATE TABLE IF NOT EXISTS audiobook_parts(id TEXT PRIMARY KEY,recording TEXT NOT NULL REFERENCES audiobook_recordings(id),position INTEGER NOT NULL,title TEXT NOT NULL,file TEXT NOT NULL REFERENCES file_entries(id),duration REAL NOT NULL,chapters TEXT NOT NULL,UNIQUE(recording,position));
CREATE TABLE IF NOT EXISTS audiobook_part_narrators(part TEXT PRIMARY KEY REFERENCES audiobook_parts(id),narrators TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS audiobook_progress(user TEXT NOT NULL,recording TEXT NOT NULL REFERENCES audiobook_recordings(id),part TEXT NOT NULL REFERENCES audiobook_parts(id),position REAL NOT NULL,speed REAL NOT NULL,complete INTEGER NOT NULL DEFAULT 0,updated INTEGER NOT NULL,PRIMARY KEY(user,recording));
";
const BAD: FileError = FileError::Invalid("Check audiobook and chapter details.");

pub(super) fn clear(db: &Connection) -> Result<()> {
    if db.table_exists(None, "audiobook_books")? {
        if db.table_exists(None, "audiobook_part_narrators")? {
            crate::workspace::write_queue::execute(&db,"DELETE FROM audiobook_part_narrators", [])?;
        }
        crate::workspace::write_queue::execute_batch(&db,"DELETE FROM audiobook_progress; DELETE FROM audiobook_parts; DELETE FROM audiobook_recordings; DELETE FROM audiobook_books; DELETE FROM audiobook_imports;")?;
    }
    Ok(())
}

pub(super) fn ensure_drive_schema(db:&Connection)->Result<()> {ensure_schema(db)}
fn ensure_schema(db: &Connection) -> Result<()> {
    if !db.table_exists(None, "audiobook_books")? || !db.table_exists(None, "audiobook_part_narrators")? {
        crate::workspace::write_queue::execute_batch(db, BOOKS)?;
    }
    Ok(())
}

fn field<'a>(v: &'a Value, k: &str) -> Result<&'a str> {
    v[k].as_str()
        .filter(|s| s.len() <= 512 && !s.chars().any(char::is_control))
        .ok_or_else(|| BAD.into())
}

fn narrator_names(value: &Value) -> Result<Vec<String>> {
    let names = value.as_array().filter(|n| n.len() <= 40).ok_or(BAD)?;
    let mut narrators = Vec::new();
    for name in names {
        let value = name
            .as_str()
            .filter(|n| !n.trim().is_empty() && n.len() <= 180 && !n.chars().any(char::is_control))
            .ok_or(BAD)?
            .trim()
            .to_owned();
        if !narrators.contains(&value) {
            narrators.push(value);
        }
    }
    Ok(narrators)
}

impl Catalog {
    pub fn audiobook_source(&self, file: &str, rev: u64) -> Result<Actor> {
        require(rev == 1, FileError::Missing)?;
        let db = self.db()?;
        ensure_schema(&db)?;
        let user=db.query_row("SELECT owner FROM file_entries WHERE id=?1 AND EXISTS(SELECT 1 FROM apps WHERE app='audiobooks' AND status=1) AND (EXISTS(SELECT 1 FROM audiobook_parts WHERE file=?1) OR EXISTS(SELECT 1 FROM audiobook_recordings WHERE cover=?1))",[file],|r|r.get(0)).optional()?.ok_or(FileError::Missing)?;
        Ok(Actor { user, admin: false })
    }
    pub fn audiobooks(
        &self,
        actor: &Actor,
        p: Value,
        authorized: impl Fn() -> bool,
    ) -> Result<Value> {
        let mut db = self.db()?;
        ensure_schema(&db)?;
        use super::music::rows;
        match field(&p, "action")? {
            "browse" => {
                let tx = db.transaction()?;
                let parts = rows(
                    &tx,
                    "SELECT p.*,coalesce(n.narrators,r.narrators) AS narrators FROM audiobook_parts p JOIN audiobook_recordings r ON r.id=p.recording LEFT JOIN audiobook_part_narrators n ON n.part=p.id ORDER BY p.recording,p.position",
                    [],
                )?;
                let mut names_by_recording: HashMap<&str, Vec<String>> = HashMap::new();
                for part in &parts {
                    let names = names_by_recording
                        .entry(field(part, "recording")?)
                        .or_default();
                    for name in
                        serde_json::from_str::<Vec<String>>(part["narrators"].as_str().ok_or(BAD)?)?
                    {
                        if !names.contains(&name) {
                            names.push(name);
                        }
                    }
                }
                let mut recordings = rows(
                    &tx,
                    "SELECT * FROM audiobook_recordings ORDER BY book,version",
                    [],
                )?;
                for recording in &mut recordings {
                    if let Some(names) = names_by_recording.get(field(recording, "id")?) {
                        recording["narrators"] = json!(serde_json::to_string(names)?);
                    }
                }
                Ok(json!({
                    "books":rows(&tx,"SELECT * FROM audiobook_books ORDER BY author COLLATE NOCASE,title COLLATE NOCASE",[])?,
                    "recordings":recordings,
                    "parts":parts,
                    "progress":rows(&tx,"SELECT * FROM audiobook_progress WHERE user=?", [&actor.user])?
                }))
            }
            "progress" => {
                let recording = field(&p, "recording")?;
                let part = field(&p, "part")?;
                let position = p["position"]
                    .as_f64()
                    .filter(|v| v.is_finite() && *v >= 0.)
                    .ok_or(BAD)?;
                let speed = p["speed"]
                    .as_f64()
                    .filter(|v| (0.5..=3.0).contains(v))
                    .ok_or(BAD)?;
                let duration: f64 = db
                    .query_row(
                        "SELECT duration FROM audiobook_parts WHERE id=? AND recording=?",
                        [part, recording],
                        |r| r.get(0),
                    )
                    .optional()?
                    .ok_or(BAD)?;
                require(authorized(), FileError::Forbidden)?;
                crate::workspace::write_queue::execute(&db,"INSERT INTO audiobook_progress VALUES(?,?,?,?,?,?,?) ON CONFLICT(user,recording) DO UPDATE SET part=excluded.part,position=excluded.position,speed=excluded.speed,complete=excluded.complete,updated=excluded.updated",params![actor.user,recording,part,if duration>0.{position.min(duration)}else{position},speed,p["complete"]==true,core::now() as i64])?;
                Ok(json!({}))
            }
            "edit" => {
                require(actor.admin && authorized(), FileError::Forbidden)?;
                let rec = field(&p, "recording")?;
                let year = field(&p, "year")?;
                let tx = crate::workspace::write_queue::transaction(&db)?;
                require(
                    tx.execute(
                        "UPDATE audiobook_recordings SET year=? WHERE id=?",
                        params![year, rec],
                    )? == 1,
                    BAD,
                )?;
                if let Some(value) = p.get("narrators") {
                    // Explicitly applying names to all parts also replaces any per-part overrides.
                    let narrators = narrator_names(value)?;
                    tx.execute(
                        "UPDATE audiobook_recordings SET narrators=? WHERE id=?",
                        params![serde_json::to_string(&narrators)?, rec],
                    )?;
                    tx.execute("DELETE FROM audiobook_part_narrators WHERE part IN (SELECT id FROM audiobook_parts WHERE recording=?)",[rec])?;
                }
                require(authorized(), FileError::Forbidden)?;
                tx.commit()?;
                Ok(json!({}))
            }
            "edit-part" => {
                require(actor.admin && authorized(), FileError::Forbidden)?;
                let part = field(&p, "part")?;
                let narrators = narrator_names(&p["narrators"])?;
                require(crate::workspace::write_queue::execute(&db,"INSERT INTO audiobook_part_narrators(part,narrators) SELECT id,? FROM audiobook_parts WHERE id=? ON CONFLICT(part) DO UPDATE SET narrators=excluded.narrators",params![serde_json::to_string(&narrators)?,part])? == 1,BAD)?;
                Ok(json!({}))
            }
            _ => Err(BAD.into()),
        }
    }
}

#[derive(Deserialize)]
struct Book {
    id: String,
    author: String,
    title: String,
    series: String,
}
#[derive(Deserialize)]
struct Recording {
    id: String,
    book: String,
    version: String,
    year: String,
    narrators: Vec<String>,
    cover: Option<String>,
}
#[derive(Deserialize)]
struct Part {
    id: String,
    recording: String,
    title: String,
    position: i64,
    hash: String,
    duration: f64,
    chapters: Value,
    #[serde(default)]
    narrators: Option<Vec<String>>,
}
#[derive(Deserialize)]
struct Asset {
    hash: String,
    path: String,
    name: String,
    size: u64,
}
#[derive(Deserialize)]
struct Package {
    version: u32,
    books: Vec<Book>,
    recordings: Vec<Recording>,
    parts: Vec<Part>,
    files: Vec<Asset>,
}

fn hash_valid(h: &str) -> bool {
    h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit())
}
fn optional(dir: &File, name: &str) -> Result<Option<File>> {
    match open_file(dir, name, false, false) {
        Ok(f) => Ok(Some(f)),
        Err(e) if e.downcast_ref::<rustix::io::Errno>() == Some(&rustix::io::Errno::NOENT) => {
            Ok(None)
        }
        Err(e) => Err(e),
    }
}
fn signal(dir: &File, name: &str) {
    if let Ok(mut f) = open_file(dir, name, true, true) {
        let _ = f.write_all(b"1");
    }
}
impl Package {
    fn validate(&self) -> Result<()> {
        ensure!(
            self.version == 1 && !self.parts.is_empty(),
            "Invalid audiobook import"
        );
        let mut hashes = HashSet::new();
        let mut paths = HashSet::new();
        for a in &self.files {
            relative(&a.path)?;
            title(&a.name)?;
            ensure!(
                a.path.split('/').count() == 4
                    && hash_valid(&a.hash)
                    && a.size > 0
                    && a.size <= MAX_FILE
                    && hashes.insert(&a.hash)
                    && paths.insert(a.path.to_lowercase()),
                "Invalid audiobook file"
            );
        }
        let books: HashSet<_> = self.books.iter().map(|b| &b.id).collect();
        let recs: HashSet<_> = self.recordings.iter().map(|r| &r.id).collect();
        ensure!(
            books.len() == self.books.len() && recs.len() == self.recordings.len(),
            "Duplicate book IDs"
        );
        for r in &self.recordings {
            ensure!(
                books.contains(&r.book) && r.cover.as_ref().is_none_or(|h| hashes.contains(h)),
                "Missing edition"
            );
        }
        let mut positions = HashSet::new();
        for p in &self.parts {
            ensure!(
                p.duration.is_finite()
                    && p.duration >= 0.
                    && p.position > 0
                    && positions.insert((&p.recording, p.position))
                    && recs.contains(&p.recording)
                    && hashes.contains(&p.hash),
                "Invalid audiobook chapter"
            );
        }
        Ok(())
    }
    fn publish(&self, db: &Connection, admin: &str, digest: &str, stamps: &[i64]) -> Result<()> {
        let now = core::now() as i64;
        let mut ids = HashMap::new();
        for (a, stamp) in self.files.iter().zip(stamps) {
            let f = format!("f_{}", core::token()?);
            let b = format!("b_{}", core::token()?);
            crate::workspace::write_queue::execute(&db,
                "INSERT INTO file_entries VALUES(?,?,?,1,0,?)",
                params![f, admin, a.name, now],
            )?;
            crate::workspace::write_queue::execute(&db,
                "INSERT INTO file_blobs VALUES(?,'originals',?,?,?,?,'existing')",
                params![
                    b,
                    format!("Audiobooks/{}", a.path),
                    a.size as i64,
                    a.hash,
                    stamp
                ],
            )?;
            crate::workspace::write_queue::execute(&db,
                "INSERT INTO file_versions VALUES(?,1,?,?,?)",
                params![f, b, a.name, now],
            )?;
            ids.insert(&a.hash, f);
        }
        for b in &self.books {
            crate::workspace::write_queue::execute(&db,
                "INSERT INTO audiobook_books VALUES(?,?,?,?)",
                params![b.id, b.author, b.title, b.series],
            )?;
        }
        for r in &self.recordings {
            crate::workspace::write_queue::execute(&db,
                "INSERT INTO audiobook_recordings VALUES(?,?,?,?,?,?)",
                params![
                    r.id,
                    r.book,
                    r.version,
                    r.year,
                    serde_json::to_string(&r.narrators)?,
                    r.cover.as_ref().and_then(|k| ids.get(k))
                ],
            )?;
        }
        for p in &self.parts {
            crate::workspace::write_queue::execute(&db,
                "INSERT INTO audiobook_parts VALUES(?,?,?,?,?,?,?)",
                params![
                    p.id,
                    p.recording,
                    p.position,
                    p.title,
                    ids.get(&p.hash).context("Missing part")?,
                    p.duration,
                    serde_json::to_string(&p.chapters)?
                ],
            )?;
            if let Some(names) = &p.narrators {
                crate::workspace::write_queue::execute(&db,
                    "INSERT INTO audiobook_part_narrators VALUES(?,?)",
                    params![p.id, serde_json::to_string(names)?],
                )?;
            }
        }
        crate::workspace::write_queue::execute(&db,"INSERT INTO audiobook_imports VALUES(?)", [digest])?;
        crate::workspace::write_queue::execute(&db,"INSERT INTO app_activity(id,at,title,state,bytes) VALUES(?,?,'Vault Audiobooks import','complete',?)",params![core::token()?,now,self.files.iter().map(|a|a.size as i64).sum::<i64>()])?;
        Ok(())
    }
}
impl Catalog {
    pub fn import_vault_audiobooks(
        &self,
        admin: &str,
        digest: &str,
        progress: impl Fn(usize, usize) -> Result<()>,
    ) -> Result<()> {
        ensure!(hash_valid(digest), "Invalid audiobook import checksum");
        let db = self.db()?;
        ensure_schema(&db)?;
        if db.query_row(
            "SELECT EXISTS(SELECT 1 FROM audiobook_imports WHERE digest=?)",
            [digest],
            |r| r.get::<_, bool>(0),
        )? {
            return Ok(());
        }
        let (_, root) = self.root("originals")?;
        let stage = subdir(&root, &format!(".vault-audiobooks-{digest}"), false)?;
        let result = (|| -> Result<()> {
            let mut data = Vec::new();
            open_file(&stage, "manifest", false, false)?
                .take(32 << 20)
                .read_to_end(&mut data)?;
            ensure!(
                format!("{:x}", Sha256::digest(&data)) == digest,
                "Manifest checksum changed"
            );
            let pkg: Package = serde_json::from_slice(&data)?;
            pkg.validate()?;
            let total = pkg.files.len();
            while optional(&stage, "ready")?.is_none() {
                progress(0, total)?;
                std::thread::sleep(std::time::Duration::from_secs(3));
            }
            let empty = |db: &Connection| -> Result<()> {
                ensure!(
                    !db.query_row("SELECT EXISTS(SELECT 1 FROM audiobook_books)", [], |r| r
                        .get::<_, bool>(
                        0
                    ))?,
                    "Audiobook catalog must be empty"
                );
                Ok(())
            };
            empty(&db)?;
            let dest = subdir(&root, "Audiobooks", true)?;
            let mut stamps = Vec::new();
            for (i, a) in pkg.files.iter().enumerate() {
                progress(i, total)?;
                let src = optional(&stage, &a.hash)?;
                let mut file = match &src {
                    Some(f) => f.try_clone()?,
                    None => open_file(&dest, &a.path, false, false)?,
                };
                let stamp = modified(&file)?;
                let mut hash = Sha256::new();
                ensure!(
                    file.metadata()?.len() == a.size
                        && std::io::copy(&mut file, &mut hash)? == a.size
                        && format!("{:x}", hash.finalize()) == a.hash
                        && modified(&file)? == stamp,
                    "Audiobook file changed"
                );
                if src.is_some() {
                    let (parent, name) =
                        a.path.rsplit_once('/').context("Missing edition folder")?;
                    let dir = subdir(&dest, parent, true)?;
                    renameat_with(&stage, a.hash.as_str(), &dir, name, RenameFlags::NOREPLACE)?;
                }
                stamps.push(stamp);
            }
            progress(total, total)?;
            self.check_root("originals", &root)?;
            let tx = crate::workspace::write_queue::transaction(&db)?;
            empty(&tx)?;
            pkg.publish(&tx, admin, digest, &stamps)?;
            tx.commit()?;
            Ok(())
        })();
        signal(&stage, if result.is_ok() { "complete" } else { "error" });
        result
    }
}
