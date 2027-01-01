//! One authenticated snapshot per household. SQLite sees only ciphertext.
//! A separate recovery archive contains the journal, never connection tokens.
use super::*;
use base64::prelude::{BASE64_STANDARD as B64, Engine};
use orion::{aead, kdf};
use rusqlite::{Connection, OpenFlags};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

const MAX: usize = 12 * 1024 * 1024;
const DAMAGED: &str =
    "Finances could not open the encrypted book. Check storage and the server key.";
const BACKUP: &str = "Unable to verify this backup. Check the file and passphrase.";

pub struct Store {
    root: PathBuf,
}
impl Store {
    pub fn new(root: &Path) -> Self {
        Self {
            root: root.join("finances"),
        }
    }
    fn open(&self, create: bool) -> anyhow::Result<Option<(Connection, aead::SecretKey)>> {
        use anyhow::ensure;
        let dir = &self.root;
        let parent = dir.parent().unwrap();
        let marker = parent.join("finances-created");
        if !dir.try_exists()? {
            ensure!(!marker.try_exists()?, "missing book");
            if !create {
                return Ok(None);
            }
            let temp = tempfile::Builder::new()
                .prefix(".new-book-")
                .tempdir_in(dir.parent().unwrap())?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(temp.path(), fs::Permissions::from_mode(0o700))?;
            }
            let mut f = NamedTempFile::new_in(temp.path())?;
            let key = aead::SecretKey::generate()?;
            f.write_all(key.unprotected_as_ref())?;
            f.as_file().sync_all()?;
            f.persist_noclobber(temp.path().join("server.key"))?;
            let db = Connection::open(temp.path().join("book.sqlite"))?;
            db.execute_batch("PRAGMA synchronous=FULL; CREATE TABLE snapshot (id INTEGER PRIMARY KEY CHECK(id=1), body BLOB NOT NULL);")?;
            db.execute(
                "INSERT INTO snapshot VALUES (1,?1)",
                [aead::seal(&key, &serde_json::to_vec(&Ledger::default())?)?],
            )?;
            drop(db);
            crate::files::sync_storage_directory(temp.path())?;
            fs::rename(temp.path(), dir)?;
            crate::files::sync_storage_directory(dir.parent().unwrap())?;
        }
        ensure!(dir.symlink_metadata()?.is_dir(), "directory");
        let keyfile = dir.join("server.key");
        let file = dir.join("book.sqlite");
        ensure!(
            file.symlink_metadata()?.is_file() && keyfile.symlink_metadata()?.is_file(),
            "files"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            ensure!(
                dir.metadata()?.permissions().mode() & 0o077 == 0
                    && keyfile.metadata()?.permissions().mode() & 0o077 == 0,
                "permissions"
            );
        }
        if create && !marker.try_exists()? {
            // Distinguish an uninitialized household from a missing book directory.
            let stamp = fs::File::create_new(&marker)?;
            stamp.sync_all()?;
            crate::files::sync_storage_directory(parent)?;
        }
        let key = aead::SecretKey::try_from(fs::read(keyfile)?.as_slice())?;
        let conn = Connection::open_with_flags(
            file,
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )?;
        conn.execute_batch("PRAGMA synchronous=FULL; PRAGMA trusted_schema=OFF;")?;
        Ok(Some((conn, key)))
    }
    pub fn load(&self) -> Result<Ledger> {
        let Some((db, key)) = self.open(false).map_err(|_| DAMAGED)? else {
            return Ok(Ledger::default());
        };
        let bytes: Vec<u8> = db
            .query_row(
                "SELECT body FROM snapshot WHERE id=1 AND length(body)<=?1",
                [(MAX + 128) as i64],
                |r| r.get(0),
            )
            .map_err(|_| DAMAGED)?;
        let ledger: Ledger =
            serde_json::from_slice(&aead::open(&key, &bytes).map_err(|_| DAMAGED)?)
                .map_err(|_| DAMAGED)?;
        ledger.book.validate().map_err(|_| DAMAGED)?;
        Ok(ledger)
    }
    pub fn save(&self, data: &Ledger) -> Result<()> {
        data.book.validate()?;
        let bytes = serde_json::to_vec(data).map_err(|_| DAMAGED)?;
        if bytes.len() > MAX {
            return Err("This preview book is full. Export a copy before continuing.");
        }
        let (conn, key) = self.open(true).map_err(|_| DAMAGED)?.ok_or(DAMAGED)?;
        let body = aead::seal(&key, &bytes).map_err(|_| DAMAGED)?;
        if conn
            .execute("UPDATE snapshot SET body=?1 WHERE id=1", [body])
            .map_err(|_| DAMAGED)?
            != 1
        {
            return Err(DAMAGED);
        }
        Ok(())
    }
}
fn derive(p: &Value, salt: &kdf::Salt) -> Result<aead::SecretKey> {
    let pass = p["passphrase"].as_str().unwrap_or("");
    if pass.chars().count() < 12 || pass.len() > 512 {
        return Err("Use a recovery passphrase of at least 12 characters.");
    }
    let password = kdf::Password::try_from(pass.as_bytes()).map_err(|_| BACKUP)?;
    let key = kdf::derive_key(&password, salt, &kdf::OWASP_ARGON2ID_2ND, 32).map_err(|_| BACKUP)?;
    aead::SecretKey::try_from(key.unprotected_as_ref()).map_err(|_| BACKUP)
}
pub(super) fn archive(book: &Book, p: &Value) -> Result<String> {
    let salt = kdf::Salt::generate().map_err(|_| BACKUP)?;
    let secret = derive(p, &salt)?;
    let body = serde_json::to_vec(book).map_err(|_| BACKUP)?;
    let bytes = aead::seal(&secret, &body).map_err(|_| BACKUP)?;
    if aead::open(&secret, &bytes).map_err(|_| BACKUP)? != body {
        return Err(BACKUP);
    }
    Ok(B64.encode([b"SKFIN01".as_slice(), salt.as_ref(), &bytes].concat()))
}
pub(super) fn restore(p: &Value) -> Result<Book> {
    let bytes = B64
        .decode(p["archive"].as_str().unwrap_or("").trim())
        .map_err(|_| BACKUP)?;
    if bytes.len() < 24 || bytes.len() > MAX + 128 || !bytes.starts_with(b"SKFIN01") {
        return Err(BACKUP);
    }
    let salt = kdf::Salt::try_from(&bytes[7..23]).map_err(|_| BACKUP)?;
    let body = aead::open(&derive(p, &salt)?, &bytes[23..]).map_err(|_| BACKUP)?;
    let book: Book = serde_json::from_slice(&body).map_err(|_| BACKUP)?;
    book.validate().map_err(|_| BACKUP)?;
    Ok(book)
}
