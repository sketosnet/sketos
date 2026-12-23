//! Bounded groups of new scan files. Every rename has a durable recovery
//! record before touching originals. No SQLite transaction spans NAS I/O.
use super::*;
use std::collections::BTreeSet;
use std::time::{Duration, Instant};

const LIMIT: usize = 10;
const MAX_WAIT: Duration = Duration::from_secs(3);

enum Change {
    Add {
        id: String,
        captured: String,
        kind: String,
        identifier: String,
        detail: Value,
        location: places::Index,
        pixels: Option<Vec<u8>>,
    },
    Duplicate {
        path: String,
        stamp: String,
        id: String,
    },
}

pub(super) struct Plan {
    src: String,
    dst: String,
    stamp: String,
    hash: String,
    bytes: i64,
    change: Change,
}
impl Plan {
    fn duplicate(&self) -> bool {
        matches!(self.change, Change::Duplicate { .. })
    }
    fn keeper(&self) -> (&str, &str) {
        match &self.change {
            Change::Duplicate { path, stamp, .. } => (path, stamp),
            _ => ("", ""),
        }
    }
    fn validate_catalog(&self, db: &Connection, prefix: &str) -> Result<()> {
        ensure!(
            !db.query_row(
                "SELECT EXISTS(SELECT 1 FROM photo_shared WHERE path IN (?1,?2))
             OR EXISTS(SELECT 1 FROM file_blobs WHERE root='originals' AND
                 (path=?3 COLLATE NOCASE OR path=?4 COLLATE NOCASE))",
                params![
                    self.src,
                    self.dst,
                    join(prefix, &self.src),
                    join(prefix, &self.dst)
                ],
                |r| r.get::<_, bool>(0)
            )?,
            "Scan path was registered during preparation"
        );
        if let Change::Duplicate { id, path, stamp } = &self.change {
            ensure!(
                db.query_row(
                    "SELECT EXISTS(SELECT 1 FROM photo_shared WHERE id=?1 AND path=?2
                  AND stamp=?3 AND digest=?4 AND space='Family' AND kind<>'sidecar')",
                    params![id, path, stamp, self.hash],
                    |r| r.get::<_, bool>(0)
                )?,
                "Duplicate keeper changed"
            );
        }
        Ok(())
    }
}

/// A file that made no filesystem or photo-catalog changes still needs a
/// durable job checkpoint. The failure list and progress commit together.
pub(super) struct Outcome {
    pub path: String,
    pub bytes: i64,
    pub failed: bool,
    pub previously_deleted: bool,
}
pub(super) fn flush_outcomes(
    db: &Connection,
    job: &str,
    outcomes: &mut Vec<Outcome>,
) -> Result<()> {
    if outcomes.is_empty() {
        return Ok(());
    }
    let _operation = crate::workspace::write_queue::operation("Photos · Save scan progress for restart");
    let tx = crate::workspace::write_queue::transaction(db)?;
    for outcome in outcomes.iter() {
        tx.execute(
            "INSERT OR REPLACE INTO shared_scan_outcomes VALUES(?,?,?)",
            params![
                job,
                outcome.path,
                if outcome.failed { "error" } else if outcome.previously_deleted { "previously-deleted" } else { "skipped" }
            ],
        )?;
        tx.execute(
            "INSERT OR REPLACE INTO shared_scan_sizes VALUES(?,?,?)",
            params![job, outcome.path, outcome.bytes],
        )?;
        if outcome.failed {
            tx.execute(
                "INSERT OR IGNORE INTO shared_failures VALUES(?,?)",
                params![job, outcome.path],
            )?;
        }
        ensure!(
            tx.execute(
                "UPDATE shared_scan_paths SET done=1 WHERE job=? AND path=? AND done=0",
                params![job, outcome.path]
            )? == 1,
            "Scan checkpoint changed"
        );
    }
    tx.commit()?;
    outcomes.clear();
    Ok(())
}

#[derive(Default)]
pub(super) struct Counts {
    pub processed: usize,
    pub added: i64,
    pub moved: i64,
    pub duplicates: i64,
    pub bytes: i64,
    pub deleted: i64,
}
impl Counts {
    fn record(&mut self, p: &Plan) {
        self.processed += 1;
        self.bytes += p.bytes;
        if p.duplicate() {
            self.duplicates += 1;
            self.deleted += p.bytes;
        } else {
            self.added += 1;
            self.moved += i64::from(p.src != p.dst);
        }
    }
}

