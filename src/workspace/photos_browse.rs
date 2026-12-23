//! Bounded browse filters and retained decisions about motion originals.
use super::*;
pub(super) const SCHEMA: &str = "CREATE TABLE photos_video_preferences(photo TEXT PRIMARY KEY REFERENCES photos_items(id),show_as_video INTEGER NOT NULL CHECK(show_as_video IN(0,1))); CREATE INDEX photos_metadata_content ON photos_metadata(content_identifier,status,photo);";
impl Catalog {
    pub fn show_as_video(&self, a: &Actor, id: &str, enabled: bool) -> Result<Value> {
        let db = self.0.db()?;
        let tx = crate::workspace::write_queue::transaction(&db)?;
        Self::owned(&tx, a, id)?;
        let kind: String =
            tx.query_row("SELECT kind FROM photos_items WHERE id=?1", [id], |r| {
                r.get(0)
            })?;
        ensure!(
            kind == "video",
            "Only video originals have a show-as-video preference"
        );
        tx.execute("INSERT INTO photos_video_preferences VALUES(?1,?2) ON CONFLICT(photo) DO UPDATE SET show_as_video=excluded.show_as_video",params![id,enabled])?;
        tx.commit()?;
        Ok(json!({"id":id,"show_as_video":enabled}))
    }
    pub fn browse(
        &self,
        a: &Actor,
        after: &str,
        trash: bool,
        filter: &str,
        query: &str,
        year: &str,
    ) -> Result<Value> {
        ensure!(
            matches!(
                filter,
                "" | "library" | "photo" | "video" | "live" | "other" | "companions" | "all"
            ),
            "Unknown Photos filter"
        );
        text(query, 512)?;
        text(after, 64)?;
        ensure!(
            year.is_empty()
                || year == "unknown"
                || (year.len() == 4 && year.bytes().all(|c| c.is_ascii_digit())),
            "Use a four-digit year or unknown"
        );
        let db = self.0.db()?;
        let mut q=db.prepare("WITH base AS (SELECT p.id,p.file,p.revision,p.kind,p.caption,p.taken_at,p.trashed,v.name,COALESCE(m.captured_at,'') extracted_at,COALESCE(m.offset,'') extracted_offset,COALESCE(NULLIF(p.taken_at,''),m.captured_at,'') own_date,(SELECT CASE COUNT(*) WHEN 1 THEN MAX(COALESCE(NULLIF(still.taken_at,''),sm.captured_at)) END FROM photos_links il JOIN photos_items still ON still.id=il.photo LEFT JOIN photos_metadata sm ON sm.photo=still.id AND sm.status='ready' WHERE il.related=p.id AND il.kind='live' AND still.kind='photo' AND still.owner=p.owner AND still.trashed=0) inherited_at,COALESCE(pref.show_as_video,0) show_as_video,EXISTS(SELECT 1 FROM photos_links l JOIN photos_items r ON r.id=l.related WHERE l.photo=p.id AND l.kind='live' AND r.kind='video' AND r.owner=p.owner AND r.trashed=0) is_live_photo,EXISTS(SELECT 1 FROM photos_links l JOIN photos_items r ON r.id=l.photo WHERE l.related=p.id AND l.kind='live' AND r.kind='photo' AND r.owner=p.owner AND r.trashed=0) motion_companion FROM photos_items p JOIN file_entries f ON f.id=p.file JOIN file_versions v ON v.file=p.file AND v.number=p.revision LEFT JOIN photos_metadata m ON m.photo=p.id AND m.status='ready' LEFT JOIN photos_video_preferences pref ON pref.photo=p.id WHERE p.owner=?1 AND f.owner=?1 AND p.trashed=?2 AND p.id>?3), entries AS (SELECT base.*,COALESCE(NULLIF(own_date,''),inherited_at,'') effective_date FROM base) SELECT id,file,revision,kind,caption,taken_at,trashed,name,extracted_at,extracted_offset,show_as_video,is_live_photo,motion_companion,COALESCE(inherited_at,''),coalesce((SELECT turns FROM photo_rotations WHERE photo=entries.id),0) FROM entries WHERE (?4 IN('all') OR (?4 IN('','library') AND (motion_companion=0 OR show_as_video=1)) OR (?4='video' AND kind='video' AND (motion_companion=0 OR show_as_video=1)) OR (?4='photo' AND kind='photo') OR (?4='other' AND kind='other') OR (?4='live' AND is_live_photo=1) OR (?4='companions' AND motion_companion=1)) AND (?5='' OR instr(lower(name || ' ' || caption),lower(?5))>0) AND (?6='' OR (?6='unknown' AND (effective_date='' OR substr(effective_date,1,4) NOT GLOB '[0-9][0-9][0-9][0-9]')) OR substr(effective_date,1,4)=?6) ORDER BY id LIMIT 101")?;
        let mut items=q.query_map(params![a.user,trash,after,filter,query,year],|r|Ok(json!({"id":r.get::<_,String>(0)?,"file":r.get::<_,String>(1)?,"revision":r.get::<_,i64>(2)?,"kind":r.get::<_,String>(3)?,"caption":r.get::<_,String>(4)?,"taken_at":r.get::<_,String>(5)?,"trashed":r.get::<_,bool>(6)?,"name":r.get::<_,String>(7)?,"captured_at":r.get::<_,String>(8)?,"offset":r.get::<_,String>(9)?,"show_as_video":r.get::<_,bool>(10)?,"is_live_photo":r.get::<_,bool>(11)?,"motion_companion":r.get::<_,bool>(12)?,"inherited_captured_at":r.get::<_,String>(13)?,"rotation":r.get::<_,i64>(14)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
        let next = if items.len() > 100 {
            items.truncate(100);
            items.last().unwrap()["id"].clone()
        } else {
            Value::Null
        };
        Ok(json!({"items":items,"next":next}))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn browse_preserves_motion_visibility_and_filters() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("core");
        Core::initialize(&root)?;
        let core = Core::open(&root)?;
        Workspace::open(&core)?.save(&core)?;
        let c = Catalog::open(&core)?;
        let a = Actor {
            user: "alex".into(),
            admin: true,
        };
        let b = Actor {
            user: "bea".into(),
            admin: true,
        };
        let db = c.0.db()?;
        for (id, kind, name) in [
            ("still", "photo", "Memory.jpg"),
            ("motion", "video", "Motion.mov"),
            ("other", "other", "original.xmp"),
        ] {
            crate::workspace::write_queue::execute(&db,
                "INSERT INTO file_entries VALUES(?1,'alex',?2,1,0,0)",
                params![id, name],
            )?;
            crate::workspace::write_queue::execute(&db,
                "INSERT INTO file_blobs VALUES(?1,'originals',?2,1,'fake',0,'upload')",
                params![id, name],
            )?;
            crate::workspace::write_queue::execute(&db,
                "INSERT INTO file_versions VALUES(?1,1,?1,?2,0)",
                params![id, name],
            )?;
            crate::workspace::write_queue::execute(&db,
                "INSERT INTO photos_items(id,owner,file,revision,kind) VALUES(?1,'alex',?1,1,?2)",
                params![id, kind],
            )?;
        }
        crate::workspace::write_queue::execute(&db,"INSERT INTO photos_metadata(photo,status,captured_at,tags) VALUES('still','ready','2020:01:02 03:04:05','{}')",[])?;
        c.link(&a, "still", "motion", "live", "motion")?;
        let count = |filter: &str, query: &str, year: &str| -> Result<usize> {
            Ok(c.browse(&a, "", false, filter, query, year)?["items"]
                .as_array()
                .unwrap()
                .len())
        };
        assert_eq!(count("library", "", "")?, 2);
        assert_eq!(count("all", "", "")?, 3);
        assert_eq!(count("live", "", "")?, 1);
        assert_eq!(count("companions", "", "2020")?, 1);
        assert_eq!(count("photo", "MEMORY", "2020")?, 1);
        assert_eq!(count("other", "", "unknown")?, 1);
        assert_eq!(count("all", "' OR 1=1 --", "")?, 0);
        assert_eq!(c.browse(&b, "", false, "all", "", "")?["items"], json!([]));
        assert!(c.show_as_video(&b, "motion", true).is_err());
        assert!(c.show_as_video(&a, "still", true).is_err());
        c.show_as_video(&a, "motion", true)?;
        assert_eq!(count("library", "", "")?, 3);
        let reopened = Catalog::open(&core)?;
        assert_eq!(
            reopened.browse(&a, "", false, "video", "", "")?["items"][0]["show_as_video"],
            true
        );
        c.show_as_video(&a, "motion", false)?;
        assert_eq!(count("video", "", "")?, 0);
        c.edit(&a, "still", "", "", true)?;
        assert_eq!(
            c.browse(&a, "", true, "all", "", "")?["items"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        c.edit(&a, "still", "", "", false)?;
        assert_eq!(count("live", "", "")?, 1);
        Ok(())
    }
}
