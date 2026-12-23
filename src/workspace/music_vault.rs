//! One-shot migration into an empty shared catalog. Trust comes from the
//! operator-supplied manifest digest, never from a file found on the share.
use super::*;
use rustix::fs::{RenameFlags, renameat_with};
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::os::unix::fs::MetadataExt;

#[derive(Deserialize)]
struct Package {
    version: u32,
    files: Vec<Asset>,
    albums: Vec<Album>,
    songs: Vec<Song>,
    slots: Vec<Slot>,
    pairs: Vec<Pair>,
    aliases: Vec<(String, String)>,
    evidence: String,
}
#[derive(Deserialize)]
struct Asset {
    hash: String,
    path: String,
    name: String,
    size: u64,
    tags: Value,
}
#[derive(Deserialize)]
struct Album {
    id: String,
    title: String,
    artist: String,
    year: String,
    edition: String,
    homemade: i64,
    cover: Option<String>,
}
#[derive(Deserialize)]
struct Song {
    id: String,
    album: String,
    hash: String,
    title: String,
    artist: String,
    disc: i64,
    position: i64,
    genre: String,
    recording: String,
}
#[derive(Deserialize)]
struct Slot {
    album: String,
    disc: i64,
    position: i64,
    title: String,
    recording: String,
    song: Option<String>,
}
#[derive(Deserialize)]
struct Pair {
    lhs: String,
    rhs: String,
    evidence: String,
    decision: String,
    preferred: Option<String>,
}

