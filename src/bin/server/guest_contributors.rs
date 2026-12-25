//! Optional anonymous upload labels, scoped to the lifetime of an upload link.
use super::Key;
use anyhow::Result;
use rusqlite::{Connection, params};
use serde_json::{Value, json};

pub(super) fn init(db: &Connection) -> Result<()> {
    // Enable cascades before deleting expired links or replacing a link.
    db.execute_batch(
        "PRAGMA foreign_keys=ON;
         CREATE TABLE IF NOT EXISTS guest_contributions(
            seq INTEGER PRIMARY KEY,
            link BLOB NOT NULL REFERENCES links(digest) ON DELETE CASCADE,
            label TEXT NOT NULL,
            original_sha256 TEXT NOT NULL
         );
         CREATE INDEX IF NOT EXISTS guest_contributions_by_link
            ON guest_contributions(link,label);",
    )?;
    Ok(())
}

pub(super) fn record(db: &Connection, key: &Key, label: &str, hash: &str) -> Result<()> {
    // Store only the generated code and content fingerprint, even if the
    // original is renamed. A missing label leaves no attribution record.
    if label.is_empty() {
        return Ok(());
    }
    let code = label
        .strip_prefix("Guest ")
        .or_else(|| label.strip_prefix("Guest-"))
        .unwrap_or(label);
    anyhow::ensure!(code.len() == 8 && code.bytes().all(|c| c.is_ascii_hexdigit()));
    anyhow::ensure!(hash.len() == 64 && hash.bytes().all(|c| c.is_ascii_hexdigit()));
    // A link revoked while the upload was completing must stay revoked.
    db.execute(
        "INSERT INTO guest_contributions(link,label,original_sha256)
         SELECT digest,?1,?2 FROM links WHERE digest=?3 AND kind='upload' AND expires>?4",
        params![
            code.to_ascii_uppercase(),
            hash,
            key.as_slice(),
            super::now()
        ],
    )?;
    Ok(())
}

pub(super) fn summary(db: &Connection, owner: &str, album: &str) -> Result<Value> {
    let mut stmt = db.prepare(
        "SELECT label,count(*) FROM guest_contributions
         WHERE link=(SELECT digest FROM links
                     WHERE owner=?1 AND album=?2 AND kind='upload' AND expires>?3)
         GROUP BY label ORDER BY max(seq) DESC",
    )?;
    let rows = stmt.query_map(params![owner, album, super::now()], |r| {
        let code: String = r.get(0)?;
        Ok(json!({"label":format!("Guest {code}"), "count":r.get::<_, i64>(1)?}))
    })?;
    Ok(Value::Array(rows.collect::<rusqlite::Result<_>>()?))
}

#[test]
fn anonymous_labels_are_recent_first_and_bound_to_one_link() -> Result<()> {
    let db = Connection::open_in_memory()?;
    db.execute_batch(
        "CREATE TABLE links(owner TEXT,album TEXT,kind TEXT,digest BLOB UNIQUE,
                            expires INTEGER,PRIMARY KEY(owner,album,kind));",
    )?;
    init(&db)?;
    let key = [1u8; 32];
    let create = |digest: &Key| {
        db.execute(
            "INSERT OR REPLACE INTO links VALUES('host','winter','upload',?,?)",
            params![digest.as_slice(), super::now() + 3600],
        )
    };
    create(&key)?;
    for (label, hash) in [
        ("Guest 1234ABCD", 'a'),
        ("Guest 76543210", 'b'),
        ("Guest 1234ABCD", 'c'),
        ("", 'd'),
    ] {
        record(&db, &key, label, &hash.to_string().repeat(64))?;
    }
    assert_eq!(
        summary(&db, "host", "winter")?,
        json!([{"label":"Guest 1234ABCD","count":2},{"label":"Guest 76543210","count":1}])
    );
    assert_eq!(summary(&db, "host", "summer")?, json!([]));
    assert_eq!(summary(&db, "other", "winter")?, json!([]));
    create(&[2u8; 32])?;
    record(&db, &key, "Guest 1234ABCD", &"f".repeat(64))?;
    assert_eq!(summary(&db, "host", "winter")?, json!([]));
    assert_eq!(
        db.query_row("SELECT count(*) FROM guest_contributions", [], |r| r
            .get::<_, i64>(0))?,
        0
    );
    Ok(())
}
