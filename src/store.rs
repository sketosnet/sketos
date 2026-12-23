use crate::{MAX_BYTES, MAX_ITEM, MAX_READERS, MAX_REVISIONS, check_id, digest, files};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior, params};
use std::path::Path;

fn open(path: &Path) -> Result<Connection> {
    ensure!(
        path.symlink_metadata()?.is_file(),
        "expected an existing database file"
    );
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    db.execute_batch(
        "PRAGMA foreign_keys=ON; PRAGMA trusted_schema=OFF;
                      PRAGMA synchronous=EXTRA; PRAGMA fullfsync=ON;",
    )?;
    Ok(db)
}

// A new database is built in isolation. A failed publication can leave an
// unused key, but cannot replace a working store or its credential.
pub(crate) fn build(
    path: &Path,
    key_path: &Path,
    owner: &str,
    populate: impl FnOnce(&Connection) -> Result<()>,
) -> Result<()> {
    check_id(owner)?;
    ensure!(path != key_path, "store and key need separate paths");
    let stage = files::stage(path)?;
    let mut db = open(stage.path())?;
    let tx = db.transaction()?;
    tx.execute_batch(include_str!("schema.sql"))?;
    populate(&tx)?;
    let key = files::new_key(key_path)?;
    tx.execute(
        "INSERT INTO people VALUES(?1,?2,1)",
        params![owner, digest(key.unprotected_as_ref())?],
    )?;
    tx.commit()?;
    db.close().map_err(|(_, err)| err)?;
    files::publish(stage, path)
}

pub fn initialize(path: &Path, owner_key: &Path, owner: &str) -> Result<()> {
    build(path, owner_key, owner, |_| Ok(()))
}

pub struct Store {
    db: Connection,
    verifier: Vec<u8>,
}

impl Store {
    pub fn connect(path: &Path, key_path: &Path) -> Result<Self> {
        let verifier = digest(files::read_key(key_path)?.unprotected_as_ref())?;
        let db = open(path).context("open an existing Sketos store")?;
        let version: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        ensure!(version == 1, "unsupported store version");
        Ok(Self { db, verifier })
    }

