//! Descriptive photo tags are independent of the Spaces that grant access.
use super::*;

pub(super) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS photo_tags(photo TEXT NOT NULL,tag TEXT NOT NULL,name TEXT NOT NULL,PRIMARY KEY(photo,tag));
CREATE INDEX IF NOT EXISTS photo_tags_by_tag ON photo_tags(tag,photo);
CREATE TABLE IF NOT EXISTS photo_exif_cache(digest TEXT PRIMARY KEY,tags TEXT NOT NULL);";

fn tag_name(value: &str) -> Result<(String, String)> {
    let name = value.trim();
    text(name, 180)?;
    ensure!(
        !name.is_empty() && !name.chars().any(char::is_control),
        "Enter a tag"
    );
    let key = name.to_lowercase();
    ensure!(key.len() <= 512, "Tag is too long");
    Ok((key, name.to_owned()))
}

impl Catalog {
    fn tag_db(&self) -> Result<Connection> {
        let db = self.visible_db("")?;
        // Keep the current user's legacy file-backed photos in the same tag
        // collections as the newer shared and private Originals wall.
        db.execute_batch("CREATE TEMP VIEW tag_legacy AS
          SELECT p.id,v.name,p.kind,p.file,p.revision,p.caption,p.taken_at,
                 COALESCE(NULLIF(p.taken_at,''),m.captured_at,'') captured,COALESCE(m.offset,'') offset
          FROM photos_items p JOIN file_entries f ON f.id=p.file
          JOIN file_versions v ON v.file=p.file AND v.number=p.revision
          LEFT JOIN photos_metadata m ON m.photo=p.id AND m.status='ready'
          WHERE p.owner=substr((SELECT account FROM viewer),9) AND f.owner=p.owner AND p.trashed=0 AND f.archived=0;
        CREATE TEMP VIEW tag_visible AS
          SELECT id,path,source,captured,kind,motion,private,space,1 shared,
                 '' file,0 revision,'' caption,'' taken_at,'' offset
          FROM visible_wall
          UNION ALL
          SELECT id,name,name,captured,kind,NULL,0,'',0,file,revision,caption,taken_at,offset
          FROM tag_legacy;")?;
        Ok(db)
    }

    fn tag_access(db: &Connection, id: &str) -> Result<()> {
        // The still viewer can also be displaying a non-wall visual match.
        // Apply the same access rule used for streaming the original.
        let allowed: bool = if id.starts_with("shared-") {
            db.query_row("SELECT EXISTS(SELECT 1 FROM photo_shared WHERE id=?1 AND kind IN ('photo','video')
              AND ((space='Family' AND (SELECT family FROM viewer))
              OR (space GLOB 'private:*' AND (space=(SELECT owner FROM viewer)
              OR EXISTS(SELECT 1 FROM photo_shared_tags t JOIN grants g ON g.id=t.album WHERE t.photo=?1)
              OR EXISTS(SELECT 1 FROM private_pairs l JOIN photo_shared_tags t ON t.photo=l.still JOIN grants g ON g.id=t.album WHERE l.motion=?1)))))",
              [id], |r|r.get(0))?
        } else {
            db.query_row(
                "SELECT EXISTS(SELECT 1 FROM tag_legacy WHERE id=?)",
                [id],
                |r| r.get(0),
            )?
        };
        ensure!(allowed, FileError::Forbidden);
        Ok(())
    }
    pub fn tags(&self) -> Result<Value> {
        let db = self.tag_db()?;
        let mut q = db.prepare("SELECT t.tag,min(t.name),count(*),max(t.rowid) FROM photo_tags t JOIN tag_visible p ON p.id=t.photo GROUP BY t.tag ORDER BY t.tag")?;
        let items = q.query_map([], |r| Ok(json!({"id":r.get::<_,String>(0)?,"name":r.get::<_,String>(1)?,"count":r.get::<_,i64>(2)?,"recent":r.get::<_,i64>(3)?})))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(json!({"items":items}))
    }
    fn tags_for(db: &Connection, id: &str) -> Result<Value> {
        let mut q = db.prepare("SELECT tag,name FROM photo_tags WHERE photo=? ORDER BY tag")?;
        let items = q
            .query_map([id], |r| {
                Ok(json!({"id":r.get::<_,String>(0)?,"name":r.get::<_,String>(1)?}))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(json!({"items":items}))
    }
    pub fn photo_tags(&self, id: &str) -> Result<Value> {
        let db = self.tag_db()?;
        Self::tag_access(&db, id)?;
        Self::tags_for(&db, id)
    }
    pub fn edit_photo_tag(&self, id: &str, value: &str, add: bool) -> Result<Value> {
        let (key, name) = tag_name(value)?;
        let db = self.tag_db()?;
        let tx = crate::workspace::write_queue::transaction(&db)?;
        Self::tag_access(&tx, id)?;
        if add {
            tx.execute(
                "INSERT OR IGNORE INTO photo_tags VALUES(?,?,?)",
                params![id, key, name],
            )?;
        } else {
            tx.execute(
                "DELETE FROM photo_tags WHERE photo=? AND tag=?",
                params![id, key],
            )?;
        }
        let result = Self::tags_for(&tx, id)?;
        tx.commit()?;
        Ok(result)
    }
    pub fn tagged_page(&self, tag: &str, after: &str) -> Result<Value> {
        // Accept the normalized identifier returned by the tag list.
        text(tag, 512)?;
        ensure!(!tag.is_empty(), "Choose a tag");
        text(after, 128)?;
        let db = self.tag_db()?;
        let total: i64 = db.query_row(
            "SELECT count(*) FROM photo_tags t JOIN tag_visible p ON p.id=t.photo WHERE t.tag=?",
            [tag],
            |r| r.get(0),
        )?;
        let cursor = if after.is_empty() {
            "~".to_owned()
        } else {
            db.query_row(
                "SELECT captured FROM tag_visible WHERE id=?",
                [after],
                |r| r.get(0),
            )?
        };
        let mut q = db.prepare("SELECT p.id,p.path,p.source,p.captured,p.kind,p.motion,p.private,p.space=(SELECT account FROM viewer),
            p.shared,p.file,p.revision,p.caption,p.taken_at,p.offset,
            (SELECT count(*) FROM shared_visual v JOIN photo_shared m ON m.id=v.photo
             WHERE v.grp=(SELECT grp FROM shared_visual WHERE photo=p.id) AND v.reviewed=0 AND m.space='Family' AND (m.kind='photo' OR EXISTS(SELECT 1 FROM shared_visual_videos eligible WHERE eligible.id=m.id))),coalesce((SELECT turns FROM photo_rotations WHERE photo=p.id),0)
          FROM photo_tags t JOIN tag_visible p ON p.id=t.photo
          WHERE t.tag=?1 AND (?3='' OR (p.captured,p.id)<(?2,?3))
          ORDER BY p.captured DESC,p.id DESC LIMIT 101")?;
        let mut items = q.query_map(params![tag,cursor,after], |r| {
            let path:String=r.get(1)?;
            let name=path.rsplit('/').next().unwrap_or(&path);
            let id:String=r.get(0)?;
            if r.get::<_,bool>(8)? {
                Ok(json!({"id":id,"name":name,"path":path,"source":r.get::<_,String>(2)?,
                  "captured_at":r.get::<_,String>(3)?,"kind":r.get::<_,String>(4)?,"motion":r.get::<_,Option<String>>(5)?,
                  "private":r.get::<_,bool>(6)?,"owned":r.get::<_,bool>(7)?,"similar":r.get::<_,i64>(14)?,"rotation":r.get::<_,i64>(15)?,"shared":true}))
            } else {
                Ok(json!({"id":id,"name":name,"kind":r.get::<_,String>(4)?,"captured_at":r.get::<_,String>(3)?,
                  "file":r.get::<_,String>(9)?,"revision":r.get::<_,i64>(10)?,"caption":r.get::<_,String>(11)?,
                  "taken_at":r.get::<_,String>(12)?,"offset":r.get::<_,String>(13)?,"rotation":r.get::<_,i64>(15)?,"shared":false}))
            }
        })?.collect::<rusqlite::Result<Vec<_>>>()?;
        let next = if items.len() > 100 {
            items.pop();
            items[99]["id"].clone()
        } else {
            Value::Null
        };
        places::label_page(&db, &mut items)?;
        Ok(json!({"items":items,"next":next,"total":total}))
    }
}