fn valid_hash(h: &str) -> bool {
    h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit())
}
fn checked_bytes(dir: &File, name: &str, expected: &str, limit: u64) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    open_file(dir, name, false, false)?
        .take(limit + 1)
        .read_to_end(&mut data)?;
    ensure!(
        data.len() as u64 <= limit && format!("{:x}", Sha256::digest(&data)) == expected,
        "Vault {name} failed verification"
    );
    Ok(data)
}
fn optional_file(dir: &File, name: &str) -> Result<Option<File>> {
    match open_file(dir, name, false, false) {
        Ok(f) => Ok(Some(f)),
        Err(e) if e.downcast_ref::<rustix::io::Errno>() == Some(&rustix::io::Errno::NOENT) => {
            Ok(None)
        }
        Err(e) => Err(e),
    }
}
fn signal(dir: &File, label: &str) {
    if let Ok(mut file) = open_file(dir, label, true, true) {
        let _ = file.write_all(b"1");
    }
}
impl Package {
    fn organize(&mut self) -> Result<()> {
        let mut used = HashSet::new();
        for a in &mut self.files {
            if a.tags.is_null() {
                continue;
            }
            let (album, file) = a.path.rsplit_once('/').context("Missing album")?;
            let (stem, ext) = file.rsplit_once('.').context("Missing extension")?;
            let stem = stem
                .strip_suffix(&format!(" [{}]", &a.hash[..12]))
                .unwrap_or(stem);
            let stem = stem
                .split_once('-')
                .filter(|(d, _)| d.parse::<u32>().is_ok())
                .map_or(stem, |(_, s)| s);
            let mut name = format!("{stem}.{ext}");
            let mut n = 1;
            while !used.insert(format!("{album}/{name}").to_lowercase()) {
                n += 1;
                name = format!("{stem} ({n}).{ext}");
            }
            title(&name)?;
            a.path = format!("{album}/{name}");
            relative(&a.path)?;
        }
        Ok(())
    }
    fn validate(&mut self) -> Result<()> {
        ensure!(
            self.version == 1 && !self.songs.is_empty() && !self.albums.is_empty(),
            "Invalid Vault import"
        );
        let mut hashes = HashSet::new();
        let mut paths = HashSet::new();
        for a in &mut self.files {
            // Some legacy titles contain C1 control bytes from Windows tags.
            a.path = a.path.replace(char::is_control, "_");
            a.name = a.name.replace(char::is_control, "_");
            relative(&a.path)?;
            title(&a.name)?;
            ensure!(
                a.size > 0
                    && a.size <= MAX_FILE
                    && valid_hash(&a.hash)
                    && hashes.insert(&a.hash)
                    && paths.insert(a.path.to_lowercase()),
                "Invalid Vault asset"
            );
        }
        let ids: HashSet<_> = self.songs.iter().map(|s| &s.id).collect();
        let albums: HashSet<_> = self.albums.iter().map(|s| &s.id).collect();
        ensure!(
            ids.len() == self.songs.len() && albums.len() == self.albums.len(),
            "Duplicate Vault IDs"
        );
        for a in &self.albums {
            ensure!(
                valid_token(&a.id) && a.cover.as_ref().is_none_or(|v| hashes.contains(v)),
                "Invalid cover"
            );
        }
        for s in &self.songs {
            ensure!(
                valid_token(&s.id) && albums.contains(&s.album) && hashes.contains(&s.hash),
                "Missing Vault song source"
            );
        }
        for p in &self.pairs {
            ensure!(
                p.lhs < p.rhs
                    && ids.contains(&p.lhs)
                    && ids.contains(&p.rhs)
                    && matches!(
                        p.decision.as_str(),
                        "pending" | "both" | "different" | "prefer"
                    ),
                "Invalid review pair"
            );
        }
        for slot in &self.slots {
            ensure!(
                albums.contains(&slot.album) && slot.song.as_ref().is_none_or(|k| ids.contains(k)),
                "Invalid release link"
            );
        }
        Ok(())
    }
    fn publish(
        &self,
        db: &Connection,
        admin: &str,
        digest: &str,
        stamps: &[i64],
        evidence: &[u8],
    ) -> Result<()> {
        let now = core::now() as i64;
        let mut files = HashMap::new();
        let mut audio = HashMap::new();
        for (a, stamp) in self.files.iter().zip(stamps) {
            let f = format!("f_{}", core::token()?);
            let b = format!("b_{}", core::token()?);
            let path = format!("Music/{}", a.path);
            db.prepare_cached("INSERT INTO file_entries VALUES(?,?,?,1,0,?)")?
                .execute(params![f, admin, a.name, now])?;
            db.prepare_cached("INSERT INTO file_blobs VALUES(?,'originals',?,?,?,?,'existing')")?
                .execute(params![b, path, a.size as i64, a.hash, stamp])?;
            db.prepare_cached("INSERT INTO file_versions VALUES(?,1,?,?,?)")?
                .execute(params![f, b, a.name, now])?;
            if !a.tags.is_null() {
                let key = core::token()?;
                let t = &a.tags;
                db.prepare_cached("INSERT INTO music_audio VALUES(?,?,?,1,?,?,?,?,?,?,?)")?
                    .execute(params![
                        key,
                        FAMILY,
                        f,
                        a.hash,
                        a.name,
                        t["codec"].as_str(),
                        t["duration"].as_f64(),
                        t["bitrate"].as_i64(),
                        t["channels"].as_i64(),
                        t.to_string()
                    ])?;
                db.prepare_cached("INSERT INTO music_imports VALUES(?,?,?,?,?,?,'added',?)")?
                    .execute(params![
                        core::token()?,
                        FAMILY,
                        "The Vault",
                        a.name,
                        a.hash,
                        key,
                        now
                    ])?;
                audio.insert(&a.hash, key);
            }
            files.insert(&a.hash, f);
        }
        for a in &self.albums {
            let cover = a.cover.as_ref().and_then(|k| files.get(k));
            db.prepare_cached("INSERT INTO music_albums VALUES(?,?,?,?,?,?,?,?,?)")?
                .execute(params![
                    a.id,
                    FAMILY,
                    a.title,
                    a.artist,
                    a.year,
                    a.edition,
                    a.homemade,
                    cover,
                    cover.map(|_| 1)
                ])?;
        }
        for s in &self.songs {
            db.prepare_cached("INSERT INTO music_songs VALUES(?,?,?,?,?,?,?,?,?,?,0)")?
                .execute(params![
                    s.id,
                    FAMILY,
                    audio.get(&s.hash).context("Missing audio")?,
                    s.album,
                    s.title,
                    s.artist,
                    s.disc,
                    s.position,
                    s.genre,
                    s.recording
                ])?;
        }
        for s in &self.slots {
            db.prepare_cached("INSERT INTO music_slots VALUES(?,?,?,?,?,?,?,?)")?
                .execute(params![
                    core::token()?,
                    FAMILY,
                    s.album,
                    s.disc,
                    s.position,
                    s.title,
                    s.recording,
                    s.song
                ])?;
        }
        for p in &self.pairs {
            db.prepare_cached("INSERT INTO music_pairs VALUES(?,?,?,?,?,?,?)")?
                .execute(params![
                    core::token()?,
                    FAMILY,
                    p.lhs,
                    p.rhs,
                    p.evidence,
                    p.decision,
                    p.preferred
                ])?;
        }
        for (alias, name) in &self.aliases {
            crate::workspace::write_queue::execute(&db,
                "INSERT INTO music_aliases VALUES(?,?,?,?)",
                params![core::token()?, FAMILY, alias, name],
            )?;
        }
        // Keep the Vault's versioned fingerprints separate from Sketos analysis.
        crate::workspace::write_queue::execute_batch(&db,"CREATE TABLE IF NOT EXISTS music_vault_evidence(kind TEXT,source TEXT,payload BLOB NOT NULL,PRIMARY KEY(kind,source))")?;
        let mut insert = db.prepare("INSERT INTO music_vault_evidence VALUES(?,?,?)")?;
        for line in evidence
            .split(|b| *b == b'\n')
            .filter(|line| !line.is_empty())
        {
            let (kind, key, value): (&str, &str, &str) = serde_json::from_slice(line)?;
            insert.execute(params![kind, key, BASE64_STANDARD.decode(value)?])?;
        }
        let receipt = json!({"batch":"The Vault","albums":self.albums.len(),"songs":self.songs.len(),"audio":audio.len(),"pairs":self.pairs.len()});
        crate::workspace::write_queue::execute(&db,"INSERT INTO music_history(owner,actor,operation,action,request,receipt) VALUES(?,?,?,'import','{}',?)",params![FAMILY,admin,digest,receipt.to_string()])?;
        crate::workspace::write_queue::execute(&db,"INSERT INTO app_activity(id,at,title,state,bytes) VALUES(?,?,'Vault Music import','complete',?)",params![core::token()?,now,self.files.iter().map(|a|a.size).sum::<u64>() as i64])?;
        Ok(())
    }
}

