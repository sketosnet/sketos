//! Family or personal catalog, with immutable references to verified Files revisions.
use super::*;
#[path = "music_analysis.rs"]
mod analysis;
#[path = "music_artwork.rs"]
mod artwork;
#[path = "music_discogs.rs"]
mod discogs;
#[path = "music_organizer.rs"]
mod organizer;
#[path = "music_vault.rs"]
mod vault;
#[path = "music_tags.rs"]
mod tags;
use rusqlite::types::ValueRef;

const TABLES: &[&str] = &[
    "credits",
    "entries",
    "lists",
    "pairs",
    "discogs_track_credits",
    "slots",
    "tags",
    "songs",
    "discogs_releases",
    "albums",
    "aliases",
];
const SCHEMA: &str = include_str!("music.sql");
const BAD: FileError = FileError::Invalid("Check the song, album and field values.");
const STALE: FileError = FileError::Conflict("Music changed. Refresh before saving.");

const FAMILY: &str = "@Family";
pub(super) fn organizer_read_fallback(
    db: &Connection,
    blob: &Blob,
) -> Result<Vec<(String, u64, u64)>> {
    organizer::fallback(db, blob)
}
fn installed(db: &Connection) -> Result<bool> {
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name='music_schema')",
        [],
        |r| r.get(0),
    )?)
}
pub(super) fn clear(db: &Connection) -> Result<()> {
    if installed(db)? {
        organizer::clear(db)?;
        discogs::ensure_schema(db)?;
        tags::ensure_schema(db)?;
        crate::workspace::write_queue::execute(&db,"DELETE FROM music_discogs_settings", [])?;
        crate::workspace::write_queue::execute(&db,"DELETE FROM music_discogs_app_credentials", [])?;
        crate::workspace::write_queue::execute_batch(&db,"DROP TABLE IF EXISTS music_vault_evidence")?;
        for table in ["delta", "history", "imports"]
            .iter()
            .chain(TABLES)
            .chain(["analysis", "audio"].iter())
        {
            crate::workspace::write_queue::execute(&db,&format!("DELETE FROM music_{table}"), [])?;
        }
    }
    Ok(())
}

pub(super) fn rows(db: &Connection, sql: &str, args: impl rusqlite::Params) -> Result<Vec<Value>> {
    let mut stmt = db.prepare(sql)?;
    let mut result = vec![];
    let mut cursor = stmt.query(args)?;
    while let Some(row) = cursor.next()? {
        let mut obj = json!({});
        for (i, key) in row.as_ref().column_names().enumerate() {
            obj[key] = match row.get_ref(i)? {
                ValueRef::Integer(n) => json!(n),
                ValueRef::Real(n) => json!(n),
                ValueRef::Text(s) => json!(std::str::from_utf8(s)?),
                _ => Value::Null,
            };
        }
        result.push(obj)
    }
    Ok(result)
}