    // Hold one view of the current policy and contents. Serialize all
    // mutations, including revocations, before reading authorization state.
    fn run<T>(
        &mut self,
        write: bool,
        action: impl FnOnce(&Connection, &str, bool) -> Result<T>,
    ) -> Result<T> {
        let mode = if write {
            TransactionBehavior::Immediate
        } else {
            TransactionBehavior::Deferred
        };
        let tx = self.db.transaction_with_behavior(mode)?;
        let (actor, owner): (String, bool) = tx
            .query_row(
                "SELECT id,owner FROM people WHERE verifier=?1",
                [&self.verifier],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?
            .context("access denied")?;
        ensure!(!write || owner, "owner access required");
        let result = action(&tx, &actor, owner)?;
        tx.commit()?;
        Ok(result)
    }

    pub fn enroll(&mut self, reader: &str, key_path: &Path) -> Result<()> {
        check_id(reader)?;
        self.run(true, |db, _, _| {
            let prior: Option<bool> = db
                .query_row(
                    "SELECT verifier IS NULL FROM people WHERE id=?1",
                    [reader],
                    |r| r.get(0),
                )
                .optional()?;
            ensure!(prior != Some(false), "member already active");
            let count: u32 =
                db.query_row("SELECT count(*) FROM people WHERE owner=0", [], |r| {
                    r.get(0)
                })?;
            ensure!(
                prior.is_some() || count < MAX_READERS as u32,
                "reader limit reached"
            );
            let key = files::new_key(key_path)?;
            db.execute(
                "INSERT INTO people VALUES(?1,?2,0)
                        ON CONFLICT(id) DO UPDATE SET verifier=excluded.verifier",
                params![reader, digest(key.unprotected_as_ref())?],
            )?;
            Ok(())
        })
    }

    pub fn save(&mut self, id: &str, input: &Path, expected: u32, operation: &str) -> Result<u32> {
        self.save_bytes(id, &files::read(input, MAX_ITEM)?, expected, operation)
    }

    pub fn save_bytes(
        &mut self,
        id: &str,
        data: &[u8],
        expected: u32,
        operation: &str,
    ) -> Result<u32> {
        check_id(id)?;
        check_id(operation)?;
        ensure!(data.len() <= MAX_ITEM, "input exceeds {MAX_ITEM} bytes");
        let hash = digest(data)?;
        self.run(true, |db, _, _| {
            let next = expected.checked_add(1).context("invalid revision")?;
            // Check the receipt before the current head in case the reply was
            // lost and the original write has already been superseded.
            let replay: Option<bool> = db
                .query_row(
                    "SELECT resource=?1 AND revision=?2 AND digest=?3
                     FROM revisions WHERE operation=?4",
                    params![id, next, hash, operation],
                    |r| r.get(0),
                )
                .optional()?;
            if let Some(matches) = replay {
                ensure!(matches, "operation ID already used for different input");
                return Ok(next);
            }
            let current: u32 = db.query_row(
                "SELECT coalesce(max(revision),0) FROM revisions WHERE resource=?1",
                [id],
                |r| r.get(0),
            )?;
            ensure!(
                expected == current,
                "revision conflict: expected {expected}, current {current}"
            );
            let (count, bytes): (u32, i64) = db.query_row(
                "SELECT count(*), coalesce(sum(length(payload)),0) FROM revisions",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            ensure!(
                count < MAX_REVISIONS as u32 && bytes + data.len() as i64 <= MAX_BYTES as i64,
                "prototype capacity reached"
            );
            db.execute(
                "INSERT INTO revisions VALUES(?1,?2,?3,?4,?5)",
                params![id, next, data, hash, operation],
            )?;
            Ok(next)
        })
    }

    pub fn list(&mut self) -> Result<Vec<(String, u32)>> {
        self.run(false, |db, actor, owner| {
            let mut query = db.prepare(
                "SELECT resource,revision FROM heads WHERE ?1 OR resource IN
                 (SELECT resource FROM grants WHERE reader=?2 AND active=1) ORDER BY resource",
            )?;
            Ok(query
                .query_map(params![owner, actor], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<rusqlite::Result<_>>()?)
        })
    }

    fn with_bytes<T>(
        &mut self,
        id: &str,
        revision: Option<u32>,
        consume: impl FnOnce(Vec<u8>) -> Result<T>,
    ) -> Result<T> {
        self.run(false, |db, actor, owner| {
            ensure!(owner || revision.is_none(), "history requires owner access");
            let (bytes, checksum): (Vec<u8>, Vec<u8>) = db
                .query_row(
                    "SELECT payload,digest FROM revisions r JOIN heads h ON h.resource=r.resource
                     WHERE r.resource=?1 AND r.revision=coalesce(?2,h.revision)
                     AND (?3 OR EXISTS (SELECT 1 FROM grants
                          WHERE resource=?1 AND reader=?4 AND active=1))",
                    params![id, revision, owner, actor],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?
                .context("resource unavailable")?;
            ensure!(
                digest(&bytes)? == checksum,
                "resource integrity check failed"
            );
            consume(bytes)
        })
    }

    pub fn export(&mut self, id: &str, revision: Option<u32>, dest: &Path) -> Result<()> {
        self.with_bytes(id, revision, |bytes| files::write(dest, &bytes))
    }

    pub fn access(&mut self, id: &str, reader: &str, grant: bool) -> Result<()> {
        self.run(true, |db, _, _| {
            if grant {
                let n = db.execute(
                    "INSERT INTO grants SELECT ?1,id,1 FROM people
                     WHERE id=?2 AND owner=0 AND verifier IS NOT NULL
                     AND EXISTS (SELECT 1 FROM heads WHERE resource=?1)
                     ON CONFLICT(resource,reader) DO UPDATE SET active=1",
                    params![id, reader],
                )?;
                ensure!(n == 1, "unknown resource or inactive reader");
            } else {
                db.execute(
                    "DELETE FROM grants WHERE resource=?1 AND reader=?2",
                    params![id, reader],
                )?;
            }
            Ok(())
        })
    }

    pub fn shares(&mut self) -> Result<Vec<(String, String, bool)>> {
        self.run(false, |db, _, owner| {
            ensure!(owner, "owner access required");
            grants(db)
        })
    }

    pub fn backup(&mut self, path: &Path, key: &Path) -> Result<()> {
        let snapshot = self.run(false, |db, actor, owner| {
            ensure!(owner, "owner access required");
            crate::recovery::capture(db, actor)
        })?;
        snapshot.seal(path, key)
    }
}

pub(crate) fn grants(db: &Connection) -> Result<Vec<(String, String, bool)>> {
    let mut query =
        db.prepare("SELECT resource,reader,active FROM grants ORDER BY resource,reader")?;
    Ok(query
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn full_database_leaves_previous_head_and_no_receipt() -> Result<()> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("trial.sqlite");
        let key = root.path().join("owner.key");
        let input = root.path().join("input");
        initialize(&path, &key, "alex")?;
        let mut store = Store::connect(&path, &key)?;
        fs::write(&input, b"version one")?;
        store.save("note", &input, 0, "first")?;

        // Limit only this connection's SQLite page budget. Do not fill a host disk.
        let pages: i64 = store.db.query_row("PRAGMA page_count", [], |r| r.get(0))?;
        store.db.pragma_update(None, "max_page_count", pages)?;
        fs::write(&input, vec![1; 128 * 1024])?;
        let failure = store.save("note", &input, 1, "second").unwrap_err();
        let sql = failure.downcast_ref::<rusqlite::Error>().unwrap();
        assert_eq!(sql.sqlite_error_code(), Some(rusqlite::ErrorCode::DiskFull));
        drop(store);

        let mut reopened = Store::connect(&path, &key)?;
        assert_eq!(reopened.list()?, vec![("note".into(), 1)]);
        let first = root.path().join("first.md");
        reopened.export("note", None, &first)?;
        assert_eq!(fs::read(first)?, b"version one");
        fs::write(&input, b"new retry body")?;
        assert_eq!(reopened.save("note", &input, 1, "second")?, 2);
        Ok(())
    }

    #[test]
    fn corrupt_payload_blocks_export_and_backup() -> Result<()> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("trial.sqlite");
        let key = root.path().join("owner.key");
        initialize(&path, &key, "alex")?;
        let mut store = Store::connect(&path, &key)?;
        let input = root.path().join("input");
        fs::write(&input, b"original")?;
        store.save("note", &input, 0, "first")?;
        store
            .db
            .execute("UPDATE revisions SET payload=zeroblob(3)", [])?;
        let dest = root.path().join("result");
        let kit = root.path().join("kit.key");
        assert!(store.export("note", None, &dest).is_err());
        assert!(store.backup(&dest, &kit).is_err());
        assert!(!dest.exists() && !kit.exists());
        Ok(())
    }
}
