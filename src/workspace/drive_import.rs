//! General operator-initiated imports from an attached, possibly read-only drive.
//! A durable inventory is processed one file at a time; original source bytes
//! are never altered. Photos batches use Sketos's regular scan queue.
use super::*;
use rustix::fs::{AtFlags, Dir, FileType, RenameFlags, renameat_with, statat, unlinkat};
use std::os::unix::fs::MetadataExt;

const SCAN_BATCH: usize = 200;
const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS drive_import_jobs(id TEXT PRIMARY KEY,owner TEXT NOT NULL,source TEXT NOT NULL,device TEXT NOT NULL,inode TEXT NOT NULL,preview INTEGER NOT NULL,state TEXT NOT NULL,inventory INTEGER NOT NULL DEFAULT 0,created INTEGER NOT NULL,detail TEXT NOT NULL DEFAULT '');
CREATE TABLE IF NOT EXISTS drive_import_files(job TEXT NOT NULL,ordinal INTEGER NOT NULL,path TEXT NOT NULL,bytes INTEGER NOT NULL,stamp INTEGER NOT NULL,batch INTEGER NOT NULL,kind TEXT NOT NULL DEFAULT '',result TEXT NOT NULL DEFAULT 'pending',digest TEXT NOT NULL DEFAULT '',destination TEXT NOT NULL DEFAULT '',detail TEXT NOT NULL DEFAULT '',PRIMARY KEY(job,ordinal),UNIQUE(job,path));
CREATE INDEX IF NOT EXISTS drive_import_pending ON drive_import_files(job,result,ordinal);
CREATE INDEX IF NOT EXISTS drive_import_digest ON drive_import_files(digest,kind,result);
CREATE TABLE IF NOT EXISTS drive_import_batches(job TEXT NOT NULL,batch INTEGER NOT NULL,folder TEXT NOT NULL,scan TEXT NOT NULL DEFAULT '',PRIMARY KEY(job,batch));
";

#[derive(Clone)]
pub struct DriveImport {
    pub id: String,
    pub owner: String,
    source: PathBuf,
    device: String,
    inode: String,
    preview: bool,
    inventory: bool,
}

#[derive(Clone)]
struct InputFile {
    ordinal: i64,
    path: String,
    bytes: u64,
    stamp: i64,
    batch: i64,
}

fn job(row: &Row<'_>) -> rusqlite::Result<DriveImport> {
    Ok(DriveImport {
        id: row.get(0)?,
        owner: row.get(1)?,
        source: PathBuf::from(row.get::<_, String>(2)?),
        device: row.get(3)?,
        inode: row.get(4)?,
        preview: row.get(5)?,
        inventory: row.get(6)?,
    })
}
fn identity(file: &File) -> Result<(String, String)> {
    let meta = file.metadata()?;
    Ok((meta.dev().to_string(), meta.ino().to_string()))
}
fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}
fn extension(path: &str) -> String {
    file_name(path)
        .rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase())
        .unwrap_or_default()
}
fn stem(path: &str) -> &str {
    file_name(path)
        .rsplit_once('.')
        .map(|(stem, _)| stem)
        .unwrap_or(file_name(path))
}
fn parent(path: &str) -> &str {
    path.rsplit_once('/').map(|(p, _)| p).unwrap_or("")
}
fn key(value: &str) -> String {
    format!("{:x}", Sha256::digest(value.as_bytes()))
}
fn photo_ext(ext: &str) -> bool {
    matches!(
        ext,
        "jpg"
            | "jpeg"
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
            | "aae"
            | "xmp"
    )
}
fn audio_ext(ext: &str) -> bool {
    matches!(
        ext,
        "mp3"
            | "m4a"
            | "m4b"
            | "flac"
            | "ogg"
            | "opus"
            | "wav"
            | "wma"
            | "aif"
            | "aiff"
            | "aac"
            | "alac"
            | "ape"
            | "wv"
            | "webm"
            | "mp4"
    )
}
fn book_folder(path: &Path) -> bool {
    path.components().any(|part| {
        let value = part
            .as_os_str()
            .to_string_lossy()
            .to_lowercase()
            .replace([' ', '-', '_'], "");
        matches!(
            value.as_str(),
            "audiobook" | "audiobooks" | "booksandspoken" | "spokenword"
        )
    })
}
fn metadata_tag(tags: &Value, names: &[&str]) -> Option<String> {
    for name in names {
        for object in [&tags["format"]["tags"], &tags["streams"][0]["tags"]] {
            if let Some(value) = object
                .as_object()
                .and_then(|map| map.iter().find(|(key, _)| key.eq_ignore_ascii_case(name)))
                .and_then(|(_, value)| value.as_str())
                .map(str::trim)
                .filter(|value| !value.is_empty())
            {
                return Some(
                    value
                        .chars()
                        .filter(|c| !c.is_control())
                        .take(250)
                        .collect(),
                );
            }
        }
    }
    None
}
fn has_audio(tags: &Value) -> bool {
    tags["streams"]
        .as_array()
        .is_some_and(|streams| streams.iter().any(|stream| stream["codec_type"] == "audio"))
}
fn classify(source: &Path, path: &str, tags: &Value) -> &'static str {
    let ext = extension(path);
    let video = tags["streams"].as_array().is_some_and(|streams| {
        streams.iter().any(|stream| {
            stream["codec_type"] == "video" && stream["disposition"]["attached_pic"] != 1
        })
    });
    if video {
        return "Photos";
    }
    if audio_ext(&ext) && (!photo_ext(&ext) || has_audio(tags)) {
        let genre = metadata_tag(tags, &["genre", "media_type", "content_type"])
            .unwrap_or_default()
            .to_lowercase();
        if ext == "m4b"
            || book_folder(&source.join(path))
            || genre.contains("audiobook")
            || genre.contains("spoken word")
            || genre.contains("books & spoken")
        {
            return "Audiobooks";
        }
        return "Music";
    }
    if photo_ext(&ext) {
        "Photos"
    } else {
        "Unrecognized"
    }
}

