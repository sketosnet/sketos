//! Ordered logical collections; deleting a placement never deletes original bytes.
use super::*;
impl Catalog {
    pub fn for_user(mut self, core: &Core, user: &str) -> Self {
        let spaces = core.app_directory(user, false, App::Photos);
        self.1 = spaces.iter().any(|s| s["id"] == "Family");
        self.2 = Some(PhotoAccess {
            owner: format!("private:{user}"),
            spaces,
            upload: String::new(),
        });
        self
    }
    pub fn upload_to(mut self, id: &str) -> Result<Self> {
        let access = self.2.as_mut().context("missing user")?;
        ensure!(
            id.is_empty() || access.spaces.iter().any(|s| s["id"] == id),
            FileError::Forbidden
        );
        access.upload = id.into();
        Ok(self)
    }
    pub fn migrate_spaces(&self, core: &mut Core) -> Result<()> {
        let db = self.0.db()?;
        let mut q=db.prepare("SELECT id,owner,title FROM photos_albums WHERE id NOT IN (SELECT id FROM photos_space_keys) ORDER BY id")?;
        let old = q
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for (id, owner, title) in old {
            core.migrate_photo_space(&id, &owner, &title)?;
            crate::workspace::write_queue::execute(&db,"INSERT OR IGNORE INTO photos_space_keys VALUES(?)", [id])?;
        }
        Ok(())
    }
    pub fn prepare_spaces(&self) -> Result<()> {
        let db = self.0.db()?;
        let spaces = &self.2.as_ref().context("missing user")?.spaces;
        let mut missing = Vec::new();
        for space in spaces {
            let id = space["id"].as_str().unwrap();
            let exists:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM photos_space_keys WHERE id=?1) AND EXISTS(SELECT 1 FROM photos_albums WHERE id=?1)",[id],|r|r.get(0))?;
            if !exists {
                missing.push(space);
            }
        }
        if missing.is_empty() {
            return Ok(());
        }
        let tx = crate::workspace::write_queue::transaction(&db)?;
        for space in missing {
            let id = space["id"].as_str().unwrap();
            tx.execute("INSERT OR IGNORE INTO photos_space_keys VALUES(?)", [id])?;
            tx.execute(
                "INSERT OR IGNORE INTO photos_albums VALUES(?,?,?)",
                params![id, space["manager"].as_str(), space["name"].as_str()],
            )?;
        }
        tx.commit()?;
        Ok(())
    }
    fn album_owned(&self, db: &Connection, a: &Actor, id: &str) -> Result<()> {
        if let Some(access) = &self.2 {
            ensure!(
                access.spaces.iter().any(|s| s["id"] == id),
                FileError::Forbidden
            );
            return Ok(());
        }
        ensure!(
            db.query_row(
                "SELECT 1 FROM photos_albums WHERE id=?1 AND owner=?2",
                params![id, a.user],
                |_| Ok(())
            )
            .optional()?
            .is_some(),
            FileError::Forbidden
        );
        Ok(())
    }
    pub fn photo_spaces(&self, a: &Actor) -> Result<Value> {
        let db = self.0.db()?;
        let mut items = self.2.as_ref().context("missing user")?.spaces.clone();
        let mut count=db.prepare("SELECT count(*),coalesce(min(shared),1)=0 FROM photo_space_members WHERE album=?1 AND (owner=?2 OR (shared=1 AND (scope<>'Family' OR ?3)))")?;
        for space in &mut items {
            let id = space["id"].as_str().unwrap();
            if id != "Family" {
                let (n, legacy) = count.query_row(params![id, a.user, self.1], |r| {
                    Ok((r.get::<_, i64>(0)?, r.get::<_, bool>(1)?))
                })?;
                space["legacy"] = json!(legacy);
                space["count"] = json!(n);
            }
        }
        Ok(json!({"items":items}))
    }
    pub fn menu_counts(&self, a: &Actor) -> Result<Value> {
        let db = self.0.db()?;
        let mut counts = json!({"library":self.wall_count("")?});
        if self.1 {
            counts["shared"] = json!(self.wall_count("Family")?);
        }
        counts["sharedTrash"] = json!(db.query_row(
            "SELECT (SELECT count(*) FROM photo_shared WHERE space=?1 OR (space='VisualTrash' AND ?2)) + (SELECT count(*) FROM photos_items WHERE owner=?3 AND trashed=1)",
            params![format!("private-trash:{}", a.user), a.admin && self.1, a.user],
            |r| r.get::<_, i64>(0)
        )?);
        Ok(counts)
    }
    pub fn albums(&self, a: &Actor, after: &str) -> Result<Value> {
        if self.2.is_some() {
            let mut data = self.photo_spaces(a)?;
            let items = data["items"].as_array_mut().unwrap();
            items.retain(|s| {
                !s["system"].as_bool().unwrap_or(false)
                    && !s["id"].as_str().unwrap().starts_with("home:")
                    && s["id"].as_str().unwrap() > after
            });
            for item in items {
                item["title"] = item["name"].clone();
            }
            return Ok(data);
        }
        let db = self.0.db()?;
        let mut q=db.prepare("SELECT a.id,a.title,(SELECT COUNT(*) FROM photo_space_members m WHERE m.album=a.id AND (m.owner=?1 OR (m.shared=1 AND (m.scope<>'Family' OR ?3)))) FROM photos_albums a WHERE a.owner=?1 AND a.id>?2 ORDER BY a.id LIMIT 101")?;
        let mut items=q.query_map(params![a.user,after,self.1],|r|Ok(json!({"id":r.get::<_,String>(0)?,"title":r.get::<_,String>(1)?,"count":r.get::<_,i64>(2)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
        let next = page(&mut items);
        Ok(json!({"items":items,"next":next}))
    }
    pub fn album_items(&self, a: &Actor, album: &str, after: &str) -> Result<Value> {
        let db = self.0.db()?;
        self.album_owned(&db, a, album)?;
        let position: Option<i64> = if after.is_empty() {
            None
        } else {
            Some(
                db.query_row(
                    "SELECT position FROM photo_space_members WHERE album=?1 AND photo=?2 AND (owner=?3 OR (shared=1 AND (scope<>'Family' OR ?4)))",
                    params![album, after,a.user,self.1],
                    |r| r.get(0),
                )
                .optional()?
                .context("Album cursor no longer exists; reload the album")?,
            )
        };
        let mut q=db.prepare("SELECT m.photo,p.file,p.revision,coalesce(p.kind,s.kind),p.caption,p.taken_at,p.trashed,v.name,m.position,m.caption,COALESCE(meta.captured_at,s.captured,''),COALESCE(meta.offset,''),s.path,s.source,coalesce((SELECT turns FROM photo_rotations WHERE photo=m.photo),0)
        FROM photo_space_members m LEFT JOIN photos_items p ON p.id=m.photo AND m.shared=0
        LEFT JOIN file_versions v ON v.file=p.file AND v.number=p.revision
        LEFT JOIN photos_metadata meta ON meta.photo=p.id
        LEFT JOIN photo_shared s ON s.id=m.photo AND m.shared=1
        WHERE m.album=?1 AND (m.owner=?2 OR (m.shared=1 AND (m.scope<>'Family' OR ?5))) AND (?3 IS NULL OR m.position>?3 OR (m.position=?3 AND m.photo>?4))
        ORDER BY m.position,m.photo LIMIT 101")?;
        let mut items=q.query_map(params![album,a.user,position,after,self.1],|r|{
            if let Some(path)=r.get::<_,Option<String>>(12)? {
                return Ok(json!({"id":r.get::<_,String>(0)?,"name":path.rsplit('/').next(),"path":path,"shared":true,"source":r.get::<_,String>(13)?,"kind":r.get::<_,String>(3)?,"position":r.get::<_,i64>(8)?,"captured_at":r.get::<_,String>(10)?,"rotation":r.get::<_,i64>(14)?}));
            }
            Ok(json!({"id":r.get::<_,String>(0)?,"file":r.get::<_,String>(1)?,"revision":r.get::<_,i64>(2)?,"kind":r.get::<_,String>(3)?,"caption":r.get::<_,String>(4)?,"taken_at":r.get::<_,String>(5)?,"trashed":r.get::<_,bool>(6)?,"name":r.get::<_,String>(7)?,"position":r.get::<_,i64>(8)?,"placement_caption":r.get::<_,String>(9)?,"captured_at":r.get::<_,String>(10)?,"offset":r.get::<_,String>(11)?,"rotation":r.get::<_,i64>(14)?}))
        })?.collect::<rusqlite::Result<Vec<_>>>()?;
        let next = page(&mut items);
        Ok(json!({"items":items,"next":next}))
    }
    pub fn rename_album(&self, a: &Actor, album: &str, title: &str) -> Result<Value> {
        text(title, 180)?;
        ensure!(!title.trim().is_empty(), "Album title required");
        let db = self.0.db()?;
        let tx = crate::workspace::write_queue::transaction(&db)?;
        self.album_owned(&tx, a, album)?;
        tx.execute(
            "UPDATE photos_albums SET title=?1 WHERE id=?2",
            params![title, album],
        )?;
        tx.commit()?;
        Ok(json!({"id":album}))
    }
    pub fn delete_album(&self, a: &Actor, album: &str) -> Result<Value> {
        let db = self.0.db()?;
        let tx = crate::workspace::write_queue::transaction(&db)?;
        self.album_owned(&tx, a, album)?;
        tx.execute("DELETE FROM photos_placements WHERE album=?1", [album])?;
        tx.execute("DELETE FROM photo_shared_tags WHERE album=?1", [album])?;
        tx.execute("DELETE FROM photos_albums WHERE id=?1", [album])?;
        tx.commit()?;
        Ok(json!({"id":album}))
    }
    pub fn tag_photos(
        &self,
        a: &Actor,
        album: &str,
        ids: &[String],
        remove: bool,
    ) -> Result<Value> {
        ensure!(!ids.is_empty() && ids.len() <= 10000, "Invalid selection");
        let db = self.0.db()?;
        let tx = crate::workspace::write_queue::transaction(&db)?;
        self.album_owned(&tx, a, album)?;
        let mut position: i64 = tx.query_row(
            "SELECT coalesce(max(position),-1) FROM photo_space_members WHERE album=?",
            [album],
            |r| r.get(0),
        )?;
        let mut changed = 0;
        for id in ids {
            let shared = id.starts_with("shared-");
            if shared {
                let scope: String =
                    tx.query_row("SELECT space FROM photo_shared WHERE id=?", [id], |r| {
                        r.get(0)
                    })?;
                ensure!(
                    (self.1 && scope == "Family")
                        || self.2.as_ref().is_some_and(|v| v.owner == scope),
                    FileError::Forbidden
                );
                if album == "Family" && scope == "Family" {
                    continue;
                }
            } else {
                Self::owned(&tx, a, id)?;
            }
            if remove {
                let sql = if shared {
                    "DELETE FROM photo_shared_tags WHERE album=?1 AND (photo=?2 OR photo IN (SELECT motion FROM private_pairs WHERE still=?2))"
                } else {
                    "DELETE FROM photos_placements WHERE album=? AND photo=?"
                };
                changed += tx.execute(sql, params![album, id])?;
            } else {
                position = position.checked_add(1).context("Album position overflow")?;
                let sql = if shared {
                    "INSERT INTO photo_shared_tags(album,photo,position) VALUES(?,?,?) ON CONFLICT(album,photo) DO NOTHING"
                } else {
                    "INSERT INTO photos_placements(album,photo,position) VALUES(?,?,?) ON CONFLICT(album,photo) DO NOTHING"
                };
                changed += tx.execute(sql, params![album, id, position])?;
            }
        }
        tx.commit()?;
        Ok(json!({"changed":changed}))
    }
    pub fn remove_placement(&self, a: &Actor, album: &str, photo: &str) -> Result<Value> {
        let db = self.0.db()?;
        let tx = crate::workspace::write_queue::transaction(&db)?;
        self.album_owned(&tx, a, album)?;
        Self::owned(&tx, a, photo)?;
        tx.execute(
            "DELETE FROM photos_placements WHERE album=?1 AND photo=?2",
            params![album, photo],
        )?;
        tx.commit()?;
        Ok(json!({"id":album}))
    }
    /// Reorder the complete active membership snapshot. Trashed placements retain
    /// their saved positions, so restoration does not silently erase placement data.
    pub fn reorder(
        &self,
        a: &Actor,
        album: &str,
        expected: &[String],
        order: &[String],
    ) -> Result<Value> {
        ensure!(
            expected.len() <= 10_000 && order.len() <= 10_000,
            "Albums larger than 10000 active items cannot be reordered in one request"
        );
        let db = self.0.db()?;
        let tx = crate::workspace::write_queue::transaction(&db)?;
        self.album_owned(&tx, a, album)?;
        let current = {
            let mut q=tx.prepare("SELECT photo FROM photo_space_members WHERE album=?1 AND (owner=?2 OR (shared=1 AND (scope<>'Family' OR ?3))) ORDER BY position,photo LIMIT 10001")?;
            q.query_map(params![album, a.user, self.1], |r| r.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?
        };
        ensure!(
            current == expected,
            "Album changed; reload before reordering"
        );
        let unique = order.iter().collect::<BTreeSet<_>>();
        ensure!(
            order.len() == current.len()
                && unique.len() == order.len()
                && unique == current.iter().collect::<BTreeSet<_>>(),
            "Order must contain every active album member exactly once"
        );
        for (position, id) in order.iter().enumerate() {
            tx.execute(
                if id.starts_with("shared-") {
                    "UPDATE photo_shared_tags SET position=?1 WHERE album=?2 AND photo=?3"
                } else {
                    "UPDATE photos_placements SET position=?1 WHERE album=?2 AND photo=?3"
                },
                params![position as i64, album, id],
            )?;
        }
        tx.commit()?;
        Ok(json!({"id":album}))
    }
}
fn page(items: &mut Vec<Value>) -> Value {
    if items.len() > 100 {
        items.truncate(100);
        items.last().unwrap()["id"].clone()
    } else {
        Value::Null
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn convert_same_named_albums_without_merging_or_resurrecting() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("core");
        Core::initialize(&path)?;
        let mut core = Core::open(&path)?;
        core.claim("Photos", "alex", &core::token()?)?;
        core.member("bea", &core::token()?, false)?;
        Workspace::open(&core)?.save(&core)?;
        let catalog = Catalog::open(&core)?;
        let alex = Actor {
            user: "alex".into(),
            admin: true,
        };
        let bea = Actor {
            user: "bea".into(),
            admin: false,
        };
        let first = catalog.create_album(&alex, "Trips")?["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let second = catalog.create_album(&bea, " trips ")?["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let db = catalog.0.db()?;
        crate::workspace::write_queue::execute(&db,"INSERT INTO photo_shared VALUES('shared-test','x.jpg','x.jpg','','stamp','digest','photo','Family')",[])?;
        crate::workspace::write_queue::execute(&db,
            "INSERT INTO photo_shared_tags VALUES(?,'shared-test',1)",
            [&first],
        )?;
        catalog.migrate_spaces(&mut core)?;
        catalog.migrate_spaces(&mut core)?;
        assert!(!core.space_applies(&first, App::Files));
        assert!(core.space_applies(&first, App::Photos));
        assert!(core.member_of("alex", &first) && !core.member_of("bea", &first));
        assert!(core.member_of("bea", &second) && !core.member_of("alex", &second));
        let spaces = core.spaces("alex", true);
        let name = |id: &str| {
            spaces.iter().find(|s| s["id"] == id).unwrap()["name"]
                .as_str()
                .unwrap()
                .to_lowercase()
        };
        assert_ne!(name(&first), name(&second));
        assert_eq!(
            catalog
                .clone()
                .for_user(&core, "alex")
                .library_page("", "", "", &first)?["total"],
            1
        );
        assert!(
            catalog
                .clone()
                .for_user(&core, "bea")
                .library_page("", "", "", &first)
                .is_err()
        );
        core.delete_space("alex", &first)?;
        catalog.migrate_spaces(&mut core)?;
        assert!(!core.has_space(&first));
        assert_eq!(catalog.shared_page("", "", "")?["total"], 1);
        Ok(())
    }

    #[test]
    fn paginated_metadata_and_tied_album_positions_have_no_gaps() -> Result<()> {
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
        // Metadata-only fixtures: these paths deliberately have no originals.
        // Browsing must not open media or require a working decoder.
        let mut db = c.0.db()?;
        let tx = db.transaction()?;
        for n in 0..105 {
            tx.execute(
                "INSERT INTO photos_albums VALUES(?1,'alex',?2)",
                params![format!("album-{n:03}"), format!("Album {n}")],
            )?;
        }
        let mut expected_active = Vec::new();
        let mut expected_trash = Vec::new();
        for n in 0..205 {
            let file = format!("file-{n:03}");
            let photo = format!("photo-{n:03}");
            let blob = format!("blob-{n:03}");
            let trashed = [50, 100, 202].contains(&n);
            tx.execute(
                "INSERT INTO file_entries(id,owner,name,head,created) VALUES(?1,'alex',?2,1,0)",
                params![file, format!("fixture-{n}.jpg")],
            )?;
            tx.execute(
                "INSERT INTO file_blobs VALUES(?1,'fixture',?2,0,?3,0,'registered')",
                params![blob, format!("fixture-{n}.jpg"), "a".repeat(64)],
            )?;
            tx.execute(
                "INSERT INTO file_versions VALUES(?1,1,?2,?3,0)",
                params![file, blob, format!("fixture-{n}.jpg")],
            )?;
            tx.execute(
                "INSERT INTO photos_items VALUES(?1,'alex',?2,1,'photo',?3,'2026-12-19',?4)",
                params![photo, file, format!("Caption {n} café"), trashed],
            )?;
            // Every placement has the same position, including across page edges.
            tx.execute(
                "INSERT INTO photos_placements VALUES('album-000',?1,7,?2)",
                params![photo, format!("Placement {n}")],
            )?;
            if trashed {
                expected_trash.push(photo);
            } else {
                expected_active.push(photo);
            }
        }
        tx.commit()?;
        fn collect(mut fetch: impl FnMut(&str) -> Result<Value>) -> Result<Vec<String>> {
            let mut cursor = String::new();
            let mut ids = Vec::new();
            for _ in 0..5 {
                let page = fetch(&cursor)?;
                let items = page["items"].as_array().unwrap();
                assert!(items.len() <= 100);
                ids.extend(items.iter().map(|v| v["id"].as_str().unwrap().to_owned()));
                if page["next"].is_null() {
                    return Ok(ids);
                }
                let next = page["next"].as_str().unwrap();
                assert_ne!(next, cursor);
                assert_eq!(items.last().unwrap()["id"], next);
                cursor = next.to_owned();
            }
            anyhow::bail!("Pagination failed to terminate")
        }
        let albums = collect(|after| c.albums(&a, after))?;
        assert_eq!(
            albums,
            (0..105)
                .map(|n| format!("album-{n:03}"))
                .collect::<Vec<_>>()
        );
        assert_eq!(collect(|after| c.list(&a, after, false))?, expected_active);
        assert_eq!(collect(|after| c.list(&a, after, true))?, expected_trash);
        assert_eq!(
            collect(|after| c.album_items(&a, "album-000", after))?,
            expected_active
        );
        let files = collect(|after| c.files(&a, after))?;
        assert_eq!(
            files,
            (0..205).map(|n| format!("file-{n:03}")).collect::<Vec<_>>()
        );
        let before: (i64,String,i64)=db.query_row("SELECT COUNT(*),MIN(caption),SUM(position) FROM photos_placements WHERE album='album-000'",[],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
        assert_eq!(before, (205, "Placement 0".into(), 205 * 7));
        let first = c.album_items(&a, "album-000", "")?;
        assert_eq!(first["items"][0]["caption"], "Caption 0 café");
        assert_eq!(first["items"][0]["placement_caption"], "Placement 0");
        c.edit(&a, "photo-050", "Caption 50 café", "2026-12-19", false)?;
        let restored = collect(|after| c.album_items(&a, "album-000", after))?;
        let mut expected = expected_active;
        expected.push("photo-050".into());
        expected.sort();
        assert_eq!(restored, expected);
        let after: (i64,String,i64)=db.query_row("SELECT COUNT(*),MIN(caption),SUM(position) FROM photos_placements WHERE album='album-000'",[],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
        assert_eq!(before, after);
        assert_eq!(
            c.album_items(&a, "album-000", "photo-049")?["items"][0]["placement_caption"],
            "Placement 50"
        );
        Ok(())
    }
    #[test]
    fn album_mutations_preserve_originals_and_reject_stale_order() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("core");
        Core::initialize(&path)?;
        let core = Core::open(&path)?;
        let mut ws = Workspace::open(&core)?;
        ws.enabled.insert(App::Files);
        ws.save(&core)?;
        let a = Actor {
            user: "alex".into(),
            admin: true,
        };
        let b = Actor {
            user: "bea".into(),
            admin: true,
        };
        let files = large_files::Catalog::open(&core)?;
        let c = Catalog::open(&core)?;
        let mut ids = Vec::new();
        let mut originals = Vec::new();
        for name in ["first.jpg", "second.jpg"] {
            let job = files.begin(
                &a,
                &large_files::Begin {
                    operation: core::token()?,
                    name: name.into(),
                    size: 3,
                    ..Default::default()
                },
                false,
            )?;
            files.append(&a, &job.id, 0, b"abc")?;
            files.prepare_verify(&a, &job.id)?;
            let (root, file, hash, stamp) = files.verify(&a, &job.id, |_| Ok(()))?;
            files.complete(&a, &job.id, &root, &file, &hash, stamp)?;
            let job = files.get_job(&a, &job.id)?;
            ids.push(
                c.attach(&a, &job.file, 1, "photo")?["id"]
                    .as_str()
                    .unwrap()
                    .to_owned(),
            );
            originals.push(job.file);
        }
        let album = c.create_album(&a, "Family")?["id"]
            .as_str()
            .unwrap()
            .to_owned();
        c.place(&a, &album, &ids[0], 10, "first caption")?;
        c.place(&a, &album, &ids[1], 20, "second caption")?;
        assert_eq!(c.albums(&b, "")?["items"], json!([]));
        assert!(c.album_items(&b, &album, "").is_err());
        assert!(c.rename_album(&b, &album, "No").is_err());
        assert!(c.delete_album(&b, &album).is_err());
        let reverse = vec![ids[1].clone(), ids[0].clone()];
        assert!(c.reorder(&a, &album, &reverse, &ids).is_err());
        assert!(
            c.reorder(&a, &album, &ids, &[ids[0].clone(), ids[0].clone()])
                .is_err()
        );
        assert_eq!(c.album_items(&a, &album, "")?["items"][0]["position"], 10);
        c.reorder(&a, &album, &ids, &reverse)?;
        let page = c.album_items(&a, &album, "")?;
        assert_eq!(page["items"][0]["id"], ids[1]);
        assert_eq!(page["items"][1]["placement_caption"], "first caption");
        assert_eq!(
            c.album_items(&a, &album, &ids[1])?["items"][0]["id"],
            ids[0]
        );
        c.edit(&a, &ids[1], "", "", true)?;
        assert_eq!(
            c.album_items(&a, &album, "")?["items"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        c.edit(&a, &ids[1], "", "", false)?;
        assert_eq!(
            c.album_items(&a, &album, "")?["items"][0]["placement_caption"],
            "second caption"
        );
        c.rename_album(&a, &album, "Renamed")?;
        assert_eq!(c.albums(&a, "")?["items"][0]["title"], "Renamed");
        c.remove_placement(&a, &album, &ids[0])?;
        assert_eq!(
            c.album_items(&a, &album, "")?["items"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        let shared = c.clone().with_shared_albums(true);
        let tag = "shared-test".to_owned();
        c.0.db()?.execute("INSERT INTO photo_shared VALUES('shared-test','a.jpg','a.jpg','','stamp','digest','photo','Family')",[])?;
        let both = vec![ids[1].clone(), tag.clone()];
        assert!(c.tag_photos(&a, &album, &both, false).is_err());
        assert!(shared.tag_photos(&b, &album, &both, false).is_err());
        assert_eq!(shared.tag_photos(&a, &album, &both, false)?["changed"], 1);
        assert_eq!(shared.tag_photos(&a, &album, &both, false)?["changed"], 0);
        assert_eq!(shared.albums(&a, "")?["items"][0]["count"], 2);
        assert_eq!(c.albums(&a, "")?["items"][0]["count"], 1);
        assert_eq!(
            c.album_items(&a, &album, "")?["items"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            shared.album_items(&a, &album, &ids[1])?["items"][0]["id"],
            tag
        );
        c.delete_album(&a, &album)?;
        assert_eq!(c.albums(&a, "")?["items"], json!([]));
        for id in ids {
            assert!(c.media(&a, &id).is_ok());
        }
        for file in originals {
            assert_eq!(files.content(&a, &file, 1)?.1.size, 3);
        }
        Ok(())
    }
}
