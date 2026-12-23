//! Portable logical snapshots exclude live credentials and save receipts.
//! The small prototype limits the entire archive, including its encoding.
use crate::{MAX_BYTES, MAX_ITEM, MAX_READERS, MAX_REVISIONS, check_id, digest, files, store};
use anyhow::{Context, Result, ensure};
use base64::prelude::{BASE64_STANDARD as B64, Engine};
use orion::aead;
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Write,
    path::Path,
};

const MAX_ARCHIVE: usize = 24 * 1024 * 1024;

#[derive(Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Snapshot {
    format: String,
    owner: String,
    readers: Vec<String>,
    history: Vec<Revision>,
    // The recovery format never confers a live grant.
    review: Vec<(String, String)>,
}

#[derive(Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Revision {
    resource: String,
    number: u32,
    digest: String,
    payload: String,
}

pub(crate) fn capture(db: &Connection, owner: &str) -> Result<Snapshot> {
    let mut people = db.prepare("SELECT id FROM people WHERE owner=0 ORDER BY id")?;
    let readers = people
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let mut rows = db.prepare(
        "SELECT resource,revision,digest,payload FROM revisions ORDER BY resource,revision",
    )?;
    let history = rows
        .query_map([], |r| {
            Ok(Revision {
                resource: r.get(0)?,
                number: r.get(1)?,
                digest: B64.encode(r.get_ref(2)?.as_blob()?),
                payload: B64.encode(r.get_ref(3)?.as_blob()?),
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    let review = store::grants(db)?
        .into_iter()
        .map(|(resource, reader, _)| (resource, reader))
        .collect();
    Ok(Snapshot {
        format: "hearth-trial-1".into(),
        owner: owner.into(),
        readers,
        history,
        review,
    })
}

impl Snapshot {
    fn validate(&self) -> Result<()> {
        ensure!(self.format == "hearth-trial-1", "unsupported backup format");
        check_id(&self.owner)?;
        ensure!(
            self.readers.len() <= MAX_READERS && self.history.len() <= MAX_REVISIONS,
            "backup exceeds trial limits"
        );
        let mut members = BTreeSet::new();
        for id in &self.readers {
            check_id(id)?;
            ensure!(id != &self.owner && members.insert(id), "invalid member");
        }
        let mut heads = BTreeMap::new();
        let mut total = 0;
        for rev in &self.history {
            check_id(&rev.resource)?;
            let head = heads.entry(&rev.resource).or_insert(0);
            *head += 1;
            ensure!(*head == rev.number, "revision gap or duplicate");
            let bytes = B64.decode(&rev.payload)?;
            total += bytes.len();
            ensure!(
                bytes.len() <= MAX_ITEM && total <= MAX_BYTES,
                "payload limit exceeded"
            );
            ensure!(
                digest(&bytes)? == B64.decode(&rev.digest)?,
                "invalid revision digest"
            );
        }
        let mut seen = BTreeSet::new();
        for (id, reader) in &self.review {
            ensure!(
                heads.contains_key(id) && members.contains(reader) && seen.insert((id, reader)),
                "invalid grant"
            );
        }
        Ok(())
    }

    pub(crate) fn seal(&self, path: &Path, key_path: &Path) -> Result<()> {
        self.validate()?;
        ensure!(path != key_path, "backup and key need separate paths");
        let mut archive = files::stage(path)?;
        let key = files::new_key(key_path)?;
        let encrypted = aead::seal(&key, &serde_json::to_vec(self)?)?;
        ensure!(encrypted.len() <= MAX_ARCHIVE, "backup too large");
        archive.write_all(&encrypted)?;
        archive.as_file().sync_all()?;
        ensure!(
            read(archive.path(), key_path)? == *self,
            "backup verification failed"
        );
        files::publish(archive, path)
    }
}

fn read(path: &Path, key_path: &Path) -> Result<Snapshot> {
    let key = files::read_key(key_path)?;
    let encrypted = files::read(path, MAX_ARCHIVE)?;
    let json = aead::open(&key, &encrypted).context("backup authentication failed")?;
    let snapshot: Snapshot = serde_json::from_slice(&json)?;
    snapshot.validate()?;
    Ok(snapshot)
}

pub fn verify(path: &Path, key: &Path) -> Result<usize> {
    Ok(read(path, key)?.history.len())
}

pub fn restore(path: &Path, key: &Path, destination: &Path, owner_key: &Path) -> Result<()> {
    let snapshot = read(path, key)?;
    store::build(destination, owner_key, &snapshot.owner, |db| {
        for reader in &snapshot.readers {
            db.execute("INSERT INTO people VALUES(?1,NULL,0)", [reader])?;
        }
        for rev in &snapshot.history {
            db.execute(
                "INSERT INTO revisions VALUES(?1,?2,?3,?4,NULL)",
                params![
                    rev.resource,
                    rev.number,
                    B64.decode(&rev.payload)?,
                    B64.decode(&rev.digest)?
                ],
            )?;
        }
        for (id, reader) in &snapshot.review {
            db.execute("INSERT INTO grants VALUES(?1,?2,0)", params![id, reader])?;
        }
        ensure!(
            capture(db, &snapshot.owner)? == snapshot,
            "restored data mismatch"
        );
        Ok(())
    })
}
