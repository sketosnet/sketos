// Durable requests are bound to the library, administrator and import settings.
// Never persist the user's login token.
use super::*;

pub(crate) const SCHEMA:&str="
CREATE TABLE IF NOT EXISTS shared_jobs(seq INTEGER PRIMARY KEY, kind TEXT UNIQUE, id TEXT UNIQUE, owner TEXT, folder TEXT, config TEXT, active INTEGER, status TEXT, removed INTEGER DEFAULT 0, recovered INTEGER DEFAULT 0);
CREATE TABLE IF NOT EXISTS shared_scan_paths(job TEXT, ordinal INTEGER, path TEXT, done INTEGER DEFAULT 0, added INTEGER DEFAULT 0, moved INTEGER DEFAULT 0, duplicate INTEGER DEFAULT 0, PRIMARY KEY(job,path));
CREATE TABLE IF NOT EXISTS shared_scan_sizes(job TEXT,path TEXT,bytes INTEGER NOT NULL,PRIMARY KEY(job,path),FOREIGN KEY(job,path) REFERENCES shared_scan_paths(job,path) ON DELETE CASCADE);
CREATE TABLE IF NOT EXISTS shared_changes(slot INTEGER PRIMARY KEY CHECK(slot=1), src TEXT, dst TEXT, stamp TEXT, committed INTEGER, keeper TEXT, expected TEXT);
";
pub(crate) const BATCH_MIGRATION: &str = "
CREATE TABLE IF NOT EXISTS shared_batch_changes(
    src TEXT PRIMARY KEY,dst TEXT UNIQUE NOT NULL,stamp TEXT NOT NULL,
    committed INTEGER NOT NULL,keeper TEXT NOT NULL,expected TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS shared_scan_inventory(job TEXT PRIMARY KEY,complete INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS shared_scan_outcomes(job TEXT,path TEXT,result TEXT NOT NULL,
    PRIMARY KEY(job,path),FOREIGN KEY(job,path) REFERENCES shared_scan_paths(job,path) ON DELETE CASCADE
);";
pub(crate) const FILE_WINDOW_MIGRATION: &str =
    "CREATE INDEX IF NOT EXISTS shared_scan_order ON shared_scan_paths(job,ordinal);";
pub(crate) const QUEUE_MIGRATION: &str = "
ALTER TABLE shared_jobs RENAME TO shared_jobs_old;
CREATE TABLE shared_jobs(seq INTEGER PRIMARY KEY, kind TEXT, id TEXT UNIQUE, owner TEXT, folder TEXT, config TEXT, active INTEGER, status TEXT, removed INTEGER DEFAULT 0, recovered INTEGER DEFAULT 0);
INSERT INTO shared_jobs SELECT * FROM shared_jobs_old;
DROP TABLE shared_jobs_old;
CREATE INDEX shared_jobs_active ON shared_jobs(active,seq);
";
fn archive_cleanup(db: &Connection, at: u64) -> Result<()> {
    crate::workspace::write_queue::execute(&db,"INSERT OR IGNORE INTO app_activity(id,at,title,state,removed,bytes)
        SELECT 'cleanup:'||id,?,'Exact duplicate cleanup',json_extract(status,'$.state'),
        coalesce(json_extract(status,'$.removed'),removed),coalesce(json_extract(status,'$.bytes'),recovered)
        FROM shared_jobs WHERE kind='cleanup' AND active=0",[at as i64])?;
    Ok(())
}
impl Catalog {
    fn job_config(&self) -> Result<(String, bool)> {
        let rules = self.naming()?;
        Ok((
            serde_json::to_string(&(self.0.photos_folder()?, &rules))?,
            rules.delete_duplicates,
        ))
    }
    pub fn enqueue_photo(&self, kind: &str, folder: &str, owner: &str) -> Result<Value> {
        ensure!(
            matches!(kind, "scan" | "cleanup") && relative(folder),
            "invalid job"
        );
        let (_, root) = self.photo_root()?;
        open_folder(&root, folder)?;
        let db = self.0.db()?;
        let id = core::token()?;
        let mut job = json!({"id":id,"state":"queued","folder":folder,"active":true,"removed":0,"bytes":0,"skipped":0});
        let (config, deletion) = self.job_config()?;
        if kind == "scan" {
            job["delete_duplicates"] = json!(deletion);
        }
        let tx = crate::workspace::write_queue::transaction(&db)?;
        if let Some(raw) = tx.query_row("SELECT status FROM shared_jobs WHERE kind=? AND active=1 AND (kind='cleanup' OR folder=?) ORDER BY seq LIMIT 1",[kind,folder],|r|r.get::<_,String>(0)).optional()? {
            return Ok(serde_json::from_str(&raw)?);
        }
        // Older builds only retained the most recent cleanup, without a timestamp.
        if kind == "cleanup" {
            archive_cleanup(&tx, 0)?;
        }
        tx.execute("DELETE FROM shared_jobs WHERE kind=? AND active=0", [kind])?;
        tx.execute("INSERT INTO shared_jobs(kind,id,owner,folder,config,active,status) VALUES(?,?,?,?,?,1,?)",params![kind,id,owner,folder,config,job.to_string()])?;
        if kind == "scan" {
            tx.execute("INSERT INTO shared_imports(job,started,label,upload,state,summary) VALUES(?,strftime('%s','now'),?,0,'queued','{}')",[&id,folder])?;
            tx.execute(
                "INSERT INTO shared_import_rules VALUES(?,json_extract(?,'$[1]'))",
                params![id, config],
            )?;
        }
        tx.commit()?;
        Ok(job)
    }
    pub fn resume_photo(&self, id: &str, owner: &str) -> Result<Value> {
        let db = self.0.db()?;
        let (folder, rules): (String, Option<String>) = db.query_row("SELECT label,rules FROM shared_imports LEFT JOIN shared_import_rules USING(job) WHERE job=? AND upload=0 AND state IN ('interrupted','stopped')",[id],|r|Ok((r.get(0)?,r.get(1)?))).optional()?.context("Scan is no longer stopped or interrupted")?;
        ensure!(
            relative(&folder) && !private_folder(&folder),
            "Invalid scan folder"
        );
        let (_, root) = self.photo_root()?;
        open_folder(&root, &folder)?;
        let naming = match rules {
            Some(raw) => serde_json::from_str::<Naming>(&raw)?,
            None => self.naming()?,
        };
        naming.validate()?;
        let config = serde_json::to_string(&(self.0.photos_folder()?, &naming))?;
        let job = json!({"id":id,"folder":folder,"state":"queued","active":true,"delete_duplicates":naming.delete_duplicates});
        let tx = crate::workspace::write_queue::transaction(&db)?;
        ensure!(!tx.query_row("SELECT EXISTS(SELECT 1 FROM shared_jobs WHERE active=1 AND kind='scan' AND (id=? OR folder=?))",[id,&folder],|r|r.get::<_,bool>(0))?,"Scan is already queued");
        tx.execute("DELETE FROM shared_jobs WHERE id=? AND active=0", [id])?;
        tx.execute("INSERT INTO shared_jobs(kind,id,owner,folder,config,active,status) VALUES('scan',?,?,?,?,1,?)",params![id,owner,folder,config,job.to_string()])?;
        let saved = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM shared_scan_paths WHERE job=?)",
            [id],
            |r| r.get::<_, bool>(0),
        )?;
        tx.execute("UPDATE shared_imports SET state='queued',started=strftime('%s','now'),seq=(SELECT max(seq)+1 FROM shared_imports),summary=CASE WHEN ? THEN summary ELSE '{}' END WHERE job=?",params![saved,id])?;
        tx.execute(
            "INSERT OR REPLACE INTO shared_import_rules VALUES(?,?)",
            params![id, serde_json::to_string(&naming)?],
        )?;
        tx.commit()?;
        Ok(job)
    }
    pub fn photo_status(&self, kind: &str) -> Result<Value> {
        let raw: Option<String> = self
            .0
            .db()?
            .query_row("SELECT status FROM shared_jobs WHERE kind=? ORDER BY active DESC,CASE WHEN active=1 THEN seq ELSE -seq END LIMIT 1", [kind], |r| {
                r.get(0)
            })
            .optional()?;
        Ok(if let Some(raw) = raw {
            serde_json::from_str(&raw)?
        } else {
            json!({"state":"idle"})
        })
    }
    pub fn photo_job_status(&self, kind: &str, id: &str) -> Result<Value> {
        let raw: String = self
            .0
            .db()?
            .query_row(
                "SELECT status FROM shared_jobs WHERE kind=? AND id=?",
                [kind, id],
                |r| r.get(0),
            )
            .optional()?
            .context("Unknown photo job")?;
        Ok(serde_json::from_str(&raw)?)
    }
    pub fn operation_jobs(&self) -> Result<Vec<(String, Value)>> {
        let db = self.0.db()?;
        let mut stmt = db.prepare("SELECT kind,status FROM shared_jobs ORDER BY seq")?;
        let mut items = Vec::new();
        for pair in stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
            let (kind, raw) = pair?;
            items.push((kind, serde_json::from_str(&raw)?));
        }
        Ok(items)
    }
    /// A bounded slice around the current scan path, read from the durable
    /// inventory and committed checkpoints without walking Originals.
    pub fn scan_file_window(&self, job: &str, current: &str) -> Result<Vec<Value>> {
        let db = self.0.db()?;
        let current: Option<i64> = db.query_row(
            "SELECT ordinal FROM shared_scan_paths WHERE job=? AND path=? AND done=0",
            params![job,current], |r|r.get(0),
        ).optional()?;
        let current = match current {
            Some(n) => Some(n),
            None => db.query_row(
                "SELECT min(ordinal) FROM shared_scan_paths WHERE job=? AND done=0",
                [job],|r|r.get(0))?,
        };
        let anchor = match current {
            Some(n) => n,
            None => db.query_row("SELECT coalesce(max(ordinal),0) FROM shared_scan_paths WHERE job=?",
                [job], |r|r.get(0))?,
        };
        let mut q = db.prepare("
            WITH earlier AS (
                SELECT ordinal,path,done,added,duplicate FROM shared_scan_paths
                WHERE job=?1 AND ordinal<?2 ORDER BY ordinal DESC LIMIT 50
            ), later AS (
                SELECT ordinal,path,done,added,duplicate FROM shared_scan_paths
                WHERE job=?1 AND ordinal>=?2 ORDER BY ordinal LIMIT 51
            ), window AS (SELECT * FROM earlier UNION ALL SELECT * FROM later)
            SELECT p.ordinal,p.path,p.done,p.added,p.duplicate,o.result,s.bytes
            FROM window p LEFT JOIN shared_scan_outcomes o ON o.job=?1 AND o.path=p.path
            LEFT JOIN shared_scan_sizes s ON s.job=?1 AND s.path=p.path
            ORDER BY p.ordinal")?;
        let rows = q.query_map(params![job,anchor], |r| {
            let id:i64 = r.get(0)?;
            let done:bool = r.get(2)?;
            let result = if !done {
                if current==Some(id) {"current"} else {"pending"}
            } else if r.get::<_,bool>(3)? {
                "added"
            } else if r.get::<_,bool>(4)? {
                "duplicate"
            } else if r.get::<_,Option<String>>(5)?.as_deref()==Some("error") {
                "error"
            } else {
                "skipped"
            };
            Ok(json!({"id":id,"path":r.get::<_,String>(1)?,"result":result,"bytes":r.get::<_,Option<i64>>(6)?}))
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }
    pub fn next_photo_job(&self) -> Result<Option<Value>> {
        let db = self.0.db()?;
        let mut stmt=db.prepare("SELECT id,kind,owner,folder,config,removed,recovered,status FROM shared_jobs WHERE active=1 ORDER BY seq LIMIT 1")?;
        let mut rows = stmt.query([])?;
        let Some(row) = rows.next()? else {
            return Ok(None);
        };
        let (folder, rules): (String, Naming) = serde_json::from_str(&row.get::<_, String>(4)?)?;
        rules.validate()?;
        let unchanged = folder == self.0.photos_folder()?;
        let status:Value=serde_json::from_str(&row.get::<_,String>(7)?)?;
        Ok(Some(
            json!({"id":row.get::<_,String>(0)?,"kind":row.get::<_,String>(1)?,"owner":row.get::<_,String>(2)?,"folder":row.get::<_,String>(3)?,"delete_duplicates":rules.delete_duplicates,"rules":rules,"unchanged":unchanged,"removed":row.get::<_,i64>(5)?,"bytes":row.get::<_,i64>(6)?,"total":status["total"],"shared":status["shared"]}),
        ))
    }
    pub fn cancel_photo_job(&self, id: &str, status: &Value) -> Result<()> {
        let db = self.0.db()?;
        let tx = crate::workspace::write_queue::transaction(&db)?;
        tx.execute(
            "UPDATE shared_jobs SET active=0,status=? WHERE id=?",
            params![status.to_string(), id],
        )?;
        if tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM shared_jobs WHERE kind='cleanup' AND id=?)",
            [id],
            |r| r.get::<_, bool>(0),
        )? {
            archive_cleanup(&tx, core::now())?;
        }
        tx.execute(
            "UPDATE shared_imports SET state='stopped' WHERE job=?",
            [id],
        )?;
        tx.commit()?;
        Ok(())
    }
    pub fn finish_photo_job(&self, id: &str, status: &Value) -> Result<()> {
        let db = self.0.db()?;
        let tx = crate::workspace::write_queue::transaction(&db)?;
        tx.execute(
            "UPDATE shared_jobs SET active=0,status=? WHERE id=?",
            params![status.to_string(), id],
        )?;
        if tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM shared_jobs WHERE kind='cleanup' AND id=?)",
            [id],
            |r| r.get::<_, bool>(0),
        )? {
            archive_cleanup(&tx, core::now())?;
        }
        if status["state"] != "interrupted" {
            tx.execute("DELETE FROM shared_scan_paths WHERE job=?", [id])?;
            tx.execute("DELETE FROM shared_scan_inventory WHERE job=?", [id])?;
        }
        if matches!(status["state"].as_str(), Some("stopped" | "interrupted")) {
            tx.execute(
                "UPDATE shared_imports SET state=? WHERE job=?",
                [status["state"].as_str().unwrap(), id],
            )?;
        }
        tx.commit()?;
        Ok(())
    }
    pub fn recover_photo_change(&self) -> Result<()> {
        let db = self.0.db()?;
        let mut pending = Vec::new();
        for (batch, table) in [(false, "shared_changes"), (true, "shared_batch_changes")] {
            let sql = format!("SELECT src,dst,stamp,committed,keeper,expected FROM {table}");
            let mut stmt = db.prepare(&sql)?;
            for row in stmt.query_map([], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?, r.get::<_, bool>(3)?,
                    r.get::<_, String>(4)?, r.get::<_, String>(5)?))
            })? {
                pending.push((batch, row?));
            }
        }
        for (batch, (src, dst, before, committed, keeper, expected)) in pending {
            self.recover_change(&src, &dst, &before, committed, &keeper, &expected)?;
            if batch {
                crate::workspace::write_queue::execute(&db,
                    "DELETE FROM shared_batch_changes WHERE src=?", [&src])?;
            } else {
                clear_change(&db)?;
            }
        }
        Ok(())
    }
    fn recover_change(&self, src: &str, dst: &str, before: &str, committed: bool,
        keeper: &str, expected: &str) -> Result<()> {
        let (volume, root) = self.photo_root()?;
        self.check_root("originals", &volume)?;
        ensure!(relative(&src) && !src.is_empty(), "invalid source");
        let (parent, name) = split(&dst);
        let dir = open_folder(&root, parent)?;
        let (old, original) = split(&src);
        let from = open_folder(&root, old)?;
        let exists = |dir: &File, name: &str| -> Result<bool> {
            match rustix::fs::statat(dir, name, AtFlags::SYMLINK_NOFOLLOW) {
                Ok(_) => Ok(true),
                Err(rustix::io::Errno::NOENT) => Ok(false),
                Err(e) => Err(e.into()),
            }
        };
        if committed {
            let purge=name.starts_with(".purge-")&&keeper.is_empty()&&expected.len()==64;
            ensure!((purge||name.starts_with(".duplicate-"))&&old==parent,"invalid stage");
            if exists(&dir, name)? {
                let mut staged = open_file(&dir, name, false, false)?;
                let current=stamp(&staged)?;
                let verified=(||->Result<bool>{
                    if purge {
                        // A purge receipt contains the original's digest. A
                        // NAS remount may change the stamp, but not its bytes.
                        return Ok(digest(&mut staged)?==expected&&stamp(&staged)?==current);
                    }
                    if current==before&&matches_original(&root,keeper,expected,&mut staged).unwrap_or(false){
                        return Ok(true);
                    }
                    // Revalidate against the keeper's catalog hash before
                    // comparing bytes if either filesystem identity changed.
                    let db=self.0.db()?;
                    let recorded:Option<String>=db.query_row("SELECT digest FROM photo_shared WHERE path=?",[keeper],|r|r.get(0)).optional()?;
                    let Some(recorded)=recorded.filter(|v|v.len()==64) else{return Ok(false)};
                    let mut original=open_file(&root,keeper,false,false)?;
                    let keeper_stamp=stamp(&original)?;
                    Ok(digest(&mut original)?==recorded&&stamp(&original)?==keeper_stamp
                        &&matches_original(&root,keeper,&keeper_stamp,&mut staged)?&&stamp(&staged)?==current)
                })().unwrap_or(false);
                if verified {
                    rustix::fs::unlinkat(&dir, name, AtFlags::empty())?;
                }else{
                    // The catalog commit cannot be replayed against a
                    // different file. Preserve the staged bytes visibly.
                    let extension=original.rsplit_once('.').map_or(String::new(),|(_,ext)|format!(".{ext}"));
                    let recovered=format!("Recovered-{}{extension}",core::token()?);
                    renameat_with(&dir,name,&from,&*recovered,RenameFlags::NOREPLACE)?;
                    crate::diagnostics::write("media","WARN",format_args!("Photo recovery preserved a staged file whose contents could not be verified"));
                }
            }
        } else if !exists(&from, original)? {
            if exists(&dir,name)? {
                // The rename was never committed. NAS remounts can change
                // inode identities. Restore the unregistered destination to
                // the vacant source name without overwriting anything, and
                // let the scanner hash it again. A registered destination is
                // retained in place, even when the old source is missing.
                let db=self.0.db()?;
                let tx=crate::workspace::write_queue::transaction(&db)?;
                let registered:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM photo_shared WHERE path=?) OR
                    EXISTS(SELECT 1 FROM file_blobs WHERE root='originals' AND path=? COLLATE NOCASE)",
                    params![dst,join(&self.0.photos_folder()?,dst)],|r|r.get(0))?;
                if !registered {
                    let changed=stamp(&open_file(&dir,name,false,false)?)?!=before;
                    renameat_with(&dir,name,&from,original,RenameFlags::NOREPLACE)?;
                    if changed {
                        crate::diagnostics::write("media","INFO",format_args!("Photo recovery restored a changed destination for hashing again"));
                    }
                }else{
                    crate::diagnostics::write("media","INFO",format_args!("Photo recovery retained a registered destination"));
                }
                tx.commit()?;
            }else{
                crate::diagnostics::write("media","WARN",format_args!("Photo recovery found neither source nor uncommitted destination; scan will recheck"));
            }
        } else {
            // The move was never committed and the original name exists. It
            // may have been replaced externally or its NAS inode may have
            // changed after reconnection. Retain it and let the scan recheck
            // its contents. A normal destination is also safe to leave alone.
            let changed = stamp(&open_file(&from, original, false, false)?)? != before;
            if (name.starts_with(".duplicate-")||name.starts_with(".purge-")) && exists(&dir, name)? {
                ensure!(old == parent, "invalid stage");
                // Both paths exist. Keep the uncommitted staged file visible
                // under an unused name; it is not verified safe to remove.
                let extension = original
                    .rsplit_once('.')
                    .map_or(String::new(), |(_, ext)| format!(".{ext}"));
                let recovered = format!("Recovered-{}{extension}", core::token()?);
                renameat_with(&dir, name, &from, &*recovered, RenameFlags::NOREPLACE)?;
                crate::diagnostics::write(
                    "media",
                    "WARN",
                    format_args!(
                        "Photo recovery preserved both the source and an uncommitted staged file"
                    ),
                );
            } else if changed {
                crate::diagnostics::write(
                    "media",
                    "INFO",
                    format_args!("Photo recovery retained a changed source for scanning again"),
                );
            }
        }
        files::sync_storage_directory_fd(&from)?;
        files::sync_storage_directory_fd(&dir)?;
        Ok(())
    }
}
pub(super) fn record_change(
    db: &Connection,
    src: &str,
    dst: &str,
    before: &str,
    keeper: &str,
    expected: &str,
) -> Result<()> {
    crate::workspace::write_queue::execute(&db,
        "INSERT INTO shared_changes VALUES(1,?,?,?,0,?,?)",
        params![src, dst, before, keeper, expected],
    )?;
    Ok(())
}
pub(super) fn clear_change(db: &Connection) -> Result<()> {
    crate::workspace::write_queue::execute(&db,"DELETE FROM shared_changes WHERE slot=1", [])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_window_centers_current_and_preserves_committed_outcomes() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("core");
        Core::initialize(&root)?;
        let core=Core::open(&root)?;
        Workspace::open(&core)?.save(&core)?;
        let catalog=Catalog::open(&core)?;
        let db=catalog.0.db()?;
        let tx=crate::workspace::write_queue::transaction(&db)?;
        for i in 0..150i64 {
            tx.execute("INSERT INTO shared_scan_paths(job,ordinal,path,done,added,duplicate) VALUES('job',?,?,?,?,?)",
                params![i,format!("Photo/{i}.jpg"),i<80,i<78,i==79])?;
        }
        tx.execute("INSERT INTO shared_scan_outcomes VALUES('job','Photo/78.jpg','error')",[])?;
        tx.execute("INSERT INTO shared_scan_sizes VALUES('job','Photo/79.jpg',42)",[])?;
        tx.commit()?;
        let window=catalog.scan_file_window("job","Photo/80.jpg")?;
        assert_eq!(window.len(),101);
        assert_eq!(window[0]["id"],30);
        assert_eq!(window[0]["result"],"added");
        assert_eq!(window[48]["result"],"error");
        assert_eq!(window[49]["result"],"duplicate");
        assert_eq!(window[49]["bytes"],42);
        assert_eq!(window[50]["result"],"current");
        assert_eq!(window[51]["result"],"pending");
        assert_eq!(window[100]["id"],130);
        Ok(())
    }

    #[test]
    fn multiple_scans_keep_their_settings_and_resume_interrupted_paths() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("core");
        Core::initialize(&root)?;
        let mut core = Core::open(&root)?;
        core.claim("Fixture", "owner", &core::token()?)?;
        let mut workspace = Workspace::open(&core)?;
        workspace.enabled.insert(App::Photos);
        workspace.save(&core)?;
        let catalog = Catalog::open(&core)?;
        std::fs::create_dir_all(root.join("Data/Photos/Library"))?;
        std::fs::create_dir_all(root.join("Data/Photos/Import 2"))?;
        let first = catalog.enqueue_photo("scan", "Library", "owner")?;
        let mut settings = catalog.naming()?;
        settings.delete_duplicates = true;
        catalog.save_naming(settings)?;
        let second = catalog.enqueue_photo("scan", "Import 2", "owner")?;
        assert_eq!(
            catalog.enqueue_photo("scan", "Import 2", "owner")?["id"],
            second["id"]
        );
        let first_id = first["id"].as_str().unwrap();
        let second_id = second["id"].as_str().unwrap();
        let db = catalog.0.db()?;
        crate::workspace::write_queue::execute(&db,
            "INSERT INTO shared_scan_paths(job,ordinal,path) VALUES(?,0,'Library/picture.jpg')",
            [first_id],
        )?;
        assert_eq!(
            catalog.next_photo_job()?.unwrap()["delete_duplicates"],
            false
        );
        catalog.finish_photo_job(
            first_id,
            &json!({"id":first_id,"state":"interrupted","active":false}),
        )?;
        assert_eq!(catalog.next_photo_job()?.unwrap()["id"], second_id);
        assert_eq!(
            catalog.next_photo_job()?.unwrap()["delete_duplicates"],
            true
        );
        catalog.resume_photo(first_id, "owner")?;
        assert_eq!(catalog.photo_status("scan")?["id"], second_id);
        let mut stopped = second.clone();
        stopped["state"] = json!("stopped");
        stopped["active"] = json!(false);
        catalog.cancel_photo_job(second_id, &stopped)?;
        drop(db);
        drop(catalog);
        let catalog = Catalog::open(&core)?;
        assert_eq!(catalog.next_photo_job()?.unwrap()["id"], first_id);
        assert_eq!(
            catalog.next_photo_job()?.unwrap()["delete_duplicates"],
            false
        );
        assert_eq!(
            catalog.0.db()?.query_row(
                "SELECT count(*) FROM shared_scan_paths WHERE job=?",
                [first_id],
                |r| r.get::<_, i64>(0)
            )?,
            1
        );
        Ok(())
    }
}
// Only rmdir directories that actually lost files in this job. The kernel
// checks emptiness, including hidden files and unsupported media.
pub(super) fn prune<G>(
    db: &Connection,
    root: &File,
    job: &str,
    folder: &str,
    authorize: impl Fn() -> Result<G>,
) -> Result<u64> {
    let mut dirs = std::collections::BTreeSet::new();
    let mut stmt =
        db.prepare("SELECT p.path FROM shared_scan_paths p WHERE p.job=? AND (p.moved=1 OR p.duplicate=1 OR EXISTS(SELECT 1 FROM shared_scan_outcomes o WHERE o.job=p.job AND o.path=p.path AND o.result='error'))")?;
    for path in stmt.query_map([job], |r| r.get::<_, String>(0))? {
        let path = path?;
        let mut dir = split(&path).0;
        while !dir.is_empty()
            && (folder.is_empty() || dir == folder || dir.starts_with(&format!("{folder}/")))
        {
            dirs.insert(dir.to_owned());
            dir = split(dir).0;
        }
    }
    let mut removed = 0;
    for dir in dirs.into_iter().rev() {
        if dir.eq_ignore_ascii_case("Review"){continue;}
        // Do not hold the household lock while listing or between directories.
        let _guard = authorize()?;
        let (parent, name) = split(&dir);
        if valid(name)
            && let Ok(from) = open_folder(root, parent)
            && rustix::fs::unlinkat(&from, name, AtFlags::REMOVEDIR).is_ok()
        {
            files::sync_storage_directory_fd(&from)?;
            removed += 1;
        }
    }
    Ok(removed)
}