// Connection-local triggers journal only changed rows, including multi-song operations.
// Column names come from the application schema, never from a request.
fn columns(db: &Connection, table: &str) -> Result<Vec<String>> {
    require(TABLES.contains(&table), BAD)?;
    Ok(db
        .prepare("SELECT name FROM pragma_table_info(?1) ORDER BY cid")?
        .query_map([format!("music_{table}")], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?)
}
fn journal(db: &Connection, seq: i64) -> Result<()> {
    for table in TABLES {
        let cols = columns(db, table)?;
        let snapshot = |side: &str| {
            format!(
                "json_object({})",
                cols.iter()
                    .map(|c| format!("'{c}',{side}.{c}"))
                    .collect::<Vec<_>>()
                    .join(",")
            )
        };
        for event in ["INSERT", "UPDATE", "DELETE"] {
            let old = if event == "INSERT" {
                "NULL".into()
            } else {
                snapshot("old")
            };
            let new = if event == "DELETE" {
                "NULL".into()
            } else {
                snapshot("new")
            };
            let side = if event == "DELETE" { "old" } else { "new" };
            db.execute_batch(&format!("CREATE TEMP TRIGGER log_{table}_{event} AFTER {event} ON music_{table} BEGIN
 INSERT INTO music_delta(seq,kind,item,before,after) VALUES({seq},'{table}',{side}.id,{old},{new}); END;"))?;
        }
    }
    Ok(())
}
fn undo(db: &Connection, user: &str, target: i64, seq: i64) -> Result<()> {
    let latest:Option<i64>=db.query_row("SELECT max(seq) FROM music_history WHERE owner=? AND seq<? AND undone=0 AND action NOT IN ('undo','import')",params![user,seq],|r|r.get(0))?;
    require(latest == Some(target), STALE)?;
    let changes = rows(
        db,
        "SELECT * FROM music_delta WHERE seq=? ORDER BY n DESC",
        [target],
    )?;
    for change in changes {
        let table = change["kind"].as_str().ok_or(BAD)?;
        let cols = columns(db, table)?;
        let id = &change["item"].as_str().ok_or(BAD)?;
        let current = rows(
            db,
            &format!("SELECT * FROM music_{table} WHERE owner=? AND id=?"),
            [user, *id],
        )?;
        let expected: Value = serde_json::from_str(change["after"].as_str().unwrap_or("null"))?;
        require(current.first().unwrap_or(&Value::Null) == &expected, STALE)?;
        if let Some(before) = change["before"].as_str() {
            let values = cols
                .iter()
                .map(|s| format!("json_extract(?1,'$.{s}')"))
                .collect::<Vec<_>>()
                .join(",");
            let names = cols.join(",");
            crate::workspace::write_queue::execute(&db,&format!("INSERT INTO music_{table}({names}) VALUES({values}) ON CONFLICT(id) DO UPDATE SET ({names})=({values})"),[before])?;
        } else {
            crate::workspace::write_queue::execute(&db,
                &format!("DELETE FROM music_{table} WHERE owner=? AND id=?"),
                [user, *id],
            )?;
        }
    }
    crate::workspace::write_queue::execute(&db,"UPDATE music_history SET undone=1 WHERE seq=?", [target])?;
    Ok(())
}
fn text<'a>(p: &'a Value, k: &str) -> &'a str {
    p[k].as_str().unwrap_or("").trim()
}
fn needed<'a>(p: &'a Value, k: &str) -> Result<&'a str> {
    let v = text(p, k);
    require(!v.is_empty() && v.len() <= 1024, BAD)?;
    Ok(v)
}
fn num(p: &Value, k: &str) -> Result<i64> {
    let n = p[k]
        .as_i64()
        .or_else(|| text(p, k).parse().ok())
        .ok_or(BAD)?;
    require((0..=9999).contains(&n), BAD)?;
    Ok(n)
}
fn version(db: &Connection, user: &str) -> Result<i64> {
    Ok(db.query_row(
        "SELECT coalesce(max(seq),0) FROM music_history WHERE owner=?",
        [user],
        |r| r.get(0),
    )?)
}
fn browse(db: &Connection, user: &str, p: &Value) -> Result<Value> {
    let section = text(p, "section");
    let sql = match section {
        "albums" => {
            "SELECT a.*,(SELECT release FROM music_discogs_releases WHERE id=a.id AND owner=a.owner) AS discogs_release,
              EXISTS(SELECT 1 FROM music_songs s WHERE s.album=a.id AND s.owner=a.owner AND s.trashed=0) AS active,
              EXISTS(SELECT 1 FROM music_slots l LEFT JOIN music_songs s ON s.id=l.song WHERE l.album=a.id AND l.owner=a.owner AND (l.song IS NULL OR s.trashed=1)) AS missing,
              EXISTS(SELECT 1 FROM music_songs s WHERE s.album=a.id AND s.owner=a.owner AND s.trashed=0 AND NOT EXISTS(SELECT 1 FROM music_analysis WHERE audio=s.audio)) AS unscanned
              FROM music_albums a WHERE owner=?1 ORDER BY artist COLLATE NOCASE,title COLLATE NOCASE,id"
        }
        "album-detail" => "SELECT a.*,(SELECT release FROM music_discogs_releases WHERE id=a.id AND owner=a.owner) AS discogs_release FROM music_albums a WHERE owner=?1 AND id=?3",
        "album-songs" => "SELECT s.*,a.file,a.revision,a.name,a.codec,a.duration,a.bitrate,a.channels,a.digest,json_extract(a.tags,'$.embedded') AS embedded,coalesce((SELECT json_group_array(name) FROM (SELECT name FROM music_tags WHERE song=s.id AND owner=s.owner ORDER BY tag)),'[]') AS track_tags,EXISTS(SELECT 1 FROM music_analysis WHERE audio=a.id) AS scanned FROM music_songs s JOIN music_audio a ON a.id=s.audio WHERE s.owner=?1 AND s.album=?3 ORDER BY s.disc,s.position,s.title,s.id",
        "album-slots" => "SELECT s.*,(SELECT artist FROM music_discogs_track_credits WHERE id=s.id AND owner=s.owner) AS artist FROM music_slots s WHERE owner=?1 AND album=?3 ORDER BY disc,position",
        "queue-tracks" => "SELECT s.*,a.file,a.revision,a.name,a.codec,a.duration,a.bitrate,a.channels,a.digest,json_extract(a.tags,'$.embedded') AS embedded,coalesce((SELECT json_group_array(name) FROM (SELECT name FROM music_tags WHERE song=s.id AND owner=s.owner ORDER BY tag)),'[]') AS track_tags,EXISTS(SELECT 1 FROM music_analysis WHERE audio=a.id) AS scanned FROM music_songs s JOIN music_audio a ON a.id=s.audio WHERE s.owner=?1 AND s.id IN (SELECT value FROM json_each(?3)) ORDER BY s.id",
        "songs" => {
            "SELECT s.*,a.file,a.revision,a.name,a.codec,a.duration,a.bitrate,a.channels,a.digest,json_extract(a.tags,'$.embedded') AS embedded,coalesce((SELECT json_group_array(name) FROM (SELECT name FROM music_tags WHERE song=s.id AND owner=s.owner ORDER BY tag)),'[]') AS track_tags,EXISTS(SELECT 1 FROM music_analysis WHERE audio=a.id) AS scanned FROM music_songs s JOIN music_audio a ON a.id=s.audio WHERE s.owner=?1 ORDER BY s.album,s.disc,s.position,s.title,s.id"
        }
        "slots" => "SELECT s.*,(SELECT artist FROM music_discogs_track_credits WHERE id=s.id AND owner=s.owner) AS artist FROM music_slots s WHERE owner=?1 ORDER BY album,disc,position",
        "pairs" => "SELECT * FROM music_pairs WHERE owner=?1 ORDER BY rowid DESC",
        "lists" => "SELECT * FROM music_lists WHERE owner=?1 ORDER BY title,id",
        "entries" => "SELECT * FROM music_entries WHERE owner=?1 ORDER BY list,position",
        "credits" => "SELECT * FROM music_credits WHERE owner=?1 AND target=?3 ORDER BY rowid DESC",
        "aliases" => "SELECT * FROM music_aliases WHERE owner=?1 ORDER BY alias",
        "imports" => "SELECT * FROM music_imports WHERE owner=?1 ORDER BY rowid DESC",
        "history" => {
            "SELECT seq,actor,action,at,undone FROM music_history WHERE owner=?1 ORDER BY seq DESC"
        }
        "changes" => {
            "SELECT kind,item,before,after FROM music_delta JOIN music_history USING(seq) WHERE owner=?1 AND seq=?3 ORDER BY n"
        }
        "music-tags" => "SELECT t.tag AS id,min(t.name) AS name,count(*) AS count,max(t.rowid) AS recent FROM music_tags t JOIN music_songs s ON s.id=t.song AND s.owner=t.owner WHERE t.owner=?1 AND s.trashed=0 GROUP BY t.tag ORDER BY t.tag",
        "tag-songs" => "SELECT s.*,a.file,a.revision,a.name,a.codec,a.duration,a.bitrate,a.channels,a.digest,json_extract(a.tags,'$.embedded') AS embedded,coalesce((SELECT json_group_array(name) FROM (SELECT name FROM music_tags WHERE song=s.id AND owner=s.owner ORDER BY tag)),'[]') AS track_tags FROM music_songs s JOIN music_audio a ON a.id=s.audio JOIN music_albums l ON l.id=s.album WHERE s.owner=?1 AND s.trashed=0 AND EXISTS(SELECT 1 FROM music_tags t JOIN json_each(?3) wanted ON t.tag=wanted.value OR substr(t.tag,1,length(wanted.value)+1)=wanted.value||'/' WHERE t.song=s.id AND t.owner=s.owner) ORDER BY l.artist COLLATE NOCASE,l.title COLLATE NOCASE,s.disc,s.position,s.title,s.id",
        "tags" => "SELECT tags FROM music_audio WHERE owner=?1 AND id=?3",
        _ => return Err(BAD.into()),
    };
    let offset = p["offset"].as_i64().unwrap_or(0);
    // Album metadata is lightweight. Clients can request the complete album
    // list in one bounded-by-library response while track browsing stays paged.
    let limit = if section == "albums" && p["all"] == true {
        -1
    } else {
        p["limit"].as_i64().unwrap_or(100).clamp(1, 1000)
    };
    let query = format!("{sql} LIMIT {limit} OFFSET ?2");
    let items = if sql.contains("?3") {
        rows(db, &query, params![user, offset, text(p, "id")])?
    } else {
        rows(db, &query, params![user, offset])?
    };
    Ok(json!({"version":version(db,user)?,"items":items,"limit":limit}))
}
impl Catalog {
    pub fn embedded_cover(&self, actor: &Actor, personal: bool, audio: &str) -> Result<Vec<u8>> {
        require(self.music_enabled()?, FileError::Forbidden)?;
        let owner = if personal { &actor.user } else { FAMILY };
        let (file,revision,user):(String,i64,String)=self.db()?.query_row(
            "SELECT a.file,a.revision,e.owner FROM music_audio a JOIN file_entries e ON e.id=a.file
             WHERE a.owner=? AND a.id=? AND json_extract(a.tags,'$.embedded')=1",
            [owner,audio],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?.ok_or(FileError::Missing)?;
        let (handle, _, _, _, _) =
            self.content(&Actor { user, admin: false }, &file, revision as u64)?;
        analysis::cover(handle)
    }
    pub fn family_source(&self, file: &str, revision: u64) -> Result<Actor> {
        let db = self.db()?;
        let user=db.query_row("SELECT owner FROM file_entries WHERE id=?1 AND EXISTS(SELECT 1 FROM apps WHERE app='music' AND status=1) AND
 (EXISTS(SELECT 1 FROM music_audio WHERE owner=?2 AND file=?1 AND revision=?3)
 OR EXISTS(SELECT 1 FROM music_albums WHERE owner=?2 AND cover=?1 AND cover_version=?3))",params![file,FAMILY,revision as i64],|r|r.get(0)).optional()?.ok_or(FileError::Missing)?;
        Ok(Actor { user, admin: false })
    }
    pub fn music(
        &self,
        actor: &Actor,
        personal: bool,
        p: Value,
        authorized: impl Fn() -> bool,
    ) -> Result<Value> {
        let _operation = crate::workspace::write_queue::operation(match p["action"].as_str() {
            Some("edit") => "Music · Edit track metadata",
            Some("album" | "album-edit" | "edit-album") => "Music · Edit album metadata",
            Some("batch") => "Music · Edit tracks",
            Some("import") => "Music · Import track",
            Some("move") => "Music · Move track",
            Some("merge-albums") => "Music · Merge albums",
            Some("fill") => "Music · Match track to official release",
            Some("discogs-release") => "Music · Save official Discogs release",
            Some("trash") => "Music · Move track to Trash",
            Some("restore") => "Music · Restore track from Trash",
            Some("playlist") => "Music · Save playlist",
            Some("organizer-album") => "Music · Queue album metadata consolidation",
            Some("tag-track" | "tag-album") => "Music · Edit tags",
            Some("cover" | "cover-url" | "cover-musicbrainz") => "Music · Save artwork",
            Some("undo") => "Music · Undo edit",
            _ => "Music · Library operation",
        });
        let user = if personal {
            actor.user.as_str()
        } else {
            FAMILY
        };
        let mut conn = self.db()?;
        require(
            conn.query_row("SELECT status FROM apps WHERE app='music'", [], |r| {
                r.get(0)
            })
            .optional()?
            .unwrap_or(false),
            FileError::Forbidden,
        )?;
        if !installed(&conn)? {
            let tx = crate::workspace::write_queue::transaction(&conn)?;
            tx.execute_batch(SCHEMA)?;
            tx.commit()?;
        }
        require(
            conn.query_row("SELECT version FROM music_schema", [], |r| {
                r.get::<_, i64>(0)
            })? == 1,
            FileError::Conflict("Unsupported Music schema."),
        )?;
        let action = needed(&p, "action")?;
        require(!matches!(action,"scan"|"release"|"trashAlbum"),BAD)?;
        discogs::ensure_schema(&conn)?;
        tags::ensure_schema(&conn)?;
        if matches!(
            action,
            "discogs-settings" | "discogs-configure" | "discogs-search" | "discogs-preview"
        ) {
            return discogs::action(&conn, actor, user, &p, &authorized);
        }
        if action == "musicbrainz-artwork-search" {
            return artwork::search(&conn,user,&p,&authorized);
        }
        if matches!(action,"cover-url"|"cover-musicbrainz") {
            let file=artwork::store(self,&conn,actor,personal,user,&p,&authorized)?;
            drop(conn);
            let mut receipt=self.music(actor,personal,json!({"action":"cover","id":p["id"],"file":file,"revision":1,"operation":p["operation"],"version":p["version"]}),authorized)?;
            receipt["cover"]=json!(file);receipt["cover_version"]=json!(1);return Ok(receipt);
        }
        if action.starts_with("organizer-") {
            return self.music_organizer_action(actor, personal, &p, authorized);
        }
        if action == "browse" {
            let tx = conn.transaction()?;
            return browse(&tx, user, &p);
        }
        if action == "upload" {
            if personal {
                let folder = self.folder.to_lowercase();
                require(
                    !Path::new(&folder).starts_with(family::ROOT.to_lowercase()),
                    FileError::Conflict(
                        "Choose a private Files folder outside Shared/Family before uploading.",
                    ),
                )?;
            }
            let request: Begin = serde_json::from_value(p["begin"].clone()).map_err(|_| BAD)?;
            require(request.target.is_empty(), BAD)?;
            return Ok(json!(self.begin_in(actor, &request, false, !personal)?));
        }
        let intent = p.to_string();
        let op = needed(&p, "operation")?;
        let replay = |db: &Connection| -> Result<Option<Value>> {
            if let Some((request, receipt)) = db
                .query_row(
                    "SELECT request,receipt FROM music_history WHERE owner=? AND operation=?",
                    [user, op],
                    |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
                )
                .optional()?
            {
                require(request == intent, STALE)?;
                return Ok(Some(serde_json::from_str(&receipt)?));
            }
            Ok(None)
        };
        if let Some(result) = replay(&conn)? {
            return Ok(result);
        }
        let source = if matches!(action, "import" | "cover") {
            let file = needed(&p, "file")?;
            let rev = p["revision"].as_u64().ok_or(BAD)?;
            require(rev>0&&conn.query_row("SELECT EXISTS(SELECT 1 FROM file_entries WHERE id=? AND owner=? AND archived=0)",[file,actor.user.as_str()],|r|r.get(0))?,FileError::Missing)?;
            let (handle, blob, name, _, _) = self.content(actor, file, rev)?;
            let tags = if action == "import" {
                probe(handle, &name)?
            } else {
                require(
                    matches!(extension(&name).as_str(), "jpg" | "jpeg" | "png" | "webp"),
                    BAD,
                )?;
                Value::Null
            };
            Some((file, rev, blob.sha256, name, tags))
        } else {
            None
        };
        require(authorized(), FileError::Forbidden)?;
        let db = crate::workspace::write_queue::transaction(&conn)?;
        if let Some(result) = replay(&db)? {
            return Ok(result);
        }
        let previous = version(&db, user)?;
        require(
            action == "import" || previous > 0 && p["version"].as_i64() == Some(previous),
            STALE,
        )?;
        crate::workspace::write_queue::execute(&db,
            "INSERT INTO music_history(owner,actor,operation,action,request,receipt) VALUES(?,?,?,?,?,'')",
            params![user, actor.user,op, action, intent],
        )?;
        let seq = db.last_insert_rowid();
        journal(&db, seq)?;
        let mut receipt = json!({"version":seq});
        if action == "undo" {
            undo(&db, user, p["seq"].as_i64().ok_or(BAD)?, seq)?
        } else if let Some((file, rev, digest, name, tags)) = source {
            if action == "cover" {
                require(
                    crate::workspace::write_queue::execute(&db,
                        "UPDATE music_albums SET cover=?,cover_version=? WHERE owner=? AND id=?",
                        params![file, rev as i64, user, needed(&p, "id")?],
                    )? == 1,
                    BAD,
                )?;
            } else {
                let existing: Option<String> = db
                    .query_row(
                        "SELECT id FROM music_audio WHERE owner=?1 AND digest=?2 UNION SELECT a.id FROM music_imports i JOIN music_audio a ON a.id=i.audio AND a.owner=i.owner WHERE i.owner=?1 AND i.digest=?2 LIMIT 1",
                        [user, &digest],
                        |r| r.get(0),
                    )
                    .optional()?;
                let outcome = if existing.is_some() {
                    "duplicate"
                } else if tags.is_null() {
                    "error"
                } else {
                    "added"
                };
                let mut audio = existing;
                if outcome == "added" {
                    let id = core::token()?;
                    let stream = &tags["streams"][0];
                    let format = &tags["format"];
                    crate::workspace::write_queue::execute(&db,
                        "INSERT INTO music_audio VALUES(?,?,?,?,?,?,?,?,?,?,?)",
                        params![
                            id,
                            user,
                            file,
                            rev as i64,
                            digest,
                            name,
                            text(stream, "codec_name"),
                            text(format, "duration").parse::<f64>().ok(),
                            text(format, "bit_rate").parse::<i64>().ok(),
                            stream["channels"].as_i64(),
                            tags.to_string()
                        ],
                    )?;
                    receipt["song"] = json!(add_song(&db, user, &id, &name, &tags, &p)?);
                    audio = Some(id);
                }
                crate::workspace::write_queue::execute(&db,"INSERT INTO music_imports(id,owner,batch,name,digest,audio,result) VALUES(?,?,?,?,?,?,?)",params![core::token()?,user,text(&p,"batch"),name,digest,audio,outcome])?;
                receipt["result"] = json!(outcome);
            }
        } else if action == "merge-albums" {
            receipt["replacedSongs"] = json!(merge_albums(&db, user, &p)?);
        } else {
            let changes = if action == "batch" {
                p["changes"].as_array().ok_or(BAD)?.as_slice()
            } else {
                std::slice::from_ref(&p)
            };
            require(!changes.is_empty() && changes.len() <= 500, BAD)?;
            for change in changes {
                require(!matches!(text(change,"action"),"release"|"trashAlbum"|"scan"),BAD)?;
                apply(&db, user, change)?;
            }
            if action == "move" {
                let album: String = db.query_row("SELECT album FROM music_songs WHERE owner=? AND id=?",[user,needed(&p,"id")?],|r|r.get(0))?;
                receipt["album"]=json!(album);
            }
        }
        crate::workspace::write_queue::execute(&db,
            "UPDATE music_history SET receipt=? WHERE seq=?",
            params![receipt.to_string(), seq],
        )?;
        db.commit()?;
        Ok(receipt)
    }
}
fn extension(name: &str) -> String {
    name.rsplit('.').next().unwrap_or("").to_ascii_lowercase()
}

// Restrict optional media probing to a single inherited descriptor. Never pass
// paths or allow playlist/network protocols. Limit output, runtime and formats.
pub(super) fn drive_metadata(handle: File)->Result<Value>{analysis::metadata(handle)}
fn probe(handle: File, name: &str) -> Result<Value> {
    require(
        matches!(
            extension(name).as_str(),
            "mp3"
                | "m4a"
                | "flac"
                | "ogg"
                | "opus"
                | "wav"
                | "aif"
                | "aiff"
                | "aac"
                | "alac"
                | "wma"
                | "ape"
                | "wv"
                | "webm"
        ),
        BAD,
    )?;
    analysis::metadata(handle)
}
fn canonical(db: &Connection, u: &str, name: &str) -> Result<String> {
    Ok(db
        .query_row(
            "SELECT artist FROM music_aliases WHERE owner=? AND alias=?",
            [u, name],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or_else(|| name.into()))
}
fn album(
    db: &Connection,
    u: &str,
    p: &Value,
    title: &str,
    artist: &str,
    year: &str,
) -> Result<String> {
    if let Some(id) = p["album"].as_str().filter(|s| !s.is_empty()) {
        require(
            db.query_row(
                "SELECT EXISTS(SELECT 1 FROM music_albums WHERE id=? AND owner=?)",
                [id, u],
                |r| r.get(0),
            )?,
            BAD,
        )?;
        return Ok(id.into());
    }
    let artist = canonical(db, u, artist)?;
    if p["new"]!=true && let Some(id)=db.query_row("SELECT id FROM music_albums WHERE owner=? AND title=? AND artist=? AND edition='' AND NOT EXISTS(SELECT 1 FROM music_discogs_releases WHERE id=music_albums.id AND owner=music_albums.owner) ORDER BY rowid LIMIT 1",[u,title,&artist],|r|r.get(0)).optional()?{return Ok(id)}
    let id = core::token()?;
    crate::workspace::write_queue::execute(&db,
        "INSERT INTO music_albums(id,owner,title,artist,year) VALUES(?,?,?,?,?)",
        [&id, u, title, &artist, year],
    )?;
    Ok(id)
}
fn add_song(
    db: &Connection,
    u: &str,
    audio: &str,
    name: &str,
    tags: &Value,
    p: &Value,
) -> Result<String> {
    let field = |key: &str, default: &str| {
        let v = [p, &tags["format"]["tags"], &tags["streams"][0]["tags"]]
            .into_iter()
            .find_map(|o| {
                o.as_object()?
                    .iter()
                    .find(|(k, v)| {
                        k.eq_ignore_ascii_case(key)
                            && v.as_str().is_some_and(|s| !s.trim().is_empty())
                    })
                    .and_then(|(_, v)| v.as_str())
            })
            .unwrap_or(default);
        v.trim().chars().take(250).collect::<String>()
    };
    let index = |key, default| {
        field(key, "")
            .split('/')
            .next()
            .and_then(|v| v.parse::<u16>().ok())
            .filter(|n| *n <= 9999)
            .unwrap_or(default)
    };
    let title = field("title", name.rsplit_once('.').map_or(name, |a| a.0));
    let artist = canonical(db, u, &field("artist", "Unknown artist"))?;
    let mut info = p.clone();
    info["album"] = p["destination"].clone();
    // A confirmed edition is eligible only for a unique, unfilled position
    // corroborated by both the release credits and the song title.
    let album_title = field("album", "Unknown album");
    let credits = canonical(db, u, &field("album_artist", &artist))?;
    let disc = index("disc", 1).max(1);
    let position = index("track", 0);
    let recording = field("recording", &field("musicbrainz_trackid", ""));
    let slots=rows(db,"SELECT s.id,s.album FROM music_slots s JOIN music_albums a ON a.id=s.album
      WHERE a.owner=?1 AND a.homemade=0 AND (a.edition<>'' OR EXISTS(SELECT 1 FROM music_discogs_releases WHERE id=a.id AND owner=a.owner)) AND s.song IS NULL AND a.title=?2 COLLATE NOCASE AND a.artist=?3 COLLATE NOCASE
      AND s.disc=?4 AND s.position=?5 AND s.title=?6 COLLATE NOCASE AND (s.recording='' OR ?7='' OR s.recording=?7)
      AND (?8='' OR s.album=?8) LIMIT 2",params![u,album_title,credits,disc,position,title,recording,text(p,"destination")])?;
    if slots.len() == 1 && p["new"] != true {
        info["album"] = slots[0]["album"].clone();
    }
    let album = album(db, u, &info, &album_title, &credits, &field("date", ""))?;
    let id = core::token()?;
    crate::workspace::write_queue::execute(&db,"INSERT INTO music_songs(id,owner,audio,album,title,artist,disc,position,genre,recording) VALUES(?,?,?,?,?,?,?,?,?,?)",params![id,u,audio,album,title,artist,disc,position,field("genre",""),recording])?;
    if slots.len() == 1 && p["new"] != true {
        crate::workspace::write_queue::execute(&db,
            "UPDATE music_slots SET song=? WHERE id=? AND owner=?",
            [&id, needed(&slots[0], "id")?, u],
        )?;
    }
    candidates(db, u, &id)?;
    Ok(id)
}
fn candidates(db: &Connection, u: &str, id: &str) -> Result<()> {
    crate::workspace::write_queue::execute(&db,"INSERT INTO music_pairs(id,owner,lhs,rhs,evidence)
 SELECT lower(hex(randomblob(16))),s.owner,min(s.id,t.id),max(s.id,t.id),
 CASE WHEN s.recording<>'' AND s.recording=t.recording THEN 'recording' ELSE 'title and artist' END
 FROM music_songs s JOIN music_songs t ON t.owner=s.owner AND t.audio<>s.audio
 WHERE s.owner=? AND s.id=? AND t.trashed=0 AND s.trashed=0
 AND ((s.recording<>'' AND s.recording=t.recording) OR (s.title=t.title COLLATE NOCASE AND s.artist=t.artist COLLATE NOCASE AND s.artist<>'Unknown artist'))
 ON CONFLICT(lhs,rhs) DO NOTHING",[u,id])?;
    Ok(())
}
fn save_discogs_credits(
    db: &Connection,
    user: &str,
    album: &str,
    slots: &[Value],
    p: &Value,
) -> Result<()> {
    for slot in slots {
        let artist = text(slot, "artist");
        require(artist.len() <= 1024, BAD)?;
        crate::workspace::write_queue::execute(&db,"INSERT INTO music_discogs_track_credits(id,owner,artist) SELECT id,owner,?1 FROM music_slots WHERE owner=?2 AND album=?3 AND disc=?4 AND position=?5 AND title=?6 COLLATE NOCASE ON CONFLICT(id) DO UPDATE SET artist=excluded.artist",params![artist,user,album,num(slot,"disc")?,num(slot,"position")?,needed(slot,"title")?])?;
    }
    for key in ["title", "artist", "date"] {
        require(text(p, key).len() <= 1024, BAD)?;
    }
    crate::workspace::write_queue::execute(&db,"UPDATE music_albums SET title=coalesce(nullif(?,''),title),artist=coalesce(nullif(?,''),artist),year=coalesce(nullif(?,''),year) WHERE owner=? AND id=?",params![text(p,"title"),text(p,"artist"),text(p,"date"),user,album])?;
    Ok(())
}
// Runs inside the same journaled transaction as other Music edits. The
// destination's album and official release remain authoritative.
fn merge_albums(
    db: &Connection,
    user: &str,
    p: &Value,
) -> Result<std::collections::HashMap<String, String>> {
    let source = needed(p, "id")?;
    let destination = needed(p, "album")?;
    require(source != destination, BAD)?;
    require(
        db.query_row(
            "SELECT count(*) FROM music_albums WHERE owner=? AND id IN (?,?)",
            [user, source, destination],
            |r| r.get::<_, i64>(0),
        )? == 2,
        BAD,
    )?;

    // Remove the source release's slots before moving its songs. The history
    // journal records their previous contents so Undo restores both albums.
    db.execute("DELETE FROM music_discogs_track_credits WHERE owner=?1 AND id IN (SELECT id FROM music_slots WHERE owner=?1 AND album=?2)", [user, source])?;
    db.execute(
        "DELETE FROM music_slots WHERE owner=? AND album=?",
        [user, source],
    )?;
    db.execute(
        "DELETE FROM music_discogs_releases WHERE owner=? AND id=?",
        [user, source],
    )?;

    // The same audio can be placed in several albums. Consolidate those
    // catalog references, keeping the destination track and its metadata.
    let overlaps = rows(
        db,
        "SELECT s.id AS source,t.id AS destination,s.trashed FROM music_songs s JOIN music_songs t ON t.audio=s.audio AND t.owner=s.owner WHERE s.owner=? AND s.album=? AND t.album=?",
        [user, source, destination],
    )?;
    let mut replaced = std::collections::HashMap::new();
    for overlap in overlaps {
        let from = needed(&overlap, "source")?;
        let to = needed(&overlap, "destination")?;
        if overlap["trashed"] == 0 {
            db.execute(
                "UPDATE music_songs SET trashed=0 WHERE owner=? AND id=? AND trashed<>0",
                [user, to],
            )?;
        }
        db.execute(
            "UPDATE music_entries SET song=? WHERE owner=? AND song=?",
            [to, user, from],
        )?;
        db.execute(
            "UPDATE music_credits SET source=? WHERE owner=? AND source=?",
            [to, user, from],
        )?;
        db.execute(
            "UPDATE music_credits SET target=? WHERE owner=? AND target=?",
            [to, user, from],
        )?;
        // In a valid catalog any linked source slot was removed above. Clear
        // any remaining legacy reference before removing the overlapping song.
        db.execute(
            "UPDATE music_slots SET song=NULL WHERE owner=? AND song=?",
            [user, from],
        )?;
        let pairs = rows(
            db,
            "SELECT id,lhs,rhs,preferred FROM music_pairs WHERE owner=?1 AND (lhs=?2 OR rhs=?2)",
            [user, from],
        )?;
        for pair in pairs {
            let id = needed(&pair, "id")?;
            let replace = |track| if track == from { to } else { track };
            let left = replace(needed(&pair, "lhs")?);
            let right = replace(needed(&pair, "rhs")?);
            let (left, right) = (left.min(right), left.max(right));
            let exists: bool = db.query_row("SELECT EXISTS(SELECT 1 FROM music_pairs WHERE owner=? AND lhs=? AND rhs=? AND id<>?)", [user,left,right,id], |r|r.get(0))?;
            if left == right || exists {
                db.execute("DELETE FROM music_pairs WHERE owner=? AND id=?", [user, id])?;
            } else {
                db.execute(
                    "UPDATE music_pairs SET lhs=?,rhs=?,preferred=? WHERE owner=? AND id=?",
                    params![
                        left,
                        right,
                        pair["preferred"].as_str().map(replace),
                        user,
                        id
                    ],
                )?;
            }
        }
        db.execute("UPDATE OR IGNORE music_tags SET song=? WHERE owner=? AND song=?", [to,user,from])?;
        db.execute("DELETE FROM music_tags WHERE owner=? AND song=?",[user,from])?;
        db.execute(
            "DELETE FROM music_songs WHERE owner=? AND id=?",
            [user, from],
        )?;
        replaced.insert(from.to_string(), to.to_string());
    }
    db.execute(
        "UPDATE music_songs SET album=? WHERE owner=? AND album=?",
        [destination, user, source],
    )?;
    db.execute(
        "DELETE FROM music_albums WHERE owner=? AND id=?",
        [user, source],
    )?;

    // Fill an unoccupied official position only when a single unlinked song
    // corroborates the title, track/disc number and compatible recording ID.
    db.execute("UPDATE music_slots AS slot SET song=(SELECT s.id FROM music_songs s
        WHERE s.owner=slot.owner AND s.album=slot.album AND s.trashed=0 AND s.disc=slot.disc AND s.position=slot.position
        AND s.title=slot.title COLLATE NOCASE AND (s.recording='' OR slot.recording='' OR s.recording=slot.recording)
        AND NOT EXISTS(SELECT 1 FROM music_slots linked WHERE linked.song=s.id))
        WHERE slot.owner=?1 AND slot.album=?2 AND slot.song IS NULL AND 1=(SELECT count(*) FROM music_songs s
        WHERE s.owner=slot.owner AND s.album=slot.album AND s.trashed=0 AND s.disc=slot.disc AND s.position=slot.position
        AND s.title=slot.title COLLATE NOCASE AND (s.recording='' OR slot.recording='' OR s.recording=slot.recording)
        AND NOT EXISTS(SELECT 1 FROM music_slots linked WHERE linked.song=s.id))", [user, destination])?;
    Ok(replaced)
}

fn apply(db: &Connection, u: &str, p: &Value) -> Result<()> {
    let id = text(p, "id");
    let action = needed(p, "action")?;
    let changed = match action {
        "tag-track" | "tag-album" => {tags::edit(db,u,p,action=="tag-album")?;1}
        "edit" => {
            let disc = num(p, "disc")?;
            let pos = num(p, "position")?;
            require(disc > 0, BAD)?;
            crate::workspace::write_queue::execute(&db,"UPDATE music_slots SET song=NULL WHERE owner=? AND song=? AND (disc<>? OR position<>?)",params![u,id,disc,pos])?;
            let n=crate::workspace::write_queue::execute(&db,"UPDATE music_songs SET title=?,artist=?,disc=?,position=?,genre=?,recording=? WHERE owner=? AND id=?",params![needed(p,"title")?,needed(p,"artist")?,disc,pos,text(p,"genre"),text(p,"recording"),u,id])?;
            candidates(db, u, id)?;
            n
        }
        "fill" => {
            let slot = needed(p, "slot")?;
            let (dest,disc,pos):(String,i64,i64)=db.query_row("SELECT album,disc,position FROM music_slots WHERE id=? AND owner=? AND (song IS NULL OR EXISTS(SELECT 1 FROM music_songs WHERE id=music_slots.song AND trashed=1))",[slot,u],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?.ok_or(STALE)?;
            let source: String = db
                .query_row(
                    "SELECT album FROM music_songs WHERE id=? AND owner=? AND trashed=0",
                    [id, u],
                    |r| r.get(0),
                )
                .optional()?
                .ok_or(BAD)?;
            let target = if dest == source {
                id.to_string()
            } else {
                apply(db, u, &json!({"action":"place","album":dest,"id":id}))?;
                db.query_row("SELECT t.id FROM music_songs t JOIN music_songs s ON t.audio=s.audio WHERE s.id=? AND t.album=? AND t.trashed=0",[id,&dest],|r|r.get(0)).optional()?.ok_or(STALE)?
            };
            require(
                !db.query_row(
                    "SELECT EXISTS(SELECT 1 FROM music_slots WHERE song=?)",
                    [&target],
                    |r| r.get::<_, bool>(0),
                )?,
                STALE,
            )?;
            let official:Option<(String,Option<String>)>=db.query_row("SELECT s.title,c.artist FROM music_slots s JOIN music_discogs_releases r ON r.id=s.album AND r.owner=s.owner LEFT JOIN music_discogs_track_credits c ON c.id=s.id WHERE s.id=? AND s.owner=?",[slot,u],|r|Ok((r.get(0)?,r.get(1)?))).optional()?;
            if let Some((title,artist))=official {
                crate::workspace::write_queue::execute(&db,"UPDATE music_songs SET disc=?,position=?,title=?,artist=coalesce(nullif(?,''),artist) WHERE id=? AND owner=?",params![disc,pos,title,artist,target,u])?;
                candidates(db,u,&target)?;
            } else {
                crate::workspace::write_queue::execute(&db,"UPDATE music_songs SET disc=?,position=? WHERE id=? AND owner=?",params![disc,pos,target,u])?;
            }
            crate::workspace::write_queue::execute(&db,
                "UPDATE music_slots SET song=? WHERE owner=? AND id=?",
                [&target, u, slot],
            )?
        }
        "move" | "place" => {
            let dest = album(db, u, p, text(p, "title"), text(p, "artist"), "")?;
            require(
                !text(p, "album").is_empty() || !text(p, "title").is_empty(),
                BAD,
            )?;
            if action == "place" {
                crate::workspace::write_queue::execute(&db,"INSERT INTO music_songs SELECT ?,owner,audio,?,title,artist,disc,position,genre,recording,0 FROM music_songs WHERE owner=? AND id=? AND trashed=0 ON CONFLICT(album,audio) DO NOTHING",[&core::token()?,&dest,u,id])?;
                require(db.query_row("SELECT EXISTS(SELECT 1 FROM music_songs WHERE owner=? AND id=? AND trashed=0)",[u,id],|r|r.get(0))?,BAD)?;
                1
            } else {
                crate::workspace::write_queue::execute(&db,
                    "UPDATE music_slots SET song=NULL WHERE owner=? AND song=?",
                    [u, id],
                )?;
                crate::workspace::write_queue::execute(&db,
                    "UPDATE music_songs SET album=? WHERE owner=? AND id=?",
                    [&dest, u, id],
                )?
            }
        }
        "trash" | "restore" => crate::workspace::write_queue::execute(&db,
            "UPDATE music_songs SET trashed=? WHERE owner=? AND id=?",
            params![action == "trash", u, id],
        )?,
        "trashAlbum" => crate::workspace::write_queue::execute(&db,
            "UPDATE music_songs SET trashed=1 WHERE owner=? AND album=? AND trashed=0",
            [u, id],
        )?,
        "album" => crate::workspace::write_queue::execute(&db,
            "UPDATE music_albums SET title=?1,artist=?2,year=?3,edition=coalesce(?4,edition),homemade=CASE WHEN coalesce(?4,'')<>'' THEN 0 ELSE homemade END WHERE owner=?5 AND id=?6",
            params![needed(p, "title")?,needed(p, "artist")?,text(p, "year"),p["edition"].as_str(),u,id],
        )?,
        "discogs-release" => {
            let release=p["release"].as_i64().filter(|&n|n>0).ok_or(BAD)?;
            let edition:String=db.query_row("SELECT edition FROM music_albums WHERE owner=? AND id=?",[u,id],|r|r.get(0)).optional()?.ok_or(BAD)?;
            let mut slots=p["slots"].as_array().filter(|slots|!slots.is_empty()&&slots.len()<=1000).ok_or(BAD)?.clone();
            discogs::match_slots(db,u,id,&mut slots)?;
            apply(db,u,&json!({"action":"release","id":id,"edition":edition,"slots":slots}))?;
            crate::workspace::write_queue::execute(&db,"INSERT INTO music_discogs_releases VALUES(?,?,?) ON CONFLICT(id) DO UPDATE SET release=excluded.release",params![id,u,release])?;
            save_discogs_credits(db,u,id,&slots,p)?;
            for slot in &slots {
                if let Some(song)=slot["song"].as_str() {
                    crate::workspace::write_queue::execute(&db,"UPDATE music_songs SET title=?,artist=coalesce(nullif(?,''),artist) WHERE id=? AND owner=?",params![needed(slot,"title")?,text(slot,"artist"),song,u])?;
                    candidates(db,u,song)?;
                }
            }
            1
        }
        "discogs-credits" => {
            let release=p["release"].as_i64().filter(|&n|n>0).ok_or(BAD)?;
            require(db.query_row("SELECT EXISTS(SELECT 1 FROM music_discogs_releases WHERE id=? AND owner=? AND release=?)",params![id,u,release],|r|r.get(0))?,STALE)?;
            let slots=p["slots"].as_array().filter(|s|s.len()<=1000).ok_or(BAD)?;
            save_discogs_credits(db,u,id,slots,p)?;
            1
        }
        "release" => {
            let home = p["homemade"] == true;
            let slots = p["slots"].as_array().ok_or(BAD)?;
            require(
                slots.len() <= 1000 && (!home || slots.is_empty() && text(p, "edition").is_empty()),
                BAD,
            )?;
            crate::workspace::write_queue::execute(&db,"DELETE FROM music_discogs_track_credits WHERE owner=?1 AND id IN (SELECT id FROM music_slots WHERE owner=?1 AND album=?2)",[u,id])?;
            crate::workspace::write_queue::execute(&db,"DELETE FROM music_discogs_releases WHERE owner=? AND id=?",[u,id])?;
            crate::workspace::write_queue::execute(&db,"DELETE FROM music_slots WHERE owner=? AND album=?", [u, id])?;
            for slot in slots {
                let disc = num(slot, "disc")?;
                let position = num(slot, "position")?;
                require(disc > 0 && position > 0, BAD)?;
                let song = slot["song"].as_str().filter(|s| !s.is_empty());
                if let Some(song) = song {
                    require(crate::workspace::write_queue::execute(&db,"UPDATE music_songs SET disc=?,position=? WHERE owner=? AND album=? AND id=? AND trashed=0",params![disc,position,u,id,song])?==1,BAD)?;
                }
                crate::workspace::write_queue::execute(&db,
                    "INSERT INTO music_slots VALUES(?,?,?,?,?,?,?,?)",
                    params![
                        core::token()?,
                        u,
                        id,
                        disc,
                        position,
                        needed(slot, "title")?,
                        text(slot, "recording"),
                        song
                    ],
                )?;
            }
            crate::workspace::write_queue::execute(&db,
                "UPDATE music_albums SET edition=?,homemade=? WHERE owner=? AND id=?",
                params![text(p, "edition"), home, u, id],
            )?
        }
        "merge" => {
            let from = needed(p, "from")?;
            let to = canonical(db, u, needed(p, "artist")?)?;
            require(from != to, BAD)?;
            let n = crate::workspace::write_queue::execute(&db,
                "UPDATE music_songs SET artist=? WHERE owner=? AND artist=? COLLATE NOCASE",
                [&to, u, from],
            )? + crate::workspace::write_queue::execute(&db,
                "UPDATE music_albums SET artist=? WHERE owner=? AND artist=? COLLATE NOCASE",
                [&to, u, from],
            )?;
            crate::workspace::write_queue::execute(&db,
                "UPDATE music_aliases SET artist=? WHERE owner=? AND artist=? COLLATE NOCASE",
                [&to, u, from],
            )?;
            crate::workspace::write_queue::execute(&db,"INSERT INTO music_aliases VALUES(?,?,?,?) ON CONFLICT(owner,alias) DO UPDATE SET artist=excluded.artist",[&core::token()?,u,from,&to])?;
            n
        }
        "pair" => {
            let other = needed(p, "other")?;
            crate::workspace::write_queue::execute(&db,"INSERT INTO music_pairs(id,owner,lhs,rhs,evidence) SELECT ?,a.owner,min(a.id,b.id),max(a.id,b.id),'manual' FROM music_songs a JOIN music_songs b ON b.owner=a.owner AND b.audio<>a.audio WHERE a.owner=? AND a.id=? AND b.id=? AND a.trashed=0 AND b.trashed=0",[&core::token()?,u,id,other])?
        }
        "group" => {
            // Never expand a transitive cluster into permission to discard.
            let selected = p["pairs"].as_array().ok_or(BAD)?;
            require(!selected.is_empty() && selected.len() <= 200, BAD)?;
            for pair in selected {
                let pair = pair.as_str().ok_or(BAD)?;
                require(db.query_row("SELECT EXISTS(SELECT 1 FROM music_pairs WHERE owner=?1 AND id=?2 AND (lhs=?3 OR rhs=?3) AND evidence LIKE 'Local audio · %' AND decision='pending')",[u,pair,id],|r|r.get(0))?,STALE)?;
                apply(
                    db,
                    u,
                    &json!({"action":"decide","id":pair,"decision":"prefer","keep":id}),
                )?;
            }
            1
        }
        "decide" => {
            let decision = needed(p, "decision")?;
            require(matches!(decision, "prefer" | "both" | "different"), BAD)?;
            let (a, b): (String, String) = db
                .query_row(
                    "SELECT lhs,rhs FROM music_pairs WHERE owner=? AND id=? AND decision='pending'",
                    [u, id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?
                .ok_or(STALE)?;
            let preferred = if decision == "prefer" {
                let keep = needed(p, "keep")?;
                require(keep == a || keep == b, BAD)?;
                let drop = if keep == a { &b } else { &a };
                require(db.query_row("SELECT count(*) FROM music_songs WHERE owner=? AND id IN (?,?) AND trashed=0",[u,&a,&b],|r|r.get::<_,i64>(0))?==2,STALE)?;
                if let Some(fields) = p["inherit"].as_array() {
                    require(fields.len() <= 4, BAD)?;
                    for key in fields {
                        let field = key.as_str().ok_or(BAD)?;
                        require(
                            matches!(field, "artist" | "title" | "genre" | "recording"),
                            BAD,
                        )?;
                        let value: String = db.query_row(
                            &format!("SELECT {field} FROM music_songs WHERE id=? AND owner=?"),
                            [drop, u],
                            |r| r.get(0),
                        )?;
                        require(!value.is_empty(), BAD)?;
                        crate::workspace::write_queue::execute(&db,
                            &format!("UPDATE music_songs SET {field}=? WHERE id=? AND owner=?"),
                            [&value, keep, u],
                        )?;
                        crate::workspace::write_queue::execute(&db,"INSERT INTO music_credits(id,owner,source,target,field,value) VALUES(?,?,?,?,?,?)",[&core::token()?,u,drop,keep,field,&value])?;
                    }
                }
                crate::workspace::write_queue::execute(&db,
                    "UPDATE music_songs SET trashed=1 WHERE owner=? AND id=?",
                    [u, drop],
                )?;
                Some(keep)
            } else {
                None
            };
            crate::workspace::write_queue::execute(&db,
                "UPDATE music_pairs SET decision=?,preferred=? WHERE owner=? AND id=?",
                params![decision, preferred, u, id],
            )?
        }
        "playlist" => {
            let list = if id.is_empty() {
                core::token()?
            } else {
                id.into()
            };
            if id.is_empty() {
                crate::workspace::write_queue::execute(&db,
                    "INSERT INTO music_lists VALUES(?,?,?)",
                    [&list, u, needed(p, "title")?],
                )?;
            } else {
                require(
                    crate::workspace::write_queue::execute(&db,
                        "UPDATE music_lists SET title=? WHERE owner=? AND id=?",
                        [needed(p, "title")?, u, id],
                    )? == 1,
                    BAD,
                )?;
            }
            crate::workspace::write_queue::execute(&db,"DELETE FROM music_entries WHERE list=?", [&list])?;
            for (i, song) in p["songs"].as_array().ok_or(BAD)?.iter().enumerate() {
                require(i<5000&&crate::workspace::write_queue::execute(&db,"INSERT INTO music_entries SELECT ?,owner,?,?,id FROM music_songs WHERE owner=? AND id=?",params![core::token()?,list,i as i64,u,song.as_str().ok_or(BAD)?])?==1,BAD)?;
            }
            1
        }
        "deleteList" => {
            crate::workspace::write_queue::execute(&db,
                "DELETE FROM music_entries WHERE owner=? AND list=?",
                [u, id],
            )?;
            crate::workspace::write_queue::execute(&db,"DELETE FROM music_lists WHERE owner=? AND id=?", [u, id])?
        }
        _ => return Err(BAD.into()),
    };
    require(changed > 0, BAD)
}