fn inventory(
    folder: &File,
    prefix: &str,
    device: u64,
    out: &mut Vec<(String, u64, i64)>,
) -> Result<()> {
    let mut entries = Vec::new();
    for entry in Dir::read_from(folder)? {
        let entry = entry?;
        let Ok(name) = entry.file_name().to_str() else {
            continue;
        };
        if name.starts_with('.') || name.chars().any(char::is_control) {
            continue;
        }
        let stat = statat(folder, name, AtFlags::SYMLINK_NOFOLLOW)?;
        if stat.st_dev as u64 != device {
            continue;
        }
        let kind = FileType::from_raw_mode(stat.st_mode);
        if matches!(kind, FileType::Directory | FileType::RegularFile) {
            entries.push((name.to_owned(), kind));
        }
    }
    entries.sort_by_key(|(name, _)| name.to_lowercase());
    for (name, kind) in entries {
        let path = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{prefix}/{name}")
        };
        if kind == FileType::Directory {
            inventory(&subdir(folder, &name, false)?, &path, device, out)?;
        } else {
            let file = open_file(folder, &name, false, false)?;
            let meta = file.metadata()?;
            ensure!(out.len() < 1_000_000, "Source contains too many files");
            out.push((path, meta.len(), modified(&file)?));
        }
    }
    Ok(())
}
fn hash(file: &mut File, authorize: &impl Fn() -> Result<()>) -> Result<String> {
    file.rewind()?;
    let mut h = Sha256::new();
    let mut buffer = vec![0; 1024 * 1024];
    let mut count = 0;
    loop {
        let n = file.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        h.update(&buffer[..n]);
        count += n;
        if count >= 32 * 1024 * 1024 {
            authorize()?;
            count = 0;
        }
    }
    Ok(format!("{:x}", h.finalize()))
}
fn optional_file(root: &File, path: &str) -> Result<Option<File>> {
    match open_file(root, path, false, false) {
        Ok(file) => Ok(Some(file)),
        Err(error)
            if error.downcast_ref::<rustix::io::Errno>() == Some(&rustix::io::Errno::NOENT) =>
        {
            Ok(None)
        }
        Err(error) => Err(error),
    }
}
fn clean_component(value: &str, fallback: &str) -> String {
    let mut result = String::new();
    for ch in value.chars() {
        let ch = if ch.is_control()
            || matches!(ch, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
        {
            '_'
        } else {
            ch
        };
        if result.len() + ch.len_utf8() > 120 {
            break;
        }
        result.push(ch);
    }
    let trimmed = result.trim_matches(|c: char| c == '.' || c.is_whitespace());
    if trimmed.is_empty() {
        fallback.into()
    } else {
        trimmed.into()
    }
}
fn track_index(tags: &Value, path: &str) -> i64 {
    metadata_tag(tags, &["track", "tracknumber"])
        .and_then(|v| v.split('/').next()?.parse::<i64>().ok())
        .or_else(|| {
            let n: String = stem(path)
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .collect();
            n.parse().ok()
        })
        .filter(|n| *n > 0 && *n <= 9999)
        .unwrap_or(0)
}
struct AudioDetails {
    author: String,
    album: String,
    title: String,
    version: String,
    year: String,
    narrators: Vec<String>,
    position: i64,
    disc: i64,
    duration: f64,
}
fn audio_details(path: &str, tags: &Value, book: bool) -> AudioDetails {
    let folders: Vec<_> = parent(path).split('/').filter(|v| !v.is_empty()).collect();
    let album = metadata_tag(tags, &["album", "book"]).unwrap_or_else(|| {
        folders
            .last()
            .copied()
            .filter(|s| !book_folder(Path::new(s)))
            .unwrap_or(stem(path))
            .to_owned()
    });
    let author = metadata_tag(tags, &["album_artist", "albumartist", "author", "artist"])
        .unwrap_or_else(|| {
            if book && folders.len() >= 3 && folders[folders.len() - 2].eq_ignore_ascii_case(&album)
            {
                folders[folders.len() - 3].to_owned()
            } else if book && folders.len() > 1 {
                folders[folders.len() - 2].to_owned()
            } else {
                if book {
                    "Unknown author".into()
                } else {
                    "Unknown artist".into()
                }
            }
        });
    let title = metadata_tag(tags, &["title"]).unwrap_or_else(|| stem(path).to_owned());
    let version = metadata_tag(tags, &["edition", "version"])
        .or_else(|| {
            if book && folders.len() >= 3 && folders[folders.len() - 2].eq_ignore_ascii_case(&album)
            {
                folders.last().map(|v| v.to_string())
            } else {
                None
            }
        })
        .unwrap_or("Original recording".into());
    let narrators = metadata_tag(tags, &["narrator", "narrated_by", "performer"])
        .map(|v| vec![v.chars().take(180).collect()])
        .unwrap_or_default();
    let duration = tags["format"]["duration"]
        .as_str()
        .and_then(|v| v.parse::<f64>().ok())
        .filter(|n| n.is_finite() && *n >= 0.0)
        .unwrap_or(0.0);
    let disc = metadata_tag(tags, &["disc", "discnumber"])
        .and_then(|v| v.split('/').next()?.parse::<i64>().ok())
        .filter(|n| *n > 0 && *n <= 9999)
        .unwrap_or(1);
    AudioDetails {
        author,
        album,
        title,
        version,
        year: metadata_tag(tags, &["date", "year"]).unwrap_or_default(),
        narrators,
        position: track_index(tags, path),
        disc,
        duration,
    }
}

impl Catalog {
    pub fn queue_drive_import(&self, owner: &str, path: &str, preview: bool) -> Result<Value> {
        let source = PathBuf::from(path);
        ensure!(
            source.is_absolute() && source.components().count() > 1,
            "Choose an absolute attached-drive folder"
        );
        let canonical = source.canonicalize()?;
        ensure!(
            source == canonical,
            "Choose the canonical drive path rather than a symbolic link"
        );
        self.allowed_root(&source)?;
        let data = self.data.canonicalize()?;
        ensure!(
            !source.starts_with(&data) && !data.starts_with(&source),
            "Choose a source outside the Originals volume"
        );
        let folder = dir(&source)?;
        let (device, inode) = identity(&folder)?;
        let db = self.db()?;
        if !db.table_exists(None, "drive_import_jobs")? {
            crate::workspace::write_queue::execute_batch(&db, SCHEMA)?;
        }
        let id = core::token()?;
        crate::workspace::write_queue::execute(
            &db,
            "INSERT INTO drive_import_jobs(id,owner,source,device,inode,preview,state,created) VALUES(?,?,?,?,?,?,'queued',?)",
            params![id, owner, path, device, inode, preview, core::now() as i64],
        )?;
        Ok(json!({"id":id,"source":path,"state":"queued","preview":preview}))
    }
    pub fn next_drive_import(&self) -> Result<Option<DriveImport>> {
        let db = self.db()?;
        if !db.table_exists(None, "drive_import_jobs")? {
            return Ok(None);
        }
        Ok(db.query_row("SELECT id,owner,source,device,inode,preview,inventory FROM drive_import_jobs WHERE state IN ('queued','running') ORDER BY created,rowid LIMIT 1",[],job).optional()?)
    }
    pub fn drive_import_status(&self) -> Result<Vec<Value>> {
        let db = self.db()?;
        if !db.table_exists(None, "drive_import_jobs")? {
            return Ok(vec![]);
        }
        let mut q=db.prepare("SELECT j.id,j.source,j.preview,j.state,j.detail,j.inventory,count(f.ordinal),count(CASE WHEN f.result<>'pending' THEN 1 END),count(CASE WHEN f.kind='Photos' THEN 1 END),count(CASE WHEN f.kind='Music' THEN 1 END),count(CASE WHEN f.kind='Audiobooks' THEN 1 END),count(CASE WHEN f.result='unrecognized' THEN 1 END),count(CASE WHEN f.result='duplicate' THEN 1 END),count(CASE WHEN f.result='error' THEN 1 END),coalesce(sum(CASE WHEN f.result IN ('added','staged','new') THEN f.bytes ELSE 0 END),0) FROM drive_import_jobs j LEFT JOIN drive_import_files f ON f.job=j.id GROUP BY j.id ORDER BY j.created DESC,j.rowid DESC LIMIT 50")?;
        Ok(q.query_map([],|r|{
            let id:String=r.get(0)?;let source:String=r.get(1)?;let preview:bool=r.get(2)?;let state:String=r.get(3)?;let detail:String=r.get(4)?;let inventory:bool=r.get(5)?;
            let photos:i64=r.get(8)?;let music:i64=r.get(9)?;let books:i64=r.get(10)?;let unknown:i64=r.get(11)?;let duplicates:i64=r.get(12)?;let failed:i64=r.get(13)?;
            Ok(json!({"id":format!("drive-import:{id}"),"jobId":id,"title":if preview{"Attached drive import preview"}else{"Import attached drive"},"label":source,"state":state,"stage":if !inventory&&state=="running"{"Finding files".into()}else{format!("{photos} Photos · {music} Music · {books} Audiobooks · {duplicates} duplicates · {unknown} unrecognized · {detail}")},"done":r.get::<_,i64>(7)?,"total":r.get::<_,i64>(6)?,"job":{"failed":failed,"bytes":r.get::<_,i64>(14)?},"cancel":state=="queued"||state=="running","resume":state=="paused"||state=="cancelled","preview":preview,"photos":photos,"music":music,"audiobooks":books,"unrecognized":unknown,"duplicates":duplicates,"failed":failed}))
        })?.collect::<rusqlite::Result<Vec<_>>>()?)
    }
    pub fn drive_import_files(&self, id: &str, after: i64) -> Result<Value> {
        let db = self.db()?;
        ensure!(
            db.table_exists(None, "drive_import_jobs")?,
            "No drive imports"
        );
        let mut query=db.prepare("SELECT ordinal,path,kind,result,bytes,destination,detail FROM drive_import_files WHERE job=? AND ordinal>? ORDER BY ordinal LIMIT 101")?;
        let mut items=query.query_map(params![id,after],|r|Ok(json!({"ordinal":r.get::<_,i64>(0)?,"path":r.get::<_,String>(1)?,"kind":r.get::<_,String>(2)?,"result":r.get::<_,String>(3)?,"bytes":r.get::<_,i64>(4)?,"destination":r.get::<_,String>(5)?,"detail":r.get::<_,String>(6)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
        let next = if items.len() > 100 {
            items.pop();
            items.last().unwrap()["ordinal"].clone()
        } else {
            Value::Null
        };
        Ok(json!({"items":items,"next":next}))
    }
    pub fn drive_import_state(&self, id: &str, state: &str, detail: &str) -> Result<()> {
        let db = self.db()?;
        ensure!(
            matches!(
                state,
                "queued" | "running" | "paused" | "complete" | "cancelled"
            ),
            "Invalid import state"
        );
        crate::workspace::write_queue::execute(
            &db,
            "UPDATE drive_import_jobs SET state=?,detail=? WHERE id=? AND state NOT IN ('complete','cancelled')",
            params![state, detail, id],
        )?;
        Ok(())
    }
    pub fn drive_import_resume(&self, id: &str) -> Result<()> {
        let db = self.db()?;
        ensure!(
            crate::workspace::write_queue::execute(
                &db,
                "UPDATE drive_import_jobs SET state='queued',detail='' WHERE id=? AND state IN ('paused','cancelled')",
                [id]
            )? == 1,
            "Import is not paused or cancelled"
        );
        Ok(())
    }
    pub fn drive_import_active(&self, id: &str) -> Result<bool> {
        Ok(self.db()?.query_row(
            "SELECT state IN ('queued','running') FROM drive_import_jobs WHERE id=?",
            [id],
            |r| r.get(0),
        )?)
    }
    fn drive_inventory(
        &self,
        job: &DriveImport,
        source: &File,
        authorize: &impl Fn() -> Result<()>,
    ) -> Result<()> {
        if job.inventory {
            return Ok(());
        }
        let mut files = Vec::new();
        inventory(source, "", source.metadata()?.dev(), &mut files)?;
        authorize()?;
        // Sort by parent and stem so a still, motion and sidecar never straddle a photo batch.
        files.sort_by_key(|(path, _, _)| {
            (
                parent(path).to_owned(),
                stem(path).to_lowercase(),
                path.to_lowercase(),
            )
        });
        let db = self.db()?;
        crate::workspace::write_queue::execute(
            &db,
            "DELETE FROM drive_import_files WHERE job=?",
            [&job.id],
        )?;
        let mut batch = 0i64;
        let mut count = 0;
        let mut previous = String::new();
        for (start, chunk) in files.chunks(500).enumerate() {
            authorize()?;
            let tx = crate::workspace::write_queue::transaction(&db)?;
            for (offset, (path, size, stamp)) in chunk.iter().enumerate() {
                let group = format!("{}/{}", parent(path), stem(path).to_lowercase());
                if count >= SCAN_BATCH && previous != group {
                    batch += 1;
                    count = 0;
                }
                previous = group;
                count += 1;
                tx.execute("INSERT INTO drive_import_files(job,ordinal,path,bytes,stamp,batch) VALUES(?,?,?,?,?,?)",params![job.id,(start*500+offset+1) as i64,path,*size as i64,stamp,batch])?;
            }
            tx.commit()?;
        }
        crate::workspace::write_queue::execute(
            &db,
            "UPDATE drive_import_jobs SET inventory=1 WHERE id=?",
            [&job.id],
        )?;
        Ok(())
    }
    fn drive_duplicate(&self, kind: &str, digest: &str) -> Result<bool> {
        let db = self.db()?;
        let query = match kind {
            "Photos" if db.table_exists(None, "photo_shared")? => {
                "SELECT EXISTS(SELECT 1 FROM photo_shared p LEFT JOIN photo_shared parent ON p.space GLOB 'paired-trash:*' AND parent.id=substr(p.space,14) WHERE p.digest=? AND (p.space IN ('Family','VisualTrash','deleted:Family') OR parent.space='VisualTrash'))"
            }
            "Music" if db.table_exists(None, "music_audio")? => {
                "SELECT EXISTS(SELECT 1 FROM music_audio WHERE owner='@Family' AND digest=? UNION SELECT 1 FROM music_imports WHERE owner='@Family' AND digest=?1 AND result IN ('added','duplicate'))"
            }
            "Audiobooks" if db.table_exists(None, "audiobook_parts")? => {
                "SELECT EXISTS(SELECT 1 FROM audiobook_parts p JOIN file_versions v ON v.file=p.file JOIN file_blobs b ON b.id=v.blob WHERE b.sha256=?)"
            }
            _ => return Ok(false),
        };
        Ok(db.query_row(query, [digest], |r| r.get::<_, bool>(0))?)
    }
    fn drive_copy(
        &self,
        source: &mut File,
        root: &File,
        target: &str,
        digest: &str,
        bytes: u64,
        stage_id: &str,
        authorize: &impl Fn() -> Result<()>,
    ) -> Result<String> {
        let mut destination = target.to_owned();
        if let Some(existing) = optional_file(root, &destination)? {
            if existing.metadata()?.len() == bytes
                && hash(&mut existing.try_clone()?, authorize)? == digest
            {
                return Ok(destination);
            }
            destination = format!(
                "{}/{}-{}.{}",
                parent(target),
                stem(target),
                &digest[..12],
                extension(target)
            );
            if let Some(existing) = optional_file(root, &destination)? {
                ensure!(
                    existing.metadata()?.len() == bytes
                        && hash(&mut existing.try_clone()?, authorize)? == digest,
                    "Destination collision"
                );
                return Ok(destination);
            }
        }
        let folder = subdir(root, parent(&destination), true)?;
        let temporary = format!(".hearth-drive-{}.part", &stage_id[..24]);
        let mut file = match open_file(&folder, &temporary, true, true) {
            Ok(file) => file,
            Err(error)
                if error.downcast_ref::<rustix::io::Errno>() == Some(&rustix::io::Errno::EXIST) =>
            {
                let file = open_file(&folder, &temporary, true, false)?;
                file.set_len(0)?;
                file
            }
            Err(error) => return Err(error),
        };
        let result = (|| -> Result<()> {
            self.space(bytes, "")?;
            let before = modified(source)?;
            source.rewind()?;
            let mut h = Sha256::new();
            let mut buffer = vec![0; 1024 * 1024];
            let mut done = 0u64;
            let mut checked = 0u64;
            loop {
                let n = source.read(&mut buffer)?;
                if n == 0 {
                    break;
                }
                done += n as u64;
                ensure!(done <= bytes, "Source changed during copy");
                file.write_all(&buffer[..n])?;
                h.update(&buffer[..n]);
                if done - checked >= 32 * 1024 * 1024 {
                    authorize()?;
                    self.space(bytes - done, "")?;
                    checked = done;
                }
            }
            ensure!(
                done == bytes
                    && modified(source)? == before
                    && format!("{:x}", h.finalize()) == digest,
                "Source changed during copy"
            );
            files::sync_storage(&file)?;
            authorize()?;
            self.check_root("originals", root)?;
            renameat_with(
                &folder,
                temporary.as_str(),
                &folder,
                file_name(&destination),
                RenameFlags::NOREPLACE,
            )?;
            files::sync_storage_directory_fd(&folder)?;
            Ok(())
        })();
        if result.is_err() {
            let _ = unlinkat(&folder, temporary.as_str(), AtFlags::empty());
        }
        result?;
        Ok(destination)
    }
    fn drive_register_audio(
        &self,
        actor: &Actor,
        input: &InputFile,
        job: &DriveImport,
        destination: &str,
        digest: &str,
        authorize: &impl Fn() -> Result<()>,
    ) -> Result<String> {
        let request = Begin {
            operation: key(&format!("drive-register:{}:{}", job.id, input.ordinal)),
            name: format!(
                "{}.{}",
                clean_component(stem(destination), "Audio"),
                extension(destination)
            ),
            size: input.bytes,
            sha256: digest.into(),
            root: "originals".into(),
            path: destination.into(),
            ..Begin::default()
        };
        let registered = self.begin(actor, &request, true)?;
        if registered.state == "complete" {
            return Ok(registered.file);
        }
        let completed = (|| -> Result<Value> {
            self.prepare_verify(actor, &registered.id)?;
            let (folder, file, hash, stamp) =
                self.verify(actor, &registered.id, |_| authorize())?;
            authorize()?;
            self.complete(actor, &registered.id, &folder, &file, &hash, stamp)
        })();
        if completed.is_err() && authorize().is_ok() {
            // Registration does not own the physical source. Release a terminal failed job's slot.
            let _ = self.cancel(actor, &registered.id);
        }
        let result = completed?;
        Ok(result["id"]
            .as_str()
            .or_else(|| result["file"].as_str())
            .map(str::to_owned)
            .unwrap_or(self.get_job(actor, &registered.id)?.file))
    }
    pub fn run_drive_import(
        &self,
        job: &DriveImport,
        enabled: [bool; 3],
        authorize: impl Fn() -> Result<()>,
        queue_photos: impl Fn(&str) -> Result<String>,
    ) -> Result<()> {
        let source = dir(&job.source)?;
        ensure!(
            identity(&source)? == (job.device.clone(), job.inode.clone()),
            "Attached drive changed or is no longer mounted"
        );
        let check = || -> Result<()> {
            authorize()?;
            ensure!(self.drive_import_active(&job.id)?, "Import cancelled");
            let reopened = dir(&job.source)?;
            ensure!(
                identity(&reopened)? == (job.device.clone(), job.inode.clone()),
                "Attached drive changed"
            );
            Ok(())
        };
        self.drive_import_state(&job.id, "running", "")?;
        self.drive_inventory(job, &source, &check)?;
        let db = self.db()?;
        let actor = Actor {
            user: job.owner.clone(),
            admin: true,
        };
        let (_, root) = self.root("originals")?;
        let items = {
            let mut q=db.prepare("SELECT ordinal,path,bytes,stamp,batch FROM drive_import_files WHERE job=? AND result='pending' ORDER BY ordinal")?;
            q.query_map([&job.id], |r| {
                Ok(InputFile {
                    ordinal: r.get(0)?,
                    path: r.get(1)?,
                    bytes: r.get::<_, i64>(2)? as u64,
                    stamp: r.get(3)?,
                    batch: r.get(4)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?
        };
        let mut batch = None;
        let flush = || -> Result<()> {
            let mut q=db.prepare("SELECT batch,folder FROM drive_import_batches WHERE job=? AND scan='' ORDER BY batch")?;
            let pending = q
                .query_map([&job.id], |r| {
                    Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            drop(q);
            for (number, folder) in pending {
                let scan = queue_photos(&folder)?;
                crate::workspace::write_queue::execute(
                    &db,
                    "UPDATE drive_import_batches SET scan=? WHERE job=? AND batch=?",
                    params![scan, &job.id, number],
                )?;
            }
            Ok(())
        };
        // If interrupted during a batch, finish publishing its files before queuing that folder.
        for input in items {
            check()?;
            if batch.is_some_and(|b| b != input.batch) {
                flush()?;
            }
            batch = Some(input.batch);
            let mut kind = "Unrecognized";
            let mut digest = String::new();
            let mut destination = String::new();
            let stage_id = key(&format!("{}:{}", job.id, input.ordinal));
            let outcome = (|| -> Result<(&str, String)> {
                let ext = extension(&input.path);
                if !photo_ext(&ext) && !audio_ext(&ext) {
                    return Ok(("unrecognized", "Source preserved".into()));
                }
                let mut file = open_file(&source, &input.path, false, false)?;
                ensure!(
                    file.metadata()?.len() == input.bytes && modified(&file)? == input.stamp,
                    "Source changed since inventory"
                );
                ensure!(
                    input.bytes > 0 && input.bytes <= MAX_FILE,
                    "Unsupported file length"
                );
                digest = hash(&mut file, &check)?;
                ensure!(modified(&file)? == input.stamp, "Source changed");
                if photo_ext(&ext) && self.drive_duplicate("Photos", &digest)? {
                    kind = "Photos";
                    return Ok(("duplicate", "Already in library".into()));
                }
                if audio_ext(&ext) {
                    let explicit_book = ext == "m4b" || book_folder(&job.source.join(&input.path));
                    if self.drive_duplicate("Audiobooks", &digest)? {
                        kind = "Audiobooks";
                        return Ok(("duplicate", "Already in library".into()));
                    }
                    if !explicit_book && self.drive_duplicate("Music", &digest)? {
                        kind = "Music";
                        return Ok(("duplicate", "Already in library".into()));
                    }
                }
                file.rewind()?;
                let tags = if audio_ext(&ext) {
                    music::drive_metadata(file.try_clone()?).unwrap_or(Value::Null)
                } else {
                    Value::Null
                };
                kind = classify(&job.source, &input.path, &tags);
                if kind == "Unrecognized" {
                    return Ok(("unrecognized", "Source preserved".into()));
                }
                // Preserve conventional standalone album-art files for review.
                if kind == "Photos"
                    && matches!(
                        stem(&input.path).to_ascii_lowercase().as_str(),
                        "cover" | "folder" | "albumart" | "front" | "back" | "artwork"
                    )
                {
                    let prefix = parent(&input.path);
                    let audio = job.source.join(prefix);
                    let named = book_folder(&audio)
                        || audio
                            .components()
                            .any(|c| c.as_os_str().eq_ignore_ascii_case("music"));
                    if named {
                        kind = "Unrecognized";
                        return Ok((
                            "unrecognized",
                            "Possible album artwork; source preserved".into(),
                        ));
                    }
                }
                if matches!(kind, "Music" | "Audiobooks") {
                    ensure!(has_audio(&tags), "Could not read an audio stream");
                }
                ensure!(modified(&file)? == input.stamp, "Source changed");
                if self.drive_duplicate(kind, &digest)? {
                    return Ok(("duplicate", "Already in library".into()));
                }
                if kind=="Photos"&&db.query_row("SELECT EXISTS(SELECT 1 FROM drive_import_files f JOIN drive_import_batches b USING(job,batch) WHERE f.kind='Photos' AND f.digest=? AND f.result='staged' AND (f.job=? OR b.scan<>''))",params![&digest,&job.id],|r|r.get::<_,bool>(0))? {
                    let mut q=db.prepare("SELECT f.destination FROM drive_import_files f JOIN drive_import_batches b USING(job,batch) WHERE f.kind='Photos' AND f.digest=? AND f.result='staged' AND (f.job=? OR b.scan<>'')")?;
                    for p in q.query_map(params![&digest,&job.id],|r|r.get::<_,String>(0))?{if optional_file(&root,&p?)?.is_some(){return Ok(("duplicate","Already staged for Photos".into()));}}
                }
                if job.preview {
                    if db.query_row("SELECT EXISTS(SELECT 1 FROM drive_import_files WHERE job=? AND kind=? AND digest=? AND result='new')",params![job.id,kind,digest],|r|r.get::<_,bool>(0))? {return Ok(("duplicate","Another copy on source drive".into()));}
                    return Ok(("new", "Preview only".into()));
                }
                let idx = match kind {
                    "Photos" => 0,
                    "Music" => 1,
                    _ => 2,
                };
                if !enabled[idx] {
                    return Ok((
                        "skipped",
                        "Destination app is disabled or shared access unavailable".into(),
                    ));
                }
                if kind == "Photos" {
                    let folder = format!(
                        "From Attached Drive {}/batch-{:05}",
                        &job.id[..12],
                        input.batch
                    );
                    let target = format!(
                        "{}/{}/{}/{}",
                        self.photos_folder()?,
                        folder,
                        &key(parent(&input.path))[..12],
                        file_name(&input.path)
                    );
                    destination = self.drive_copy(
                        &mut file,
                        &root,
                        &target,
                        &digest,
                        input.bytes,
                        &stage_id,
                        &check,
                    )?;
                    crate::workspace::write_queue::execute(
                        &db,
                        "INSERT OR IGNORE INTO drive_import_batches VALUES(?,?,?,'')",
                        params![job.id, input.batch, folder],
                    )?;
                    return Ok(("staged", "Queued for regular Photos scan".into()));
                }
                let book = kind == "Audiobooks";
                let audio = audio_details(&input.path, &tags, book);
                let artist = clean_component(&audio.author, "Unknown author");
                let album = clean_component(&audio.album, "Unknown title");
                let title = clean_component(&audio.title, "Track");
                let folder = if book {
                    format!(
                        "Audiobooks/{artist}/{album}/{}",
                        clean_component(&audio.version, "Original recording")
                    )
                } else {
                    format!("Music/{artist}/{album}")
                };
                let track = if audio.disc > 1 && !book {
                    format!("{}-{:02}", audio.disc, audio.position)
                } else {
                    format!("{:02}", audio.position)
                };
                let target = format!("{folder}/{track} {title}.{ext}");
                destination = self.drive_copy(
                    &mut file,
                    &root,
                    &target,
                    &digest,
                    input.bytes,
                    &stage_id,
                    &check,
                )?;
                let registered =
                    self.drive_register_audio(&actor, &input, job, &destination, &digest, &check)?;
                if book {
                    self.drive_attach_book(&audio, &registered)?;
                } else {
                    let receipt=self.music(&actor,false,json!({"action":"import","file":registered,"revision":1,"operation":key(&format!("drive-music:{}:{}",job.id,input.ordinal)),"batch":job.id}),||check().is_ok())?;
                    ensure!(
                        receipt["result"] == "added" || receipt["result"] == "duplicate",
                        "Music metadata could not be imported"
                    );
                }
                Ok(("added", String::new()))
            })();
            let (state, detail) = match outcome {
                Ok(v) => v,
                Err(error) => {
                    if !self.drive_import_active(&job.id)? {
                        return Ok(());
                    }
                    // A missing or replaced source stops the job without marking the current file failed.
                    check()?;
                    if error
                        .downcast_ref::<FileError>()
                        .is_some_and(|e| matches!(e, FileError::Full))
                    {
                        // The part staged so far may be scanned while the job is paused.
                        // Remaining files get a fresh batch so they cannot arrive in an old scan.
                        let staged=db.query_row("SELECT EXISTS(SELECT 1 FROM drive_import_batches WHERE job=? AND batch=?)",params![job.id,input.batch],|r|r.get::<_,bool>(0))?;
                        if staged {
                            let fresh=db.query_row("SELECT coalesce(max(batch),0)+1 FROM drive_import_files WHERE job=?",[&job.id],|r|r.get::<_,i64>(0))?;
                            crate::workspace::write_queue::execute(
                                &db,
                                "UPDATE drive_import_files SET batch=? WHERE job=? AND batch=? AND result='pending'",
                                params![fresh, job.id, input.batch],
                            )?;
                        }
                        flush()?;
                        self.drive_import_state(
                            &job.id,
                            "paused",
                            "Destination storage is full; resume after making space",
                        )?;
                        return Ok(());
                    }
                    ("error", format!("{error:#}"))
                }
            };
            crate::workspace::write_queue::execute(
                &db,
                "UPDATE drive_import_files SET kind=?,result=?,digest=?,destination=?,detail=? WHERE job=? AND ordinal=?",
                params![
                    kind,
                    state,
                    digest,
                    destination,
                    detail,
                    job.id,
                    input.ordinal
                ],
            )?;
        }
        flush()?;
        self.drive_import_state(
            &job.id,
            "complete",
            if job.preview {
                "Preview complete"
            } else {
                "Source preserved; any staged Photos are in the scan queue"
            },
        )?;
        Ok(())
    }
    fn drive_attach_book(&self, audio: &AudioDetails, file: &str) -> Result<()> {
        let db = self.db()?;
        audiobooks::ensure_drive_schema(&db)?;
        let tx = crate::workspace::write_queue::transaction(&db)?;
        if tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM audiobook_parts WHERE file=?)",
            [file],
            |r| r.get::<_, bool>(0),
        )? {
            return Ok(());
        }
        let book = tx
            .query_row(
                "SELECT id FROM audiobook_books WHERE author=? AND title=?",
                params![audio.author, audio.album],
                |r| r.get::<_, String>(0),
            )
            .optional()?
            .unwrap_or(core::token()?);
        tx.execute(
            "INSERT OR IGNORE INTO audiobook_books VALUES(?,?,?,'')",
            params![book, audio.author, audio.album],
        )?;
        let recording = tx
            .query_row(
                "SELECT id FROM audiobook_recordings WHERE book=? AND version=?",
                params![book, audio.version],
                |r| r.get::<_, String>(0),
            )
            .optional()?
            .unwrap_or(core::token()?);
        tx.execute("INSERT OR IGNORE INTO audiobook_recordings(id,book,version,year,narrators) VALUES(?,?,?,?,?)",params![recording,book,audio.version,audio.year,serde_json::to_string(&audio.narrators)?])?;
        let mut position = audio.position;
        if position <= 0
            || tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM audiobook_parts WHERE recording=? AND position=?)",
                params![recording, position],
                |r| r.get::<_, bool>(0),
            )?
        {
            position = tx.query_row(
                "SELECT coalesce(max(position),0)+1 FROM audiobook_parts WHERE recording=?",
                [&recording],
                |r| r.get(0),
            )?;
        }
        let part = core::token()?;
        tx.execute(
            "INSERT INTO audiobook_parts VALUES(?,?,?,?,?,?,'[]')",
            params![part, recording, position, audio.title, file, audio.duration],
        )?;
        if !audio.narrators.is_empty() {
            tx.execute(
                "INSERT INTO audiobook_part_narrators VALUES(?,?)",
                params![part, serde_json::to_string(&audio.narrators)?],
            )?;
        }
        tx.commit()?;
        Ok(())
    }
}
