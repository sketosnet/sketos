//! Logical companions preserve independent immutable originals and explicit choices.
use super::*;
use std::io::Read;
pub(super) fn migrate(db: &Connection) -> Result<()> {
    crate::workspace::write_queue::execute_batch(&db,"CREATE TABLE IF NOT EXISTS photos_links(photo TEXT NOT NULL REFERENCES photos_items(id),related TEXT NOT NULL REFERENCES photos_items(id),kind TEXT NOT NULL CHECK(kind IN('live','sidecar')),role TEXT NOT NULL CHECK(role IN('motion','original','edited')),PRIMARY KEY(photo,related,kind,role),CHECK(photo!=related)); CREATE TABLE IF NOT EXISTS photos_link_exclusions(photo TEXT NOT NULL,related TEXT NOT NULL,kind TEXT NOT NULL,role TEXT NOT NULL,PRIMARY KEY(photo,related,kind,role)); CREATE INDEX IF NOT EXISTS photos_links_related ON photos_links(related); CREATE TABLE IF NOT EXISTS photos_sidecars(photo TEXT PRIMARY KEY REFERENCES photos_items(id),status TEXT NOT NULL,format TEXT NOT NULL,editor TEXT NOT NULL,edited_at TEXT NOT NULL,adjustment_bytes INTEGER NOT NULL,detail TEXT NOT NULL); CREATE TABLE IF NOT EXISTS photos_companion_trash(parent TEXT NOT NULL REFERENCES photos_items(id),child TEXT NOT NULL REFERENCES photos_items(id),PRIMARY KEY(parent,child));")?;
    Ok(())
}
impl Catalog {
    pub fn relationships(&self, a: &Actor, id: &str) -> Result<Value> {
        self.relationships_page(a, id, "")
    }
    pub fn relationships_page(&self, a: &Actor, id: &str, after: &str) -> Result<Value> {
        text(after, 200)?;
        let db = self.0.db()?;
        Self::owned(&db, a, id)?;
        let mut q=db.prepare("SELECT p.id,v.name,l.kind,l.role,l.photo=?1,p.trashed,p.kind,p.caption,p.taken_at FROM photos_links l JOIN photos_items p ON p.id=CASE WHEN l.photo=?1 THEN l.related ELSE l.photo END JOIN file_versions v ON v.file=p.file AND v.number=p.revision WHERE (l.photo=?1 OR l.related=?1) AND p.owner=?2 AND (p.id || ':' || l.kind || ':' || l.role)>?3 ORDER BY p.id,l.kind,l.role LIMIT 101")?;
        let mut items=q.query_map(params![id,a.user,after],|r|Ok(json!({"id":r.get::<_,String>(0)?,"name":r.get::<_,String>(1)?,"kind":r.get::<_,String>(2)?,"role":r.get::<_,String>(3)?,"direction":if r.get::<_,bool>(4)?{"outgoing"}else{"incoming"},"trashed":r.get::<_,bool>(5)?,"media_kind":r.get::<_,String>(6)?,"caption":r.get::<_,String>(7)?,"taken_at":r.get::<_,String>(8)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
        let truncated = items.len() > 100;
        items.truncate(100);
        let next = if truncated {
            let last = items.last().unwrap();
            json!(format!(
                "{}:{}:{}",
                last["id"].as_str().unwrap(),
                last["kind"].as_str().unwrap(),
                last["role"].as_str().unwrap()
            ))
        } else {
            Value::Null
        };
        let sidecar = db
            .query_row(
                "SELECT detail FROM photos_sidecars WHERE photo=?1",
                [id],
                |r| r.get::<_, String>(0),
            )
            .optional()?
            .map(|v| serde_json::from_str::<Value>(&v))
            .transpose()?;
        Ok(json!({"items":items,"truncated":truncated,"next":next,"sidecar":sidecar}))
    }
    pub fn link(
        &self,
        a: &Actor,
        id: &str,
        related: &str,
        kind: &str,
        role: &str,
    ) -> Result<Value> {
        let db = self.0.db()?;
        let tx = crate::workspace::write_queue::transaction(&db)?;
        Self::owned(&tx, a, id)?;
        Self::owned(&tx, a, related)?;
        let source: String = tx.query_row(
            "SELECT kind FROM photos_items WHERE id=?1 AND trashed=0",
            [id],
            |r| r.get(0),
        )?;
        let target: String = tx.query_row(
            "SELECT kind FROM photos_items WHERE id=?1 AND trashed=0",
            [related],
            |r| r.get(0),
        )?;
        ensure!(
            id != related
                && ((kind == "live" && role == "motion" && source == "photo" && target == "video")
                    || (kind == "sidecar"
                        && matches!(role, "original" | "edited")
                        && matches!(source.as_str(), "photo" | "video")
                        && target == "other")),
            "Invalid companion kinds or roles"
        );
        tx.execute("DELETE FROM photos_link_exclusions WHERE photo=?1 AND related=?2 AND kind=?3 AND role=?4",params![id,related,kind,role])?;
        tx.execute(
            "INSERT OR IGNORE INTO photos_links VALUES(?1,?2,?3,?4)",
            params![id, related, kind, role],
        )?;
        tx.commit()?;
        Ok(json!({"id":id,"related":related}))
    }
    pub fn unlink(
        &self,
        a: &Actor,
        id: &str,
        related: &str,
        kind: &str,
        role: &str,
    ) -> Result<Value> {
        let db = self.0.db()?;
        let tx = crate::workspace::write_queue::transaction(&db)?;
        Self::owned(&tx, a, id)?;
        Self::owned(&tx, a, related)?;
        tx.execute(
            "INSERT OR IGNORE INTO photos_link_exclusions VALUES(?1,?2,?3,?4)",
            params![id, related, kind, role],
        )?;
        tx.execute(
            "DELETE FROM photos_links WHERE photo=?1 AND related=?2 AND kind=?3 AND role=?4",
            params![id, related, kind, role],
        )?;
        tx.commit()?;
        Ok(json!({"id":id}))
    }
    /// Only a unique, exact embedded content identifier produces automatic links.
    pub fn reconcile(&self, a: &Actor, id: &str) -> Result<Value> {
        let db = self.0.db()?;
        let tx = crate::workspace::write_queue::transaction(&db)?;
        Self::owned(&tx, a, id)?;
        let identifier:Option<String>=tx.query_row("SELECT content_identifier FROM photos_metadata WHERE photo=?1 AND status='ready' AND content_identifier!=''",[id],|r|r.get(0)).optional()?;
        let Some(identifier) = identifier else {
            return Ok(json!({"status":"unmatched","linked":0}));
        };
        let matches = {
            let mut q=tx.prepare("SELECT p.id,p.kind FROM photos_items p JOIN photos_metadata m ON m.photo=p.id WHERE p.owner=?1 AND p.trashed=0 AND m.status='ready' AND m.content_identifier=?2 ORDER BY p.id LIMIT 101")?;
            q.query_map(params![a.user, identifier], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?
        };
        let stills = matches
            .iter()
            .filter(|v| v.1 == "photo")
            .collect::<Vec<_>>();
        let movies = matches
            .iter()
            .filter(|v| v.1 == "video")
            .collect::<Vec<_>>();
        if matches.len() > 100 || stills.len() > 1 || movies.len() > 1 {
            return Ok(json!({"status":"ambiguous","linked":0}));
        }
        let mut linked = 0;
        if let (Some(photo), Some(movie)) = (stills.first(), movies.first()) {
            let excluded:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM photos_link_exclusions WHERE photo=?1 AND related=?2 AND kind='live' AND role='motion')",params![photo.0,movie.0],|r|r.get(0))?;
            if excluded {
                return Ok(json!({"status":"excluded","linked":0}));
            }
            linked=tx.execute("INSERT OR IGNORE INTO photos_links SELECT ?1,?2,'live','motion' WHERE NOT EXISTS(SELECT 1 FROM photos_link_exclusions WHERE photo=?1 AND related=?2 AND kind='live' AND role='motion')",params![photo.0,movie.0])?;
        }
        tx.commit()?;
        Ok(
            json!({"status":if stills.len()==1 && movies.len()==1{"matched"}else{"unmatched"},"linked":linked}),
        )
    }
    pub(super) fn read_companion(
        file: std::fs::File,
        name: &str,
        size: u64,
        xmp: impl FnOnce() -> Result<Value>,
    ) -> Result<Value> {
        let result = (|| -> Result<Value> {
            if !matches!(
                std::path::Path::new(&name)
                    .extension()
                    .and_then(|v| v.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase()
                    .as_str(),
                "aae" | "xmp"
            ) {
                return Ok(json!({"status":"opaque","rendering":"not-applied","format":"unknown"}));
            }
            if name.to_ascii_lowercase().ends_with(".xmp") {
                ensure!(size <= 8 * 1024 * 1024, "Sidecar exceeds metadata limit");
                let mut probe = Vec::new();
                file.try_clone()?
                    .take(8 * 1024 * 1024 + 1)
                    .read_to_end(&mut probe)?;
                ensure!(
                    !String::from_utf8_lossy(&probe)
                        .to_ascii_uppercase()
                        .contains("<!ENTITY"),
                    "Entity declarations are unsupported"
                );
                let parsed = xmp()?;
                ensure!(
                    parsed["status"] == "ready",
                    "XMP metadata extraction failed"
                );
                return Ok(
                    json!({"status":"ready","format":"XMP","editor":"","edited_at":"","rendering":"not-applied","tags":parsed["metadata"]["tags"]}),
                );
            }
            ensure!(
                size <= 8 * 1024 * 1024,
                "Sidecar exceeds 8 MiB metadata limit"
            );
            let mut bytes = Vec::new();
            file.take(8 * 1024 * 1024 + 1).read_to_end(&mut bytes)?;
            ensure!(
                bytes.len() <= 8 * 1024 * 1024,
                "Sidecar exceeds metadata limit"
            );
            ensure!(
                !String::from_utf8_lossy(&bytes)
                    .to_ascii_uppercase()
                    .contains("<!ENTITY"),
                "Entity declarations are unsupported"
            );
            let value = plist::Value::from_reader(std::io::Cursor::new(bytes))?;
            let dict = value
                .as_dictionary()
                .context("Expected adjustment dictionary")?;
            ensure!(
                [
                    "adjustmentData",
                    "adjustmentFormatIdentifier",
                    "adjustmentEditorBundleID"
                ]
                .iter()
                .any(|k| dict.contains_key(k)),
                "Not an Apple adjustment sidecar"
            );
            let string = |key: &str| {
                dict.get(key)
                    .and_then(|v| v.as_string())
                    .unwrap_or("")
                    .chars()
                    .take(500)
                    .collect::<String>()
            };
            let edited = dict
                .get("adjustmentTimestamp")
                .and_then(|v| v.as_date())
                .map(|d| d.to_xml_format())
                .unwrap_or_default();
            let count = dict
                .get("adjustmentData")
                .and_then(|v| v.as_data())
                .map(|v| v.len())
                .unwrap_or(0);
            Ok(
                json!({"status":"ready","format":string("adjustmentFormatIdentifier"),"version":string("adjustmentFormatVersion"),"editor":string("adjustmentEditorBundleID"),"edited_at":edited,"adjustment_bytes":count,"rendering":"not-applied"}),
            )
        })();
        let detail=result.unwrap_or_else(|_|json!({"status":"error","error":"Sidecar metadata could not be read. Original preserved; retry after checking format and size.","rendering":"not-applied"}));
        Ok(detail)
    }
    pub fn parse_sidecar(&self, a: &Actor, id: &str) -> Result<Value> {
        let (file, blob, name, _, root) = self.media(a, id)?;
        let kind: String =
            self.0
                .db()?
                .query_row("SELECT kind FROM photos_items WHERE id=?1", [id], |r| {
                    r.get(0)
                })?;
        ensure!(
            kind == "other",
            "Only preserved other originals are sidecars"
        );
        let detail = Self::read_companion(file, &name, blob.size, || self.extract_metadata(a, id))?;
        self.check_root(&blob.root, &root)?;
        let (_, current, _, _, _) = self.media(a, id)?;
        ensure!(
            current.sha256 == blob.sha256 && current.modified == blob.modified,
            "Sidecar changed during parsing"
        );
        let db = self.0.db()?;
        Self::owned(&db, a, id)?;
        crate::workspace::write_queue::execute(&db,"INSERT INTO photos_sidecars VALUES(?1,?2,?3,?4,?5,?6,?7) ON CONFLICT(photo) DO UPDATE SET status=excluded.status,format=excluded.format,editor=excluded.editor,edited_at=excluded.edited_at,adjustment_bytes=excluded.adjustment_bytes,detail=excluded.detail",params![id,detail["status"].as_str().unwrap_or("error"),detail["format"].as_str().unwrap_or(""),detail["editor"].as_str().unwrap_or(""),detail["edited_at"].as_str().unwrap_or(""),detail["adjustment_bytes"].as_i64().unwrap_or(0),serde_json::to_string(&detail)?])?;
        Ok(detail)
    }
    pub(super) fn cascade_trash(db: &Connection, a: &Actor, id: &str, trashed: bool) -> Result<()> {
        // An explicit edit of a child supersedes any previous automatic recovery group.
        crate::workspace::write_queue::execute(&db,"DELETE FROM photos_companion_trash WHERE child=?1", [id])?;
        if trashed {
            crate::workspace::write_queue::execute(&db,
                "UPDATE photos_items SET trashed=1 WHERE id=?1 AND owner=?2",
                params![id, a.user],
            )?;
            let mut queue = std::collections::VecDeque::from([id.to_owned()]);
            let mut count = 0;
            while let Some(parent) = queue.pop_front() {
                let children = {
                    let mut q=db.prepare("SELECT DISTINCT l.related FROM photos_links l JOIN photos_items p ON p.id=l.related WHERE l.photo=?1 AND p.owner=?2 AND p.trashed=0 AND NOT EXISTS(SELECT 1 FROM photos_links x JOIN photos_items other ON other.id=x.photo WHERE x.related=l.related AND other.trashed=0)")?;
                    q.query_map(params![parent, a.user], |r| r.get::<_, String>(0))?
                        .collect::<rusqlite::Result<Vec<_>>>()?
                };
                for child in children {
                    count += 1;
                    ensure!(count <= 10000, "Companion trash group too large");
                    crate::workspace::write_queue::execute(&db,"UPDATE photos_items SET trashed=1 WHERE id=?1", [&child])?;
                    crate::workspace::write_queue::execute(&db,
                        "INSERT OR IGNORE INTO photos_companion_trash VALUES(?1,?2)",
                        params![id, child],
                    )?;
                    queue.push_back(child);
                }
            }
        } else {
            crate::workspace::write_queue::execute(&db,"UPDATE photos_items SET trashed=0 WHERE id IN(SELECT child FROM photos_companion_trash WHERE parent=?1) AND owner=?2",params![id,a.user])?;
            crate::workspace::write_queue::execute(&db,"DELETE FROM photos_companion_trash WHERE parent=?1", [id])?;
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn add(c: &Catalog, a: &Actor, name: &str, kind: &str, bytes: &[u8]) -> Result<String> {
        let job = c.0.begin(
            a,
            &large_files::Begin {
                operation: core::token()?,
                name: name.into(),
                size: bytes.len() as u64,
                ..Default::default()
            },
            false,
        )?;
        c.0.append(a, &job.id, 0, bytes)?;
        c.0.prepare_verify(a, &job.id)?;
        let (root, file, hash, stamp) = c.0.verify(a, &job.id, |_| Ok(()))?;
        c.0.complete(a, &job.id, &root, &file, &hash, stamp)?;
        let job = c.0.get_job(a, &job.id)?;
        Ok(c.attach(a, &job.file, 1, kind)?["id"]
            .as_str()
            .unwrap()
            .to_owned())
    }
    #[test]
    fn explicit_companions_sidecars_and_exact_pairing_survive_recovery() -> Result<()> {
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
        let b = Actor {
            user: "bea".into(),
            admin: true,
        };
        let photo = add(&c, &a, "one.jpg", "photo", b"abc")?;
        let photo2 = add(&c, &a, "two.jpg", "photo", b"xyz")?;
        let movie = add(&c, &a, "renamed.mov", "video", b"movie")?;
        let mut dict = plist::Dictionary::new();
        dict.insert(
            "adjustmentFormatIdentifier".into(),
            plist::Value::String("com.apple.photo".into()),
        );
        dict.insert("adjustmentData".into(), plist::Value::Data(vec![1, 2, 3]));
        let value = plist::Value::Dictionary(dict);
        for binary in [false, true] {
            let mut bytes = Vec::new();
            if binary {
                value.to_writer_binary(&mut bytes)?;
            } else {
                value.to_writer_xml(&mut bytes)?;
            }
            let sidecar = add(
                &c,
                &a,
                if binary { "binary.AAE" } else { "text.AAE" },
                "other",
                &bytes,
            )?;
            assert_eq!(c.parse_sidecar(&a, &sidecar)?["adjustment_bytes"], 3);
            assert_eq!(c.parse_sidecar(&a, &sidecar)?["rendering"], "not-applied");
            c.link(&a, &photo, &sidecar, "sidecar", "original")?;
            c.link(&a, &photo2, &sidecar, "sidecar", "edited")?;
            assert!(c.link(&b, &photo, &sidecar, "sidecar", "original").is_err());
            c.edit(&a, &photo, "", "", true)?;
            assert!(c.media(&a, &sidecar).is_ok());
            c.edit(&a, &photo, "", "", false)?;
            c.edit(&a, &photo2, "", "", true)?;
            c.edit(&a, &photo, "", "", true)?;
            assert!(c.media(&a, &sidecar).is_err());
            c.edit(&a, &photo, "", "", false)?;
            assert!(c.media(&a, &sidecar).is_ok());
            c.edit(&a, &photo2, "", "", false)?;
            let (mut file, _, _, _, _) = c.media(&a, &sidecar)?;
            let mut result = Vec::new();
            file.read_to_end(&mut result)?;
            assert_eq!(result, bytes);
        }
        if std::process::Command::new("exiftool")
            .arg("-ver")
            .output()
            .is_ok()
        {
            let xmp=br#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description xmlns:dc="http://purl.org/dc/elements/1.1/" dc:format="image/jpeg"/></rdf:RDF></x:xmpmeta>"#;
            let id = add(&c, &a, "metadata.xmp", "other", xmp)?;
            assert_eq!(c.parse_sidecar(&a, &id)?["status"], "ready");
        }
        let malformed = add(&c, &a, "broken.aae", "other", b"not a plist")?;
        assert_eq!(c.parse_sidecar(&a, &malformed)?["status"], "error");
        assert!(c.media(&a, &malformed).is_ok());
        let db = c.0.db()?;
        for id in [&photo, &movie] {
            crate::workspace::write_queue::execute(&db,"INSERT INTO photos_metadata(photo,status,content_identifier,tags) VALUES(?1,'ready','synthetic-content-id','{}')",[id])?;
        }
        assert_eq!(c.reconcile(&a, &photo)?["linked"], 1);
        c.unlink(&a, &photo, &movie, "live", "motion")?;
        assert_eq!(c.reconcile(&a, &photo)?["linked"], 0);
        assert_eq!(c.reconcile(&a, &photo)?["status"], "excluded");
        c.link(&a, &photo, &movie, "live", "motion")?;
        assert!(c.relationships(&b, &photo).is_err());
        assert!(
            !c.relationships(&a, &photo)?["items"]
                .as_array()
                .unwrap()
                .is_empty()
        );
        assert!(c.link(&a, &movie, &photo, "live", "motion").is_err());
        crate::workspace::write_queue::execute(&db,"INSERT INTO photos_metadata(photo,status,content_identifier,tags) VALUES(?1,'ready','synthetic-content-id','{}')",[&photo2])?;
        c.link(&a, &movie, &malformed, "sidecar", "original")?;
        c.edit(&a, &photo, "", "", true)?;
        assert!(c.media(&a, &movie).is_err());
        assert!(c.media(&a, &malformed).is_err());
        c.edit(&a, &malformed, "", "", false)?;
        c.edit(&a, &malformed, "", "", true)?;
        c.edit(&a, &photo, "", "", false)?;
        assert!(c.media(&a, &movie).is_ok());
        assert!(c.media(&a, &malformed).is_err());
        assert_eq!(c.reconcile(&a, &photo)?["status"], "ambiguous");
        Ok(())
    }
}
