//! Opt-in reconciliation of managed Music originals. Each file publication has
//! a durable intent so a crash can restore the previous original or finish cleanup.
use super::*;
use lofty::{
    config::WriteOptions,
    file::TaggedFileExt,
    picture::{Picture, PictureType},
    probe::Probe,
    tag::{Accessor, ItemKey, Tag, TagExt, TagType},
};
use rustix::fs::{AtFlags, RenameFlags, renameat_with, unlinkat};
use std::{io::BufReader, os::unix::fs::MetadataExt};

const STAGE: &str = ".hearth-music-maintenance";
const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS music_organizer_settings(id INTEGER PRIMARY KEY CHECK(id=1), organize INTEGER NOT NULL, tags INTEGER NOT NULL, daily INTEGER NOT NULL, next_run INTEGER NOT NULL);
INSERT OR IGNORE INTO music_organizer_settings VALUES(1,0,0,0,0);
CREATE TABLE IF NOT EXISTS music_organizer_jobs(id TEXT PRIMARY KEY, owner TEXT NOT NULL, created INTEGER NOT NULL, state TEXT NOT NULL, organize INTEGER NOT NULL, tags INTEGER NOT NULL, total INTEGER);
CREATE TABLE IF NOT EXISTS music_organizer_items(job TEXT NOT NULL REFERENCES music_organizer_jobs(id), audio TEXT NOT NULL, state TEXT NOT NULL DEFAULT 'pending', moved INTEGER NOT NULL DEFAULT 0, tagged INTEGER NOT NULL DEFAULT 0, detail TEXT NOT NULL DEFAULT '', PRIMARY KEY(job,audio));
CREATE TABLE IF NOT EXISTS music_organizer_intent(slot INTEGER PRIMARY KEY CHECK(slot=1), data TEXT NOT NULL, committed INTEGER NOT NULL DEFAULT 0);
";

fn schema(db: &Connection) -> Result<()> {
    if !db.table_exists(None, "music_organizer_settings")? {
        let tx = crate::workspace::write_queue::transaction(&db)?;
        tx.execute_batch(SCHEMA)?;
        tx.commit()?;
    }
    Ok(())
}

pub(super) fn clear(db: &Connection) -> Result<()> {
    if db.table_exists(None, "music_organizer_settings")? {
        ensure!(
            !db.query_row(
                "SELECT EXISTS(SELECT 1 FROM music_organizer_intent)",
                [],
                |r| r.get::<_, bool>(0)
            )?,
            "Music has an unfinished original update"
        );
        crate::workspace::write_queue::execute_batch(&db,"DELETE FROM music_organizer_items;DELETE FROM music_organizer_jobs;DELETE FROM music_organizer_settings;INSERT INTO music_organizer_settings VALUES(1,0,0,0,0);")?;
    }
    Ok(())
}

