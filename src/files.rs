//! All output paths are explicit and must be new. Stage on the destination volume.
use anyhow::{Context, Result, ensure};
use orion::aead::SecretKey;
use std::{
    fs::File,
    io::{Read, Write},
    path::Path,
};
use tempfile::NamedTempFile;

pub(crate) fn read(path: &Path, limit: usize) -> Result<Vec<u8>> {
    ensure!(
        path.symlink_metadata()?.is_file(),
        "expected a regular file"
    );
    let file = File::open(path).with_context(|| format!("open {}", path.display()))?;
    let mut data = Vec::new();
    file.take(limit as u64 + 1).read_to_end(&mut data)?;
    ensure!(data.len() <= limit, "input exceeds {limit} bytes");
    Ok(data)
}

fn parent(path: &Path) -> &Path {
    path.parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
}

pub(crate) fn stage(path: &Path) -> Result<NamedTempFile> {
    ensure!(
        !path.try_exists()?,
        "destination already exists: {}",
        path.display()
    );
    Ok(NamedTempFile::new_in(parent(path))?)
}

pub(crate) fn publish(file: NamedTempFile, path: &Path) -> Result<()> {
    file.as_file().sync_all()?;
    file.persist_noclobber(path)
        .with_context(|| format!("publish {}", path.display()))?;
    #[cfg(unix)]
    File::open(parent(path))?.sync_all()?;
    Ok(())
}

pub(crate) fn write(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut file = stage(path)?;
    file.write_all(bytes)?;
    publish(file, path)
}

pub(crate) fn new_key(path: &Path) -> Result<SecretKey> {
    let key = SecretKey::generate()?;
    write(path, key.unprotected_as_ref())?;
    Ok(key)
}

pub(crate) fn read_key(path: &Path) -> Result<SecretKey> {
    let bytes = read(path, 32)?;
    ensure!(bytes.len() == 32, "invalid key file");
    Ok(SecretKey::try_from(bytes.as_slice())?)
}

#[cfg(test)]
thread_local! {
    pub(crate) static FAIL_AFTER_RENAME: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}
#[cfg(test)]
pub(crate) fn fault(after: bool) -> std::io::Result<()> {
    if FAIL_AFTER_RENAME.get() == Some(after) {
        FAIL_AFTER_RENAME.set(None);
        return Err(std::io::Error::other("simulated write fault"));
    }
    Ok(())
}

// SMB acknowledges ordinary fsync/FLUSH, but macOS F_FULLFSYNC is unsupported.
// Keep the stronger local-disk behavior for Core and the SQLite Library.
pub(crate) fn sync_storage(file: &File) -> Result<()> {
    #[cfg(target_os = "macos")]
    if rustix::fs::fstatfs(file)?.f_flags & 0x00001000 == 0 {
        rustix::fs::fsync(file)?;
        return Ok(());
    }
    file.sync_all()?;
    Ok(())
}

pub(crate) fn sync_storage_directory(path: &Path) -> Result<()> {
    sync_storage(&File::open(path)?)
}

// Original bodies become authoritative only when the SQLite revision commits.
// Exclusive creation avoids overwrites without requiring SMB hard-link support.
pub(crate) fn write_original(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(path)
        .with_context(|| format!("create {}", path.display()))?;
    let result = (|| {
        file.write_all(bytes)?;
        sync_storage(&file)?;
        sync_storage_directory(parent(path))
    })();
    if result.is_err() {
        drop(file);
        let _ = std::fs::remove_file(path);
    }
    result
}

pub(crate) fn sync_storage_directory_fd(file: &std::fs::File) -> anyhow::Result<()> {
    // Directory durability uses ordinary fsync, including on SMB.
    rustix::fs::fsync(file)?;
    Ok(())
}
pub(crate) fn available_storage(path: &std::path::Path) -> anyhow::Result<u64> {
    if let Ok(stat) = rustix::fs::statvfs(path) {
        return Ok(stat.f_bavail.saturating_mul(stat.f_frsize));
    }
    let mut child = std::process::Command::new("/bin/df")
        .arg("-kP")
        .arg(path)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()?;
    let start = std::time::Instant::now();
    while child.try_wait()?.is_none() {
        if start.elapsed() > std::time::Duration::from_secs(5) {
            let _ = child.kill();
            let _ = child.wait();
            anyhow::bail!("Storage capacity query timed out");
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let result = child.wait_with_output()?;
    anyhow::ensure!(result.status.success(), "Storage capacity is unavailable");
    let text = String::from_utf8(result.stdout)?;
    for line in text.lines().skip(1) {
        let parts: Vec<_> = line.split_whitespace().collect();
        if let Some(i) = parts.iter().position(|s| s.ends_with('%'))
            && i > 0
        {
            let blocks: u64 = parts[i - 1].parse()?;
            return Ok(blocks.saturating_mul(1024));
        }
    }
    anyhow::bail!("Storage capacity is unavailable")
}
