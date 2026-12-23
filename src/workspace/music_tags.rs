//! Track-level tags. Album tags are the intersection of active track tags.
use super::*;
use std::collections::BTreeMap;

const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS music_tags(id TEXT PRIMARY KEY,owner TEXT NOT NULL,song TEXT NOT NULL REFERENCES music_songs(id),tag TEXT NOT NULL,name TEXT NOT NULL,UNIQUE(song,tag));
CREATE INDEX IF NOT EXISTS music_tags_owner_tag ON music_tags(owner,tag,song);";

pub(super) fn ensure_schema(db: &Connection) -> Result<()> {
    if !db.table_exists(None, "music_tags")? {
        let _operation = crate::workspace::write_queue::operation("Music · Initialize track tags");
        crate::workspace::write_queue::execute_batch(db, SCHEMA)?;
    }
    Ok(())
}

fn requested(p: &Value) -> Result<BTreeMap<String, String>> {
    let values = p["tags"]
        .as_array()
        .filter(|tags| tags.len() <= 100)
        .ok_or(BAD)?;
    let mut result = BTreeMap::new();
    for value in values {
        let name = value
            .as_str()
            .ok_or(BAD)?
            .split('/')
            .map(str::trim)
            .collect::<Vec<_>>();
        require(
            name.iter().all(|part| {
                !part.is_empty() && !part.contains(',') && !part.chars().any(char::is_control)
            }),
            BAD,
        )?;
        let name = name.join("/");
        require(!name.is_empty() && name.len() <= 180, BAD)?;
        result.insert(name.to_lowercase(), name);
    }
    Ok(result)
}

pub(super) fn edit(db: &Connection, user: &str, p: &Value, album: bool) -> Result<()> {
    let id = needed(p, "id")?;
    let next = requested(p)?;
    if album {
        // Removing an album tag removes only a tag shared by every track.
        // Tracks' individual tags must survive editing the album field.
        let count: i64 = db.query_row(
            "SELECT count(*) FROM music_songs WHERE owner=? AND album=? AND trashed=0",
            [user, id],
            |r| r.get(0),
        )?;
        require(count > 0, BAD)?;
        let common = rows(
            db,
            "SELECT t.tag FROM music_tags t JOIN music_songs s ON s.id=t.song AND s.owner=t.owner WHERE s.owner=? AND s.album=? AND s.trashed=0 GROUP BY t.tag HAVING count(*)=?",
            params![user, id, count],
        )?;
        for tag in common {
            let key = needed(&tag, "tag")?;
            if !next.contains_key(key) {
                db.execute("DELETE FROM music_tags WHERE owner=?1 AND tag=?2 AND song IN (SELECT id FROM music_songs WHERE owner=?1 AND album=?3 AND trashed=0)",[user,key,id])?;
            }
        }
        for (key, name) in next {
            db.execute("INSERT INTO music_tags(id,owner,song,tag,name) SELECT lower(hex(randomblob(16))),owner,id,?,? FROM music_songs WHERE owner=? AND album=? AND trashed=0 ON CONFLICT(song,tag) DO NOTHING",[&key,&name,user,id])?;
        }
    } else {
        require(
            db.query_row(
                "SELECT EXISTS(SELECT 1 FROM music_songs WHERE owner=? AND id=? AND trashed=0)",
                [user, id],
                |r| r.get::<_, bool>(0),
            )?,
            BAD,
        )?;
        let current = rows(
            db,
            "SELECT tag FROM music_tags WHERE owner=? AND song=?",
            [user, id],
        )?;
        for tag in current {
            let key = needed(&tag, "tag")?;
            if !next.contains_key(key) {
                db.execute(
                    "DELETE FROM music_tags WHERE owner=? AND song=? AND tag=?",
                    [user, id, key],
                )?;
            }
        }
        for (key, name) in next {
            db.execute(
                "INSERT INTO music_tags VALUES(?,?,?,?,?) ON CONFLICT(song,tag) DO NOTHING",
                [core::token()?.as_str(), user, id, &key, &name],
            )?;
        }
    }
    Ok(())
}