#[derive(Default)]
pub(super) struct Batch {
    items: Vec<Plan>,
    started: Option<Instant>,
}
impl Batch {
    pub fn empty(&self) -> bool {
        self.items.is_empty()
    }
    pub fn ready(&self) -> bool {
        self.items.len() >= LIMIT
            || self.started.is_some_and(|t| t.elapsed() >= MAX_WAIT)
            || (!self.empty() && crate::workspace::write_queue::pending() > 0)
    }
    pub fn push(&mut self, plan: Plan) {
        self.started.get_or_insert_with(Instant::now);
        self.items.push(plan);
    }

    /// Only independent, unregistered media enters the group. Existing records,
    /// sidecars and in-group exact matches use the established single-file path.
    pub fn prepare(
        &self,
        db: &Connection,
        root: &File,
        config: &Naming,
        path: &str,
        prepared: &mut Option<MetadataRead>,
    ) -> Result<Option<Plan>> {
        let (parent, name) = split(path);
        let from = open_folder(root, parent)?;
        let mut file = open_file(&from, name, false, false)?;
        let before = stamp(&file)?;
        let bytes = i64::try_from(file.metadata()?.len())?;
        let (fields, prefetched) = match prepared.take().and_then(|r| r.finish(&before)) {
            Some(r) => (r.fields, r.digest),
            None => (metadata::import_fields(file.try_clone()?)?, None),
        };
        let (captured, kind, identifier, screenshot, location) = fields;
        let hash = match prefetched {
            Some(hash) => hash,
            None => digest(&mut file)?,
        };
        if config.delete_duplicates {
            if self.items.iter().any(|p| p.hash == hash) {
                return Ok(None);
            }
            let mut q = db.prepare_cached(
                "SELECT path,stamp,id FROM photo_shared
                WHERE digest=? AND space='Family' AND kind<>'sidecar'",
            )?;
            for row in q.query_map([&hash], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })? {
                let (keeper, expected, id) = row?;
                if matches_original(root, &keeper, &expected, &mut file).unwrap_or(false) {
                    ensure!(stamp(&file)? == before, "File changed during preparation");
                    return Ok(Some(Plan {
                        src: path.into(),
                        dst: join(parent, &format!(".duplicate-{}", core::token()?)),
                        stamp: before,
                        hash,
                        bytes,
                        change: Change::Duplicate {
                            path: keeper,
                            stamp: expected,
                            id,
                        },
                    }));
                }
            }
        }
        if !config.reimport_deleted && previously_deleted(db,"Family",&hash)? {
            return Ok(None);
        }
        let pixels = if kind == "photo" {
            sample(&file).ok()
        } else {
            None
        };
        let (dir, _) = config.target(name, &captured, 0)?;
        ensure!(!private_folder(&dir), "Reserved folder");
        // Planning must not create directories. A missing destination is
        // available, and publication creates it after rechecking access.
        let dest = match open_folder(root, &dir) {
            Ok(dest) => Some(dest),
            Err(error)
                if error.downcast_ref::<rustix::io::Errno>() == Some(&rustix::io::Errno::NOENT) =>
            {
                None
            }
            Err(error) => return Err(error),
        };
        for n in 0..10000 {
            let (_, target) = config.target(name, &captured, n)?;
            let next = join(&dir, &target);
            if path != next {
                if self.items.iter().any(|p| p.dst.eq_ignore_ascii_case(&next))
                    || db.query_row(
                        "SELECT EXISTS(SELECT 1 FROM photo_shared WHERE path=?)",
                        [&next],
                        |r| r.get::<_, bool>(0),
                    )?
                {
                    continue;
                }
                if let Some(dest) = &dest {
                    match rustix::fs::statat(dest, &*target, AtFlags::SYMLINK_NOFOLLOW) {
                        Ok(_) => continue,
                        Err(rustix::io::Errno::NOENT) => {}
                        Err(e) => return Err(e.into()),
                    }
                }
            }
            ensure!(stamp(&file)? == before, "File changed during preparation");
            return Ok(Some(Plan {
                src: path.into(),
                dst: next,
                stamp: before,
                hash,
                bytes,
                change: Change::Add {
                    id: format!("shared-{}", core::token()?),
                    captured,
                    kind,
                    identifier,
                    location,
                    pixels,
                    detail: if screenshot {
                        json!({"screenshot":true})
                    } else {
                        Value::Null
                    },
                },
            }));
        }
        anyhow::bail!("too many collisions")
    }

    /// Recover any incomplete group before returning paths for ordinary retry.
    /// Already-committed paths are counted exactly once.
    pub fn flush<G>(
        &mut self,
        catalog: &Catalog,
        db: &Connection,
        root: &File,
        volume: &File,
        prefix: &str,
        job: &str,
        authorize: &impl Fn() -> Result<G>,
    ) -> Result<(Counts, Vec<String>)> {
        let items = std::mem::take(&mut self.items);
        self.started = None;
        let mut counts = Counts::default();
        if items.is_empty() {
            return Ok((counts, vec![]));
        }
        if let Err(error) = Self::publish(&items, catalog, db, root, volume, prefix, job, authorize)
        {
            catalog.recover_photo_change()?;
            if super::super::database_busy(&error) {
                return Err(error);
            }
            drop(authorize()?);
            crate::diagnostics::write(
                "media",
                "WARN",
                format_args!("Photo batch recovered, retrying individual files: {error:#}"),
            );
            let mut retry = vec![];
            for plan in items {
                if db.query_row(
                    "SELECT done FROM shared_scan_paths WHERE job=? AND path=?",
                    params![job, plan.src],
                    |r| r.get::<_, bool>(0),
                )? {
                    counts.record(&plan);
                } else {
                    retry.push(plan.src);
                }
            }
            return Ok((counts, retry));
        }
        for plan in &items {
            counts.record(plan);
        }
        Ok((counts, vec![]))
    }

    fn publish<G>(
        items: &[Plan],
        catalog: &Catalog,
        db: &Connection,
        root: &File,
        volume: &File,
        prefix: &str,
        job: &str,
        authorize: &impl Fn() -> Result<G>,
    ) -> Result<()> {
        drop(authorize()?);
        catalog.check_root("originals", volume)?;
        for p in items {
            ensure!(
                stamp(&open_file(root, &p.src, false, false)?)? == p.stamp,
                "Source changed"
            );
        }
        let targets: BTreeSet<_> = items
            .iter()
            .filter(|p| p.src != p.dst && !p.duplicate())
            .map(|p| split(&p.dst).0)
            .filter(|dir| !dir.is_empty())
            .collect();
        for dir in targets {
            subdir(root, dir, true)?;
        }
        // Compute visual suggestions without holding the writer. Include
        // earlier samples in this batch just as they would have been visible
        // to the old per-photo search within the publication transaction.
        let mut matches: Vec<Option<VisualMatch>> = Vec::with_capacity(items.len());
        for (index, plan) in items.iter().enumerate() {
            let matched = if let Change::Add { id, pixels: Some(bytes), .. } = &plan.change {
                let mut matched = find_sample_match(db, id, bytes)?;
                for (earlier, previous) in items[..index].iter().zip(&matches) {
                    if let (Change::Add { id, pixels: Some(candidate), .. }, Some(previous)) = (&earlier.change, previous) {
                        matched.consider(id, previous.mean, bytes, candidate);
                    }
                }
                Some(matched)
            } else {
                None
            };
            matches.push(matched);
        }
        // One durable write-ahead description for all the moves.
        {
            let _operation = crate::workspace::write_queue::operation("Photos · Record planned file moves for recovery");
            let tx = crate::workspace::write_queue::transaction(db)?;
            ensure!(
                !tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM shared_changes) OR
                EXISTS(SELECT 1 FROM shared_batch_changes)",
                    [],
                    |r| r.get::<_, bool>(0)
                )?,
                "Previous scan changes require recovery"
            );
            for p in items {
                p.validate_catalog(&tx, prefix)?;
                if p.src != p.dst {
                    let (keeper, expected) = p.keeper();
                    tx.execute(
                        "INSERT INTO shared_batch_changes VALUES(?,?,?,0,?,?)",
                        params![p.src, p.dst, p.stamp, keeper, expected],
                    )?;
                }
            }
            tx.commit()?;
        }
        let mut dirs = BTreeSet::new();
        for p in items {
            if p.src != p.dst {
                drop(authorize()?);
                catalog.check_root("originals", volume)?;
                let (parent, name) = split(&p.src);
                let (target_dir, target) = split(&p.dst);
                let from = open_folder(root, parent)?;
                let dest = open_folder(root, target_dir)?;
                ensure!(
                    stamp(&open_file(&from, name, false, false)?)? == p.stamp,
                    "Source changed"
                );
                renameat_with(&from, name, &dest, target, RenameFlags::NOREPLACE)?;
                dirs.insert(parent);
                dirs.insert(target_dir);
            }
            ensure!(
                stamp(&open_file(root, &p.dst, false, false)?)? == p.stamp,
                "Destination changed"
            );
            if let Change::Duplicate {
                path,
                stamp: expected,
                ..
            } = &p.change
            {
                ensure!(
                    stamp(&open_file(root, path, false, false)?)? == *expected,
                    "Duplicate keeper changed"
                );
            }
        }
        for dir in &dirs {
            files::sync_storage_directory_fd(&open_folder(root, dir)?)?;
        }
        drop(authorize()?);
        catalog.check_root("originals", volume)?;
        // Publish catalog metadata, source aliases and checkpoints together.
        // All slow filesystem I/O is outside this writer transaction.
        {
            let _operation = crate::workspace::write_queue::operation("Photos · Save imported photos and scan progress");
            let tx = crate::workspace::write_queue::transaction(db)?;
            for (p, matched) in items.iter().zip(&matches) {
                tx.phase("Checking catalog paths");
                p.validate_catalog(&tx, prefix)?;
                tx.phase("Saving photo metadata and source names");
                let (parent, name) = split(&p.src);
                let scope = format!("folder:{parent}");
                match &p.change {
                    Change::Add {
                        id,
                        captured,
                        kind,
                        identifier,
                        detail,
                        location,
                        pixels,
                    } => {
                        tx.execute("INSERT INTO photo_shared(id,path,source,captured,stamp,digest,kind,space)
                            VALUES(?,?,?,?,?,?,?,'Family')",params![id,p.dst,name,captured,p.stamp,p.hash,kind])?;
                        source(&tx, id, &scope, name)?;
                        tx.phase("Saving GPS, camera and EXIF metadata");
                        places::index(&tx, &p.hash, location)?;
                        if let (Some(bytes), Some(matched)) = (pixels, matched) {
                            tx.phase("Saving visual duplicate suggestion");
                            save_sample(&tx, id, bytes, matched)?;
                        }
                        tx.phase("Saving capture metadata");
                        tx.execute(
                            "INSERT INTO shared_capture VALUES(?,?,?)",
                            params![id, identifier, detail.to_string()],
                        )?;
                    }
                    Change::Duplicate { id, .. } => source(&tx, id, &scope, name)?,
                }
                tx.phase("Saving scan checkpoint");
                tx.execute(
                    "INSERT OR REPLACE INTO shared_scan_sizes VALUES(?,?,?)",
                    params![job, p.src, p.bytes],
                )?;
                ensure!(tx.execute("UPDATE shared_scan_paths SET done=1,added=?,moved=?,duplicate=? WHERE job=? AND path=? AND done=0",
                    params![!p.duplicate(),!p.duplicate()&&p.src!=p.dst,p.duplicate(),job,p.src])?==1,
                    "Scan checkpoint changed");
                if p.duplicate() {
                    tx.execute(
                        "UPDATE shared_batch_changes SET committed=1 WHERE src=?",
                        [&p.src],
                    )?;
                } else {
                    tx.execute("DELETE FROM shared_batch_changes WHERE src=?", [&p.src])?;
                }
            }
            tx.commit()?;
        }
        // Staged duplicates can be removed after the commit; a crash before
        // cleanup leaves a committed intent that verifies both copies again.
        let mut duplicate_dirs = BTreeSet::new();
        for p in items.iter().filter(|p| p.duplicate()) {
            let (parent, name) = split(&p.dst);
            let from = open_folder(root, parent)?;
            ensure!(
                stamp(&open_file(&from, name, false, false)?)? == p.stamp,
                "Staged duplicate changed"
            );
            let (keeper, expected) = p.keeper();
            ensure!(
                stamp(&open_file(root, keeper, false, false)?)? == expected,
                "Duplicate keeper changed"
            );
            rustix::fs::unlinkat(&from, name, AtFlags::empty())?;
            duplicate_dirs.insert(parent);
        }
        for dir in duplicate_dirs {
            files::sync_storage_directory_fd(&open_folder(root, dir)?)?;
        }
        if items.iter().any(Plan::duplicate) {
            crate::workspace::write_queue::execute(
                db,
                "DELETE FROM shared_batch_changes WHERE committed=1",
                [],
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interrupted_inventory_is_relisted_and_skipped_files_checkpointed() -> Result<()> {
        let t = tempfile::tempdir()?;
        let core_path = t.path().join("core");
        Core::initialize(&core_path)?;
        let mut core = Core::open(&core_path)?;
        core.claim("Fixture", "owner", &core::token()?)?;
        let mut ws = Workspace::open(&core)?;
        ws.enabled.insert(App::Photos);
        ws.save(&core)?;
        let c = Catalog::open(&core)?;
        let (_, root) = c.photo_root()?;
        let path = core_path.join("Data/Photos/Drop");
        std::fs::create_dir_all(&path)?;
        std::fs::write(path.join("known.mov"), b"unchanged fixture")?;
        let before = stamp(&open_file(&root, "Drop/known.mov", false, false)?)?;
        let db = c.0.db()?;
        db.execute("INSERT INTO photo_shared VALUES('shared-known','Drop/known.mov','known.mov','',?,'digest','video','Family')",[before])?;
        db.execute(
            "INSERT INTO shared_capture VALUES('shared-known','','null')",
            [],
        )?;
        let job = c.enqueue_photo("scan", "Drop", "owner")?;
        let id = job["id"].as_str().unwrap();
        db.execute("INSERT INTO shared_scan_inventory VALUES(?,0)", [id])?;
        db.execute(
            "INSERT INTO shared_scan_paths(job,ordinal,path) VALUES(?,0,'Drop/incomplete.mov')",
            [id],
        )?;
        let scan = c.scan_with_progress("Drop", None, id, || Ok(()), |_| true)?;
        assert_eq!(scan["total"], 1);
        assert_eq!(scan["skipped"], 1);
        assert_eq!(scan["failed"], 0);
        assert_eq!(
            db.query_row(
                "SELECT done FROM shared_scan_paths WHERE job=? AND path='Drop/known.mov'",
                [id],
                |r| r.get::<_, i64>(0)
            )?,
            1
        );
        drop(db);
        drop(c);
        let c = Catalog::open(&core)?;
        let resumed = c.scan_with_progress("Drop", None, id, || Ok(()), |_| true)?;
        assert_eq!(resumed["processed"], 1);
        assert_eq!(resumed["skipped"], 1);
        assert_eq!(resumed["failed"], 0);
        Ok(())
    }

    #[test]
    fn mixed_batch_publication_and_recovery_preserve_originals() -> Result<()> {
        let t = tempfile::tempdir()?;
        let core_path = t.path().join("core");
        Core::initialize(&core_path)?;
        let mut core = Core::open(&core_path)?;
        core.claim("Fixture", "owner", &core::token()?)?;
        let mut ws = Workspace::open(&core)?;
        ws.enabled.insert(App::Photos);
        ws.save(&core)?;
        let c = Catalog::open(&core)?;
        let (volume, root) = c.photo_root()?;
        let db = c.0.db()?;
        let path = core_path.join("Data/Photos");
        std::fs::create_dir_all(path.join("Drop"))?;
        std::fs::create_dir_all(path.join("2024"))?;
        for (name, bytes) in [
            ("keeper.jpg", b"same".as_slice()),
            ("Drop/copy.jpg", b"same"),
            ("Drop/new.jpg", b"new"),
        ] {
            std::fs::write(path.join(name), bytes)?;
        }
        let keeper = stamp(&open_file(&root, "keeper.jpg", false, false)?)?;
        let hash = digest(&mut open_file(&root, "keeper.jpg", false, false)?)?;
        db.execute("INSERT INTO photo_shared VALUES('shared-keeper','keeper.jpg','keeper.jpg','',?,?,'photo','Family')",
            params![keeper,hash])?;
        for (ordinal, name) in ["Drop/new.jpg", "Drop/copy.jpg"].into_iter().enumerate() {
            db.execute(
                "INSERT INTO shared_scan_paths(job,ordinal,path) VALUES('job',?,?)",
                params![ordinal as i64, name],
            )?;
        }

        let add_plan = || -> Result<Plan> {
            let mut input = open_file(&root, "Drop/new.jpg", false, false)?;
            Ok(Plan {
                src: "Drop/new.jpg".into(),
                dst: "2024/new.jpg".into(),
                stamp: stamp(&input)?,
                hash: digest(&mut input)?,
                bytes: 3,
                change: Change::Add {
                    id: "shared-new".into(),
                    captured: "2024-01-01 00:00:00".into(),
                    kind: "photo".into(),
                    identifier: "".into(),
                    detail: Value::Null,
                    location: places::Index::default(),
                    pixels: None,
                },
            })
        };
        let duplicate_plan = || -> Result<Plan> {
            let mut input = open_file(&root, "Drop/copy.jpg", false, false)?;
            Ok(Plan {
                src: "Drop/copy.jpg".into(),
                dst: "Drop/.duplicate-test".into(),
                stamp: stamp(&input)?,
                hash: digest(&mut input)?,
                bytes: 4,
                change: Change::Duplicate {
                    id: "shared-keeper".into(),
                    path: "keeper.jpg".into(),
                    stamp: keeper.clone(),
                },
            })
        };
        // An interruption during the second move must roll back the whole
        // unpublished batch, including the first file's already-completed move.
        let mut b = Batch::default();
        b.push(add_plan()?);
        b.push(duplicate_plan()?);
        let calls = std::cell::Cell::new(0);
        let (counts, retry) = b.flush(&c, &db, &root, &volume, "Photos", "job", &|| {
            let n = calls.get() + 1;
            calls.set(n);
            ensure!(n != 3, "simulated interruption");
            Ok(())
        })?;
        assert_eq!(counts.processed, 0);
        assert_eq!(retry, vec!["Drop/new.jpg", "Drop/copy.jpg"]);
        assert_eq!(std::fs::read(path.join("Drop/new.jpg"))?, b"new");
        assert_eq!(std::fs::read(path.join("Drop/copy.jpg"))?, b"same");
        assert!(!path.join("2024/new.jpg").exists());
        assert_eq!(
            db.query_row(
                "SELECT sum(done) FROM shared_scan_paths WHERE job='job'",
                [],
                |r| r.get::<_, i64>(0)
            )?,
            0
        );
        assert_eq!(
            db.query_row("SELECT count(*) FROM shared_batch_changes", [], |r| r
                .get::<_, i64>(0))?,
            0
        );
        // Both files are published together when retried.
        b.push(add_plan()?);
        b.push(duplicate_plan()?);
        let (counts, retry) = b.flush(&c, &db, &root, &volume, "Photos", "job", &|| Ok(()))?;
        assert!(retry.is_empty());
        assert_eq!(
            (
                counts.processed,
                counts.added,
                counts.moved,
                counts.duplicates,
                counts.bytes,
                counts.deleted
            ),
            (2, 1, 1, 1, 7, 4)
        );
        assert_eq!(std::fs::read(path.join("2024/new.jpg"))?, b"new");
        assert_eq!(std::fs::read(path.join("keeper.jpg"))?, b"same");
        assert!(!path.join("Drop/copy.jpg").exists());
        assert!(!path.join("Drop/.duplicate-test").exists());
        assert_eq!(
            db.query_row(
                "SELECT sum(done) FROM shared_scan_paths WHERE job='job'",
                [],
                |r| r.get::<_, i64>(0)
            )?,
            2
        );
        assert_eq!(
            db.query_row("SELECT count(*) FROM shared_batch_changes", [], |r| r
                .get::<_, i64>(0))?,
            0
        );

        // A separately persisted committed duplicate intent survives reopening.
        let staged = "Drop/.duplicate-restart";
        std::fs::write(path.join(staged), b"same")?;
        let staged_stamp = stamp(&open_file(&root, staged, false, false)?)?;
        db.execute(
            "INSERT INTO shared_batch_changes VALUES('Drop/another.jpg',?,?,1,'keeper.jpg',?)",
            params![staged, staged_stamp, keeper],
        )?;
        drop(db);
        drop(c);
        let c = Catalog::open(&core)?;
        c.recover_photo_change()?;
        assert!(!path.join(staged).exists());
        assert_eq!(std::fs::read(path.join("keeper.jpg"))?, b"same");
        Ok(())
    }
}