impl Catalog {
    pub fn import_vault_music(
        &self,
        admin: &str,
        digest: &str,
        progress: impl Fn(usize, usize) -> Result<()>,
        cancelled: impl Fn() -> bool,
    ) -> Result<()> {
        ensure!(valid_hash(digest), "Invalid import digest");
        let db = self.db()?;
        crate::workspace::write_queue::execute_batch(&db,SCHEMA)?;
        if db.query_row(
            "SELECT EXISTS(SELECT 1 FROM music_history WHERE owner=? AND operation=?)",
            params![FAMILY, digest],
            |r| r.get::<_, bool>(0),
        )? {
            return Ok(());
        }
        let (_, root) = self.root("originals")?;
        let stage = subdir(&root, &format!(".vault-music-{digest}"), false)?;
        if optional_file(&stage, "cancelled")?.is_some() {
            return Ok(());
        }
        let run = || -> Result<()> {
            let mut pkg: Package =
                serde_json::from_slice(&checked_bytes(&stage, "manifest", digest, 64 << 20)?)?;
            pkg.validate()?;
            pkg.organize()?;
            let empty = |c: &Connection| -> Result<()> {
                ensure!(!c.query_row("SELECT EXISTS(SELECT 1 FROM music_albums WHERE owner=? UNION ALL SELECT 1 FROM music_audio WHERE owner=?)",params![FAMILY,FAMILY],|r|r.get::<_,bool>(0))?,"Shared catalog must be empty");
                Ok(())
            };
            empty(&db)?;
            let total = pkg.files.len();
            let tick = |n| progress(n, total);
            while optional_file(&stage, "ready")?.is_none() {
                tick(0)?;
                std::thread::sleep(std::time::Duration::from_secs(2));
            }
            let evidence = checked_bytes(&stage, "evidence", &pkg.evidence, 512 << 20)?;
            let dest = subdir(&root, "Music", true)?;
            let mut stamps = Vec::new();
            for (i, a) in pkg.files.iter().enumerate() {
                tick(i)?;
                let source = optional_file(&stage, &a.hash)?;
                let mut f = match &source {
                    Some(file) => file.try_clone()?,
                    None => open_file(&dest, &a.path, false, false)?,
                };
                let stamp = modified(&f)?;
                let mut hash = Sha256::new();
                ensure!(
                    f.metadata()?.len() == a.size
                        && std::io::copy(&mut f, &mut hash)? == a.size
                        && format!("{:x}", hash.finalize()) == a.hash
                        && modified(&f)? == stamp,
                    "Audio or artwork changed"
                );
                if source.is_some() {
                    let (parent, name) = a.path.rsplit_once('/').context("Missing album folder")?;
                    let dir = subdir(&dest, parent, true)?;
                    renameat_with(&stage, a.hash.as_str(), &dir, name, RenameFlags::NOREPLACE)?;
                    let fresh = open_file(&dir, name, false, false)?.metadata()?;
                    ensure!(
                        fresh.ino() == f.metadata()?.ino() && fresh.dev() == f.metadata()?.dev(),
                        "Asset replaced"
                    );
                }
                stamps.push(stamp);
                if (i + 1) % 500 == 0 {
                    signal(&stage, &format!("verified-{}", i + 1));
                }
            }
            tick(total)?;
            self.check_root("originals", &root)?;
            let tx = crate::workspace::write_queue::transaction(&db)?;
            empty(&tx)?;
            pkg.publish(&tx, admin, digest, &stamps, &evidence)?;
            tx.commit()?;
            Ok(())
        };
        let result = run();
        if result.is_err() && cancelled() {
            signal(&stage, "cancelled");
        }
        signal(&stage, if result.is_ok() { "complete" } else { "error" });
        result
    }
}

#[cfg(test)]
#[test]
fn validate_manifest_only() -> Result<()> {
    let Some(path) = std::env::var_os("VAULT_CHECK_MANIFEST") else {
        return Ok(());
    };
    let mut pkg: Package = serde_json::from_slice(&std::fs::read(path)?)?;
    pkg.validate()?;
    pkg.organize()?;
    println!("Checked {} paths", pkg.files.len());
    Ok(())
}