fn config(db: &Connection) -> Result<Value> {
    if !db.table_exists(None, "music_organizer_settings")? {
        return Ok(json!({"organize":false,"tags":false,"daily":false,"nextRun":0}));
    }
    Ok(db.query_row("SELECT organize,tags,daily,next_run FROM music_organizer_settings WHERE id=1",[],|r|Ok(json!({"organize":r.get::<_,bool>(0)?,"tags":r.get::<_,bool>(1)?,"daily":r.get::<_,bool>(2)?,"nextRun":r.get::<_,i64>(3)?})))?)
}
fn status(db: &Connection) -> Result<Value> {
    let settings = config(db)?;
    if !db.table_exists(None, "music_organizer_jobs")? {
        return Ok(json!({"settings":settings,"job":null,"issues":[]}));
    }
    let job:Option<Value>=db.query_row("
        SELECT j.id,j.state,j.total,j.organize,j.tags,j.created,
        count(CASE WHEN i.state<>'pending' THEN 1 END),coalesce(sum(i.moved),0),coalesce(sum(i.tagged),0),
        count(CASE WHEN i.state='skipped' THEN 1 END),count(CASE WHEN i.state='failed' THEN 1 END)
        FROM music_organizer_jobs j LEFT JOIN music_organizer_items i ON i.job=j.id
        WHERE j.id=(SELECT id FROM music_organizer_jobs ORDER BY created DESC,rowid DESC LIMIT 1) GROUP BY j.id
    ",[],|r|Ok(json!({"id":r.get::<_,String>(0)?,"state":r.get::<_,String>(1)?,"total":r.get::<_,Option<i64>>(2)?,"organize":r.get::<_,bool>(3)?,"tags":r.get::<_,bool>(4)?,"started":r.get::<_,i64>(5)?,"done":r.get::<_,i64>(6)?,"moved":r.get::<_,i64>(7)?,"tagged":r.get::<_,i64>(8)?,"skipped":r.get::<_,i64>(9)?,"failed":r.get::<_,i64>(10)?}))).optional()?;
    let issues = if let Some(job) = &job {
        rows(
            db,
            "SELECT coalesce(a.name,i.audio) AS name,i.state,i.detail FROM music_organizer_items i LEFT JOIN music_audio a ON a.id=i.audio WHERE i.job=? AND i.state IN ('skipped','failed') ORDER BY i.rowid LIMIT 50",
            [text(job, "id")],
        )?
    } else {
        vec![]
    };
    let active_jobs=rows(db,"SELECT j.id,j.state,j.total,count(CASE WHEN i.state<>'pending' THEN 1 END) AS done,coalesce(sum(i.moved),0) AS moved,coalesce(sum(i.tagged),0) AS tagged,count(CASE WHEN i.state='skipped' THEN 1 END) AS skipped,count(CASE WHEN i.state='failed' THEN 1 END) AS failed FROM music_organizer_jobs j LEFT JOIN music_organizer_items i ON i.job=j.id WHERE j.state IN ('queued','running') GROUP BY j.id ORDER BY j.created,j.rowid",[])?;
    Ok(
        json!({"settings":settings,"job":job,"activeJobs":active_jobs,"issues":issues,"recovering":db.query_row("SELECT EXISTS(SELECT 1 FROM music_organizer_intent)",[],|r|r.get::<_,bool>(0))?}),
    )
}
fn enqueue(db: &mut Connection, owner: &str) -> Result<String> {
    let tx = crate::workspace::write_queue::transaction(&db)?;
    if let Some(id) = tx
        .query_row(
            "SELECT id FROM music_organizer_jobs WHERE state IN ('queued','running') LIMIT 1",
            [],
            |r| r.get::<_, String>(0),
        )
        .optional()?
    {
        return Ok(id);
    }
    let c = config(&tx)?;
    require(
        c["organize"] == true || c["tags"] == true,
        FileError::Invalid("Enable at least one originals option."),
    )?;
    let id = core::token()?;
    let now = core::now() as i64;
    tx.execute(
        "INSERT INTO music_organizer_jobs VALUES(?,?,?,'queued',?,?,NULL)",
        params![id, owner, now, c["organize"] == true, c["tags"] == true],
    )?;
    if c["daily"] == true {
        tx.execute(
            "UPDATE music_organizer_settings SET next_run=? WHERE id=1",
            [now + 86_400_000],
        )?;
    }
    tx.commit()?;
    Ok(id)
}

// Reuse the durable originals worker with a snapshot of this album's audio IDs.
fn enqueue_album(db: &Connection, owner: &str, album: &str) -> Result<String> {
    let tx = crate::workspace::write_queue::transaction(db)?;
    require(tx.query_row("SELECT EXISTS(SELECT 1 FROM music_albums WHERE owner='@Family' AND id=?)",[album],|r|r.get::<_,bool>(0))?,BAD)?;
    let settings=config(&tx)?;
    let id=core::token()?;
    tx.execute("INSERT INTO music_organizer_jobs VALUES(?,?,?,'queued',?,1,0)",params![id,owner,core::now() as i64,settings["organize"]==true])?;
    let total=tx.execute("INSERT INTO music_organizer_items(job,audio) SELECT DISTINCT ?,s.audio FROM music_songs s WHERE s.owner='@Family' AND s.album=? AND s.trashed=0",[&id,album])?;
    require(total>0,FileError::Invalid("The album has no active tracks."))?;
    tx.execute("UPDATE music_organizer_jobs SET total=? WHERE id=?",params![total as i64,id])?;
    tx.commit()?;
    Ok(id)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Track {
    audio: String,
    file: String,
    revision: u64,
    owner: String,
    blob: String,
    path: String,
    root: String,
    size: u64,
    digest: String,
    stamp: i64,
    name: String,
    tags: String,
    title: String,
    artist: String,
    album: String,
    album_artist: String,
    album_id: String,
    year: String,
    genre: String,
    recording: String,
    disc: u32,
    disc_total: u32,
    position: u32,
    cover: Option<String>,
    cover_version: Option<u64>,
    edition: String,
}
fn track(db: &Connection, audio: &str) -> Result<Option<Track>> {
    // A shared recording used by multiple albums has no unambiguous physical
    // album. A blob shared by Files revisions also cannot be rewritten safely.
    Ok(db.query_row("SELECT a.id,a.file,a.revision,e.owner,b.id,b.path,b.root,b.size,b.sha256,b.modified,v.name,a.tags,
        s.title,s.artist,l.title,l.artist,l.id,l.year,s.genre,s.recording,s.disc,s.position,l.cover,l.cover_version,l.edition,
        max(1,coalesce((SELECT max(peer.disc) FROM music_songs peer WHERE peer.album=l.id AND peer.owner=s.owner AND peer.trashed=0),0),
              coalesce((SELECT max(slot.disc) FROM music_slots slot WHERE slot.album=l.id AND slot.owner=s.owner),0))
        FROM music_audio a JOIN music_songs s ON s.audio=a.id JOIN music_albums l ON l.id=s.album
        JOIN file_entries e ON e.id=a.file JOIN file_versions v ON v.file=a.file AND v.number=a.revision
        JOIN file_blobs b ON b.id=v.blob
        WHERE a.id=? AND a.owner='@Family' AND s.trashed=0 AND e.archived=0 AND e.head=a.revision AND a.digest=b.sha256
        AND (SELECT count(*) FROM music_songs WHERE audio=a.id AND trashed=0)=1
        AND (SELECT count(*) FROM music_audio WHERE file=a.file AND revision=a.revision)=1
        AND (SELECT count(*) FROM file_versions WHERE blob=b.id)=1",
        [audio],|r|Ok(Track{
            audio:r.get(0)?,file:r.get(1)?,revision:number(r,2)?,owner:r.get(3)?,blob:r.get(4)?,path:r.get(5)?,root:r.get(6)?,
            size:number(r,7)?,digest:r.get(8)?,stamp:r.get(9)?,name:r.get(10)?,tags:r.get::<_,Option<String>>(11)?.unwrap_or_else(||"{}".into()),
            title:r.get(12)?,artist:r.get(13)?,album:r.get(14)?,album_artist:r.get(15)?,album_id:r.get(16)?,year:r.get(17)?,genre:r.get(18)?,
            recording:r.get(19)?,disc:r.get(20)?,position:r.get(21)?,cover:r.get(22)?,cover_version:r.get::<_,Option<i64>>(23)?.and_then(|v|u64::try_from(v).ok()),edition:r.get(24)?,disc_total:r.get(25)?,
        })).optional()?)
}
fn component(value: &str, limit: usize, fallback: &str) -> String {
    let mut result = String::new();
    for ch in value.trim().chars() {
        let ch = if ch.is_control()
            || matches!(ch, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
        {
            '_'
        } else {
            ch
        };
        if result.len() + ch.len_utf8() > limit {
            break;
        }
        result.push(ch);
    }
    let trimmed = result.trim_matches(|ch: char| ch == '.' || ch.is_whitespace());
    if trimmed.is_empty() {
        fallback.into()
    } else {
        trimmed.into()
    }
}
fn managed(path: &str) -> bool {
    Path::new(path).starts_with("Music")
        || Path::new(path).starts_with(format!("{}/Music", family::ROOT))
}
fn optional(root: &File, path: &str) -> Result<Option<File>> {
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
fn digest(mut file: &File) -> Result<String> {
    file.rewind()?;
    let mut hash = Sha256::new();
    std::io::copy(&mut file, &mut hash)?;
    Ok(format!("{:x}", hash.finalize()))
}
fn choose_path(db: &Connection, root: &File, t: &Track) -> Result<String> {
    let artist = component(&t.album_artist, 120, "Unknown artist");
    let album = component(&t.album, 120, "Unknown album");
    let song = component(&t.title, 135, "Unknown track");
    let ext = extension(&t.path);
    ensure!(
        !ext.is_empty() && ext.len() <= 12 && ext.bytes().all(|b| b.is_ascii_alphanumeric()),
        "Unsupported file extension"
    );
    let parent = format!("Music/{artist}/{album}");
    subdir(root, &parent, true)?;
    for n in 1..10000 {
        let suffix = if n == 1 {
            String::new()
        } else {
            format!(" ({n})")
        };
        let path = format!("{parent}/{:02} {song}{suffix}.{ext}", t.position);
        // SMB may expose the same original with differently cased names.
        if path.eq_ignore_ascii_case(&t.path) {
            return Ok(t.path.clone());
        }
        let collision=db.query_row("SELECT EXISTS(SELECT 1 FROM file_blobs WHERE root='originals' AND path=? COLLATE NOCASE)",[&path],|r|r.get::<_,bool>(0))?;
        if !collision && optional(root, &path)?.is_none() {
            return Ok(path);
        }
    }
    anyhow::bail!("Too many files with the same destination name")
}

fn read_tag(file: &File) -> Result<Tag> {
    let mut reader = file.try_clone()?;
    reader.rewind()?;
    let parsed = Probe::new(BufReader::new(reader))
        .guess_file_type()?
        .read()?;
    Ok(parsed
        .primary_tag()
        .cloned()
        .unwrap_or_else(|| Tag::new(parsed.primary_tag_type())))
}
fn text_field(tag: &mut Tag, key: ItemKey, value: &str) -> Result<bool> {
    if value.is_empty() || tag.get_string(key.clone()) == Some(value) {
        return Ok(false);
    }
    ensure!(
        tag.insert_text(key, value.into()),
        "Audio format cannot store this field"
    );
    Ok(true)
}
fn wanted_tag(source: &File, t: &Track, cover: Option<Picture>) -> Result<(Tag, bool)> {
    let mut tag = read_tag(source)?;
    let mut changed = false;
    for (key, value) in [
        (ItemKey::TrackTitle, t.title.as_str()),
        (ItemKey::TrackArtist, &t.artist),
        (ItemKey::AlbumTitle, &t.album),
        (ItemKey::AlbumArtist, &t.album_artist),
        (ItemKey::Genre, &t.genre),
        (ItemKey::RecordingDate, &t.year),
        (ItemKey::MusicBrainzRecordingId, &t.recording),
        (ItemKey::MusicBrainzReleaseId, &t.edition),
    ] {
        changed |= text_field(&mut tag, key, value)?;
    }
    if t.position > 0 && tag.track() != Some(t.position) {
        tag.set_track(t.position);
        changed = true;
    }
    let disc = if t.disc > 0 {
        t.disc
    } else {
        tag.disk()
            .filter(|&n| n >= 1 && n <= t.disc_total)
            .unwrap_or(1)
    };
    if tag.disk() != Some(disc) {
        tag.set_disk(disc);
        changed = true;
    }
    if tag.disk_total() != Some(t.disc_total) {
        tag.set_disk_total(t.disc_total);
        changed = true;
    }
    if let Some(mut cover) = cover {
        cover.set_pic_type(PictureType::CoverFront);
        let front = if tag.tag_type() == TagType::Mp4Ilst {
            tag.pictures().first()
        } else {
            tag.get_picture_type(PictureType::CoverFront)
        };
        if front.is_none_or(|p| p.data() != cover.data()) {
            if tag.tag_type() == TagType::Mp4Ilst {
                tag.set_picture(0, cover);
            } else {
                tag.remove_picture_type(PictureType::CoverFront);
                tag.push_picture(cover);
            }
            changed = true;
        }
    }
    Ok((tag, changed))
}
fn cover_picture(catalog: &Catalog, db: &Connection, t: &Track) -> Result<Option<Picture>> {
    if let (Some(file), Some(revision)) = (&t.cover, t.cover_version) {
        let user: String =
            db.query_row("SELECT owner FROM file_entries WHERE id=?", [file], |r| {
                r.get(0)
            })?;
        let (input, _, _, _, _) = catalog.content(&Actor { user, admin: false }, file, revision)?;
        ensure!(
            input.metadata()?.len() <= 32 * 1024 * 1024,
            "Artwork exceeds available embedding budget"
        );
        let mut picture = Picture::from_reader(&mut input.take(32 * 1024 * 1024))?;
        picture.set_pic_type(PictureType::CoverFront);
        return Ok(Some(picture));
    }
    // Fall back to an embedded front cover on the earliest track in the album.
    let mut query=db.prepare("SELECT a.file,a.revision,e.owner FROM music_songs s JOIN music_audio a ON a.id=s.audio JOIN file_entries e ON e.id=a.file WHERE s.album=? AND s.trashed=0 AND json_extract(a.tags,'$.embedded')=1 ORDER BY s.disc,s.position,s.id LIMIT 8")?;
    let candidates = query
        .query_map([&t.album_id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                number(r, 1)?,
                r.get::<_, String>(2)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (file, revision, user) in candidates {
        if let Ok((audio, _, _, _, _)) =
            catalog.content(&Actor { user, admin: false }, &file, revision)
            && let Ok(tag) = read_tag(&audio)
            && let Some(p) = tag
                .get_picture_type(PictureType::CoverFront)
                .or_else(|| tag.pictures().first())
        {
            return Ok(Some(p.clone()));
        }
    }
    Ok(None)
}

#[derive(Serialize, Deserialize)]
struct Intent {
    job: String,
    audio: String,
    source: String,
    target: String,
    backup: String,
    stage: Option<String>,
    old_size: u64,
    old_digest: String,
    old_inode: u64,
    old_device: u64,
    new_size: u64,
    new_digest: String,
    prepared: bool,
}
// While an original is moving, an already authorized Files or Music reader
// can still open the previous audio inode from the journal's known location.
pub(super) fn fallback(db: &Connection, blob: &Blob) -> Result<Vec<(String, u64, u64)>> {
    if blob.root != "originals" || !db.table_exists(None, "music_organizer_intent")? {
        return Ok(vec![]);
    }
    let raw: Option<String> = db
        .query_row(
            "SELECT data FROM music_organizer_intent WHERE slot=1 AND committed=0",
            [],
            |r| r.get(0),
        )
        .optional()?;
    let Some(raw) = raw else { return Ok(vec![]) };
    let i: Intent = serde_json::from_str(&raw)?;
    if !i.prepared
        || i.source != blob.path
        || i.old_digest != blob.sha256
        || i.old_size != blob.size
    {
        return Ok(vec![]);
    }
    let mut paths = vec![(i.backup, i.old_device, i.old_inode)];
    if i.stage.is_none() {
        paths.push((i.target, i.old_device, i.old_inode));
    }
    Ok(paths)
}
fn file_matches(root: &File, path: &str, size: u64, sha: &str) -> Result<bool> {
    let Some(f) = optional(root, path)? else {
        return Ok(false);
    };
    Ok(f.metadata()?.len() == size && digest(&f)? == sha)
}
fn split(path: &str) -> Result<(&str, &str)> {
    relative(path)?;
    path.rsplit_once('/').context("Invalid original path")
}
fn rename(root: &File, from: &str, to: &str) -> Result<()> {
    let (a, old) = split(from)?;
    let (b, new) = split(to)?;
    let from = subdir(root, a, false)?;
    let to = subdir(root, b, false)?;
    renameat_with(&from, old, &to, new, RenameFlags::NOREPLACE)?;
    files::sync_storage_directory_fd(&from)?;
    files::sync_storage_directory_fd(&to)?;
    Ok(())
}
fn remove(root: &File, path: &str) -> Result<()> {
    if optional(root, path)?.is_some() {
        let (parent, name) = split(path)?;
        let dir = subdir(root, parent, false)?;
        unlinkat(&dir, name, AtFlags::empty())?;
        files::sync_storage_directory_fd(&dir)?;
    }
    Ok(())
}
fn prune(root: &File, source: &str) {
    let mut dir = Path::new(source).parent();
    while let Some(path) = dir {
        let Some(p) = path.to_str() else { break };
        if !managed(p) || p == "Music" || p == format!("{}/Music", family::ROOT) {
            break;
        }
        let Some((parent, name)) = p.rsplit_once('/') else {
            break;
        };
        if subdir(root, parent, false)
            .and_then(|fd| {
                unlinkat(&fd, name, AtFlags::REMOVEDIR)?;
                files::sync_storage_directory_fd(&fd)
            })
            .is_err()
        {
            break;
        }
        dir = path.parent();
    }
}
fn recover(db: &Connection, root: &File) -> Result<()> {
    let pending: Option<(String, bool)> = db
        .query_row(
            "SELECT data,committed FROM music_organizer_intent WHERE slot=1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some((raw, committed)) = pending else {
        return Ok(());
    };
    let i: Intent = serde_json::from_str(&raw)?;
    // A crash during preparation leaves only a server-owned staging file;
    // confirm the original has not been moved before discarding the staging file.
    if !i.prepared {
        ensure!(
            optional(root, &i.backup)?.is_none()
                && file_matches(root, &i.source, i.old_size, &i.old_digest)?,
            "Music source changed while staging"
        );
        if let Some(stage) = &i.stage {
            remove(root, stage)?;
        }
        crate::workspace::write_queue::execute(&db,"DELETE FROM music_organizer_intent WHERE slot=1", [])?;
        return Ok(());
    }
    // Never unlink any file which does not match the prepared or prior original.
    if committed {
        ensure!(
            file_matches(root, &i.target, i.new_size, &i.new_digest)?,
            "Published Music original changed"
        );
        if optional(root, &i.backup)?.is_some() {
            ensure!(
                file_matches(root, &i.backup, i.old_size, &i.old_digest)?,
                "Music backup changed"
            );
            remove(root, &i.backup)?;
        }
        if i.source != i.target {
            prune(root, &i.source);
        }
    } else if i.stage.is_some() {
        if optional(root, &i.backup)?.is_some() {
            ensure!(
                file_matches(root, &i.backup, i.old_size, &i.old_digest)?,
                "Music backup changed"
            );
            let stage_exists = optional(root, i.stage.as_deref().unwrap())?.is_some();
            // An existing staging file means publication never took place. A
            // destination created by an external writer must be left intact.
            if !stage_exists && optional(root, &i.target)?.is_some() {
                if file_matches(root, &i.target, i.new_size, &i.new_digest)? {
                    remove(root, &i.target)?;
                } else {
                    ensure!(i.source != i.target, "Music destination changed");
                }
            }
            ensure!(
                optional(root, &i.source)?.is_none(),
                "Music source replaced"
            );
            rename(root, &i.backup, &i.source)?;
        } else {
            ensure!(
                file_matches(root, &i.source, i.old_size, &i.old_digest)?,
                "Music source changed"
            );
        }
    } else if optional(root, &i.source)?.is_none() {
        if optional(root, &i.backup)?.is_some() {
            ensure!(
                file_matches(root, &i.backup, i.old_size, &i.old_digest)?,
                "Music backup changed"
            );
            rename(root, &i.backup, &i.source)?;
        } else {
            ensure!(
                file_matches(root, &i.target, i.old_size, &i.old_digest)?,
                "Music destination changed"
            );
            rename(root, &i.target, &i.source)?;
        }
    } else {
        ensure!(
            file_matches(root, &i.source, i.old_size, &i.old_digest)?,
            "Music source changed"
        );
    }
    if let Some(stage) = i.stage {
        if optional(root, &stage)?.is_some() {
            ensure!(
                file_matches(root, &stage, i.new_size, &i.new_digest)?,
                "Music staging file changed"
            );
            remove(root, &stage)?;
        }
    }
    crate::workspace::write_queue::execute(&db,"DELETE FROM music_organizer_intent WHERE slot=1", [])?;
    Ok(())
}
fn complete_item(
    db: &Connection,
    job: &str,
    audio: &str,
    state: &str,
    moved: bool,
    tagged: bool,
    detail: &str,
) -> Result<()> {
    crate::workspace::write_queue::execute(&db,"UPDATE music_organizer_items SET state=?,moved=?,tagged=?,detail=? WHERE job=? AND audio=? AND state='pending'",params![state,moved,tagged,detail,job,audio])?;
    Ok(())
}
fn active(db: &Connection, job: &str) -> Result<bool> {
    Ok(db.query_row(
        "SELECT state='running' FROM music_organizer_jobs WHERE id=?",
        [job],
        |r| r.get(0),
    )?)
}

fn reconcile(
    catalog: &Catalog,
    db: &mut Connection,
    root: &File,
    job: &str,
    audio: &str,
    organize: bool,
    tags: bool,
    authorized: &impl Fn() -> bool,
) -> Result<()> {
    let Some(t) = track(db, audio)? else {
        return complete_item(
            db,
            job,
            audio,
            "skipped",
            false,
            false,
            "Recording has multiple placements, a shared file revision, or no active track",
        );
    };
    if t.root != "originals" || !managed(&t.path) {
        return complete_item(
            db,
            job,
            audio,
            "skipped",
            false,
            false,
            "Original is outside the managed Music folders",
        );
    }
    let (mut source, _, _, _, _) = catalog.content(
        &Actor {
            user: t.owner.clone(),
            admin: false,
        },
        &t.file,
        t.revision,
    )?;
    ensure!(
        source.metadata()?.nlink() == 1,
        "Linked original cannot be changed"
    );
    let target = if organize {
        choose_path(db, root, &t)?
    } else {
        t.path.clone()
    };
    let moved = target != t.path;
    let mut temp = None;
    let mut issue = String::new();
    let mut new_tags = t.tags.clone();
    let mut new_size = t.size;
    let mut new_digest = t.digest.clone();
    let stage = format!("{STAGE}/{job}-{audio}.stage");
    let backup = format!("{STAGE}/{job}-{audio}.old");
    subdir(root, STAGE, true)?;
    ensure!(
        optional(root, &backup)?.is_none(),
        "Music has an unexpected recovery file"
    );
    if optional(root, &stage)?.is_some() {
        remove(root, &stage)?;
    }
    if tags {
        if !matches!(
            extension(&t.path).as_str(),
            "mp3"
                | "m4a"
                | "mp4"
                | "flac"
                | "ogg"
                | "opus"
                | "wav"
                | "aiff"
                | "aif"
                | "aac"
                | "ape"
                | "wv"
        ) {
            issue = "Tag writing is unavailable for this audio format".into();
        } else if matches!(
            extension(&t.path).as_str(),
            "m4a" | "mp4" | "wav" | "aiff" | "aif" | "ogg" | "opus" | "ape"
        ) && {
            let mut system = sysinfo::System::new()?;
            system.refresh_memory();
            t.size.saturating_mul(4) > system.available_memory()
        } {
            issue="Insufficient available memory to rewrite this container safely; retry when the server is idle".into();
        } else {
            let cover = cover_picture(catalog, db, &t)?;
            let (tag, changed) = wanted_tag(&source, &t, cover)?;
            if changed {
                catalog.space(t.size, "")?;
                ensure!(authorized(), "Music maintenance access ended");
                let preparing = Intent {
                    job: job.into(),
                    audio: audio.into(),
                    source: t.path.clone(),
                    target: target.clone(),
                    backup: backup.clone(),
                    stage: Some(stage.clone()),
                    old_size: t.size,
                    old_digest: t.digest.clone(),
                    old_inode: source.metadata()?.ino(),
                    old_device: source.metadata()?.dev(),
                    new_size: 0,
                    new_digest: String::new(),
                    prepared: false,
                };
                let tx = crate::workspace::write_queue::transaction(&db)?;
                ensure!(
                    active(&tx, job)? && track(&tx, audio)?.as_ref() == Some(&t),
                    "Track or job changed"
                );
                tx.execute(
                    "INSERT INTO music_organizer_intent VALUES(1,?,0)",
                    [serde_json::to_string(&preparing)?],
                )?;
                tx.commit()?;
                let mut output = open_file(root, &stage, true, true)?;
                let staged = (|| -> Result<()> {
                    source.rewind()?;
                    ensure!(
                        std::io::copy(&mut source, &mut output)? == t.size,
                        "Original changed during staging"
                    );
                    ensure!(digest(&output)? == t.digest, "Original checksum changed");
                    output.rewind()?;
                    tag.save_to(&mut output, WriteOptions::default())?;
                    files::sync_storage(&output)?;
                    let (reread, needs_changes) = wanted_tag(&output, &t, None)?;
                    ensure!(!needs_changes, "Written tags could not be verified");
                    for picture in tag.pictures() {
                        ensure!(
                            reread.pictures().iter().any(|p| p.data() == picture.data()),
                            "Written artwork could not be verified"
                        );
                    }
                    // Read the audio packet hash, independently of the container tags.
                    let before = analysis::audio_checksum(source.try_clone()?)?;
                    let after = analysis::audio_checksum(output.try_clone()?)?;
                    ensure!(
                        before == after,
                        "Audio checksum changed while writing metadata"
                    );
                    let mut metadata: Value =
                        serde_json::from_str(&t.tags).unwrap_or_else(|_| json!({}));
                    let actual = analysis::metadata(output.try_clone()?)?;
                    if !actual.is_null() && actual["streams"].is_array() {
                        metadata["format"] = actual["format"].clone();
                        metadata["streams"] = actual["streams"].clone();
                    }
                    metadata["embedded"] = json!(!reread.pictures().is_empty());
                    new_tags = metadata.to_string();
                    new_size = output.metadata()?.len();
                    new_digest = digest(&output)?;
                    Ok(())
                })();
                if let Err(error) = staged {
                    drop(output);
                    remove(root, &stage)?;
                    return Err(error);
                }
                temp = Some(stage.clone());
            }
        }
    }
    let tagged = temp.is_some();
    if !moved && !tagged {
        return complete_item(
            db,
            job,
            audio,
            if issue.is_empty() { "done" } else { "skipped" },
            false,
            false,
            &issue,
        );
    }
    ensure!(authorized(), "Music maintenance access ended");
    catalog.check_root("originals", root)?;
    ensure!(
        source.metadata()?.len() == t.size && modified(&source)? == t.stamp,
        "Original changed during preparation"
    );
    // Reserve the destination and persist the recovery description before moving any original.
    let intent = Intent {
        job: job.into(),
        audio: audio.into(),
        source: t.path.clone(),
        target: target.clone(),
        backup: backup.clone(),
        stage: temp.clone(),
        old_size: t.size,
        old_digest: t.digest.clone(),
        old_inode: source.metadata()?.ino(),
        old_device: source.metadata()?.dev(),
        new_size,
        new_digest: new_digest.clone(),
        prepared: true,
    };
    let tx = crate::workspace::write_queue::transaction(&db)?;
    ensure!(
        active(&tx, job)? && track(&tx, audio)?.as_ref() == Some(&t),
        "Track or job changed"
    );
    ensure!(
        !tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM music_audio WHERE owner=? AND digest=? AND id<>?)",
            params![FAMILY, new_digest, audio],
            |r| r.get::<_, bool>(0)
        )?,
        "Writing these tags would conflict with another catalog recording"
    );
    tx.execute("INSERT INTO music_organizer_intent VALUES(1,?,0) ON CONFLICT(slot) DO UPDATE SET data=excluded.data",[serde_json::to_string(&intent)?])?;
    tx.commit()?;
    let current = open_file(root, &t.path, false, false)?;
    ensure!(
        same_root(&source, &current)?
            && current.metadata()?.len() == t.size
            && modified(&current)? == t.stamp,
        "Original was replaced during preparation"
    );
    rename(root, &t.path, &backup)?;
    let original = open_file(root, &backup, false, false)?;
    ensure!(
        same_root(&source, &original)?
            && original.metadata()?.len() == t.size
            && modified(&original)? == t.stamp,
        "Original changed during move"
    );
    let prepared = open_file(root, temp.as_deref().unwrap_or(&backup), false, false)?;
    let stamp = modified(&prepared)?;
    rename(root, temp.as_deref().unwrap_or(&backup), &target)?;
    let new = open_file(root, &target, false, false)?;
    ensure!(
        same_root(&prepared, &new)?
            && new.metadata()?.len() == new_size
            && modified(&new)? == stamp,
        "Published original changed"
    );
    let new_stamp = modified(&new)?;
    catalog.check_root("originals", root)?;
    ensure!(authorized(), "Music maintenance access ended");
    let tx = crate::workspace::write_queue::transaction(&db)?;
    ensure!(
        active(&tx, job)? && track(&tx, audio)?.as_ref() == Some(&t),
        "Track or job changed during publication"
    );
    let name = if moved { split(&target)?.1 } else { &t.name };
    tx.execute(
        "UPDATE file_blobs SET path=?,size=?,sha256=?,modified=? WHERE id=?",
        params![target, new_size as i64, new_digest, new_stamp, t.blob],
    )?;
    if moved {
        tx.execute(
            "UPDATE file_versions SET name=? WHERE file=? AND number=?",
            params![name, t.file, t.revision as i64],
        )?;
        tx.execute("UPDATE file_entries SET name=? WHERE id=?", [name, &t.file])?;
    }
    tx.execute(
        "UPDATE music_audio SET name=?,digest=?,tags=? WHERE id=?",
        params![name, new_digest, new_tags, audio],
    )?;
    complete_item(
        &tx,
        job,
        audio,
        if issue.is_empty() { "done" } else { "skipped" },
        moved,
        tagged,
        &issue,
    )?;
    tx.execute(
        "UPDATE music_organizer_intent SET committed=1 WHERE slot=1",
        [],
    )?;
    tx.commit()?;
    // The catalog and original are now published. The journal protects cleanup
    // on a subsequent restart; no permanent duplicate audio is retained.
    if tagged {
        remove(root, &backup)?;
    }
    if moved {
        prune(root, &t.path);
    }
    crate::workspace::write_queue::execute(&db,"DELETE FROM music_organizer_intent WHERE slot=1", [])?;
    Ok(())
}
impl Catalog {
    pub fn music_organizer_pending(core: &Core) -> Result<bool> {
        core.check_identity()?;
        let pointer = read_pointer(core.root())?;
        let path = pointer
            .as_ref()
            .map(|v| v.path.clone())
            .unwrap_or_else(|| core.root().join("Meta"))
            .join(DATABASE);
        if !path.is_file() {
            return Ok(false);
        }
        let db = connection(&path, false)?;
        db.busy_timeout(std::time::Duration::from_millis(40))?;
        if !db.table_exists(None, "music_organizer_settings")? {
            return Ok(false);
        }
        Ok(db.query_row("SELECT EXISTS(SELECT 1 FROM music_organizer_jobs WHERE state IN ('queued','running')) OR EXISTS(SELECT 1 FROM music_organizer_intent) OR EXISTS(SELECT 1 FROM music_organizer_settings WHERE daily=1 AND next_run<=?)",[core::now() as i64],|r|r.get(0))?)
    }
    pub fn music_organizer_status(&self) -> Result<Value> {
        status(&self.db()?)
    }
    pub fn music_organizer_file_window(&self, job: &str) -> Result<Vec<Value>> {
        let db = self.db()?;
        let current: Option<i64> = db.query_row("SELECT min(rowid) FROM music_organizer_items WHERE job=? AND state='pending'",
            [job],|r|r.get(0))?;
        let anchor = match current {
            Some(n)=>n,
            None=>db.query_row("SELECT coalesce(max(rowid),0) FROM music_organizer_items WHERE job=?", [job],|r|r.get(0))?,
        };
        let mut q=db.prepare("
            WITH earlier AS (
                SELECT rowid AS ordinal,audio,state,moved,tagged FROM music_organizer_items
                WHERE job=?1 AND rowid<?2 ORDER BY rowid DESC LIMIT 50
            ), later AS (
                SELECT rowid AS ordinal,audio,state,moved,tagged FROM music_organizer_items
                WHERE job=?1 AND rowid>=?2 ORDER BY rowid LIMIT 51
            ), window AS (SELECT * FROM earlier UNION ALL SELECT * FROM later)
            SELECT i.ordinal,coalesce(b.path,a.name),i.state,i.moved,i.tagged,b.size
            FROM window i JOIN music_audio a ON a.id=i.audio AND a.owner='@Family'
            LEFT JOIN file_versions v ON v.file=a.file AND v.number=a.revision
            LEFT JOIN file_blobs b ON b.id=v.blob ORDER BY i.ordinal")?;
        let rows=q.query_map(params![job,anchor], |r| {
            let id:i64=r.get(0)?;
            let state:String=r.get(2)?;
            let result=match state.as_str() {
                "pending" if current==Some(id) => "current",
                "pending" => "pending",
                "skipped" => "skipped",
                "failed" => "error",
                _ if r.get::<_,bool>(3)? => "moved",
                _ if r.get::<_,bool>(4)? => "updated",
                _ => "checked",
            };
            Ok(json!({"id":id,"path":r.get::<_,String>(1)?,"result":result,"bytes":r.get::<_,Option<i64>>(5)?}))
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }
    pub fn music_organizer_cancel(&self, id: &str) -> Result<()> {
        let db = self.db()?;
        let tx = crate::workspace::write_queue::transaction(&db)?;
        require(tx.execute("UPDATE music_organizer_jobs SET state='stopped' WHERE id=? AND state IN ('queued','running')",[id])?==1,STALE)?;
        tx.execute(
            "INSERT OR IGNORE INTO app_activity(id,at,title,state) VALUES(?,?,?,'stopped')",
            params![
                format!("music-organizer:{id}"),
                core::now() as i64,
                "Organize Music originals"
            ],
        )?;
        tx.commit()?;
        Ok(())
    }
    pub(super) fn music_organizer_action(
        &self,
        actor: &Actor,
        personal: bool,
        p: &Value,
        authorized: impl Fn() -> bool,
    ) -> Result<Value> {
        require(
            actor.admin && !personal && authorized(),
            FileError::Forbidden,
        )?;
        let mut db = self.db()?;
        schema(&db)?;
        match text(p, "action") {
            "organizer-settings" => {}
            "organizer-configure" => {
                let org = p["organize"].as_bool().ok_or(BAD)?;
                let tags = p["tags"].as_bool().ok_or(BAD)?;
                let daily = p["daily"].as_bool().ok_or(BAD)?;
                require(!daily || org || tags, BAD)?;
                let old = config(&db)?;
                let next = if !daily {
                    0
                } else if old["daily"] == true {
                    old["nextRun"].as_i64().unwrap_or(0)
                } else {
                    core::now() as i64 + 86_400_000
                };
                crate::workspace::write_queue::execute(&db,"UPDATE music_organizer_settings SET organize=?,tags=?,daily=?,next_run=? WHERE id=1",params![org,tags,daily,next])?;
            }
            "organizer-start" => {
                enqueue(&mut db, &actor.user)?;
            }
            "organizer-album" => {
                enqueue_album(&db,&actor.user,needed(p,"album")?)?;
            }
            "organizer-cancel" => {
                self.music_organizer_cancel(needed(p, "id")?)?;
            }
            _ => return Err(BAD.into()),
        }
        status(&db)
    }
    pub fn music_organizer_tick(&self, admin: &str, authorized: impl Fn() -> bool) -> Result<bool> {
        let _operation = crate::workspace::write_queue::operation("Music · Organize originals");
        let mut db = self.db()?;
        if !db.table_exists(None, "music_organizer_settings")? {
            return Ok(false);
        }
        let (_, root) = self.root("originals")?;
        recover(&db, &root)?;
        if !authorized() {
            return Ok(false);
        }
        let c = config(&db)?;
        let mut job:Option<(String,String,bool,bool,Option<i64>)>=db.query_row("SELECT id,owner,organize,tags,total FROM music_organizer_jobs WHERE state IN ('queued','running') ORDER BY created,rowid LIMIT 1",[],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))).optional()?;
        if job.is_none()
            && c["daily"] == true
            && c["nextRun"].as_u64().unwrap_or(u64::MAX) <= core::now()
        {
            enqueue(&mut db, admin)?;
            job=db.query_row("SELECT id,owner,organize,tags,total FROM music_organizer_jobs WHERE state='queued' ORDER BY created,rowid LIMIT 1",[],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))).optional()?;
        }
        let Some((id, owner, organize, tags, total)) = job else {
            return Ok(false);
        };
        ensure!(owner == admin, "Administrator changed");
        if total.is_none() {
            let tx = crate::workspace::write_queue::transaction(&db)?;
            tx.execute("INSERT INTO music_organizer_items(job,audio) SELECT ?,a.id FROM music_audio a WHERE a.owner='@Family' AND EXISTS(SELECT 1 FROM music_songs WHERE audio=a.id AND trashed=0)",[&id])?;
            tx.execute("UPDATE music_organizer_jobs SET total=(SELECT count(*) FROM music_organizer_items WHERE job=?),state='running' WHERE id=? AND state='queued'",[&id,&id])?;
            tx.commit()?;
            crate::diagnostics::write(
                "media",
                "INFO",
                format_args!("Music originals maintenance started"),
            );
        }
        if !active(&db, &id)? {
            // An album-scoped job already has its item snapshot and total.
            if crate::workspace::write_queue::execute(&db,"UPDATE music_organizer_jobs SET state='running' WHERE id=? AND state='queued'",[&id])? != 1 {
                return Ok(false);
            }
        }
        let audio:Option<String>=db.query_row("SELECT audio FROM music_organizer_items WHERE job=? AND state='pending' ORDER BY rowid LIMIT 1",[&id],|r|r.get(0)).optional()?;
        if let Some(audio) = audio {
            if let Err(error) = reconcile(
                self,
                &mut db,
                &root,
                &id,
                &audio,
                organize,
                tags,
                &authorized,
            ) {
                recover(&db, &root)?;
                let staging = format!("{STAGE}/{id}-{audio}.stage");
                if optional(&root, &staging)?.is_some() {
                    remove(&root, &staging)?;
                }
                complete_item(&db, &id, &audio, "failed", false, false, &error.to_string())?;
            }
            return Ok(true);
        }
        let tx = crate::workspace::write_queue::transaction(&db)?;
        let failed: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM music_organizer_items WHERE job=? AND state='failed')",
            [&id],
            |r| r.get(0),
        )?;
        let state = if failed { "errors" } else { "complete" };
        let completed = tx.execute(
            "UPDATE music_organizer_jobs SET state=? WHERE id=? AND state='running'",
            params![state, id],
        )? == 1;
        if completed {
            tx.execute(
                "INSERT INTO app_activity(id,at,title,state) VALUES(?,?,?,?)",
                params![
                    format!("music-organizer:{id}"),
                    core::now() as i64,
                    "Organize Music originals",
                    state
                ],
            )?;
        }
        tx.commit()?;
        if completed {
            crate::diagnostics::write(
                "media",
                "INFO",
                format_args!("Music originals maintenance: {state}"),
            );
        }
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn original_publication_recovers_at_each_boundary() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = dir(&tmp.path().canonicalize()?)?;
        subdir(&root, "Music/Old", true)?;
        subdir(&root, "Music/New", true)?;
        subdir(&root, STAGE, true)?;
        let db = Connection::open_in_memory()?;
        crate::workspace::write_queue::execute_batch(&db,SCHEMA)?;
        let source = "Music/Old/01 Track.mp3";
        let target = "Music/New/01 Track.mp3";
        let stage = format!("{STAGE}/fixture.stage");
        let backup = format!("{STAGE}/fixture.old");
        let hash = |data: &[u8]| format!("{:x}", Sha256::digest(data));
        let old = b"original audio";
        let new = b"audio with tags";
        for (prepared, publish, commit, collision) in [
            (false, false, false, false),
            (true, false, false, false),
            (true, true, false, false),
            (true, true, true, false),
            (true, false, false, true),
        ] {
            std::fs::write(tmp.path().join(source), old)?;
            std::fs::write(tmp.path().join(&stage), new)?;
            let metadata = std::fs::metadata(tmp.path().join(source))?;
            let intent = Intent {
                job: "fixture".into(),
                audio: "audio".into(),
                source: source.into(),
                target: target.into(),
                backup: backup.clone(),
                stage: Some(stage.clone()),
                old_size: old.len() as u64,
                old_digest: hash(old),
                old_device: metadata.dev(),
                old_inode: metadata.ino(),
                new_size: new.len() as u64,
                new_digest: hash(new),
                prepared,
            };
            crate::workspace::write_queue::execute(&db,
                "INSERT INTO music_organizer_intent VALUES(1,?,?)",
                params![serde_json::to_string(&intent)?, commit],
            )?;
            if prepared {
                rename(&root, source, &backup)?;
            }
            if publish {
                rename(&root, &stage, target)?;
            }
            if collision {
                std::fs::write(tmp.path().join(target), new)?;
            }
            if prepared && !commit {
                let b = Blob {
                    id: "blob".into(),
                    root: "originals".into(),
                    path: source.into(),
                    size: old.len() as u64,
                    sha256: hash(old),
                    modified: 0,
                    kind: "existing".into(),
                };
                assert_eq!(fallback(&db, &b)?.first().unwrap().0, backup);
            }
            recover(&db, &root)?;
            assert!(!tmp.path().join(&stage).exists());
            assert!(!tmp.path().join(&backup).exists());
            if commit {
                assert_eq!(std::fs::read(tmp.path().join(target))?, new);
                assert!(!tmp.path().join(source).exists());
            } else {
                assert_eq!(std::fs::read(tmp.path().join(source))?, old);
                if collision {
                    assert_eq!(std::fs::read(tmp.path().join(target))?, new);
                    std::fs::remove_file(tmp.path().join(target))?;
                } else {
                    assert!(!tmp.path().join(target).exists());
                }
            }
            if commit {
                std::fs::remove_file(tmp.path().join(target))?;
            } else {
                std::fs::remove_file(tmp.path().join(source))?;
            }
            // The committed case may prune the empty previous album folder.
            subdir(&root, "Music/Old", true)?;
        }
        Ok(())
    }
}
