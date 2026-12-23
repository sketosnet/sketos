//! Native macOS authorization for one selected local Library directory.
//! The password is handled exclusively by macOS, never sent to Sketos.
use anyhow::{Context, Result, ensure};
use std::path::{Component, Path, PathBuf};

fn validate(path: &Path) -> Result<()> {
    ensure!(
        path.is_absolute()
            && path.as_os_str().len() <= 4096
            && path
                .components()
                .all(|c| matches!(c, Component::RootDir | Component::Normal(_))),
        "choose an absolute Library folder"
    );
    ensure!(
        !path.to_string_lossy().chars().any(char::is_control),
        "invalid Library folder"
    );
    ensure!(
        path.file_name().is_some(),
        "choose a folder below the volume root"
    );
    Ok(())
}
fn normalized(path: &Path) -> Result<PathBuf> {
    validate(path)?;
    Ok(
        std::fs::canonicalize(path.parent().context("missing parent")?)?
            .join(path.file_name().unwrap()),
    )
}
fn provision(path: &Path, uid: u32, gid: u32) -> Result<()> {
    use rustix::fs::{Dir, Mode, OFlags, fchmod, fchown, fstat, fsync, mkdirat, open, openat};
    ensure!(
        uid > 0 && uid != u32::MAX && gid != u32::MAX,
        "invalid folder owner"
    );
    validate(path)?;
    // Do not resolve links under elevated privileges: walk the path approved
    // before authentication with no-follow directory descriptors.
    let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let mut parent = open("/", flags, Mode::empty())?;
    for component in path.parent().unwrap().components() {
        if let Component::Normal(name) = component {
            parent = openat(&parent, name, flags, Mode::empty())?;
        }
    }
    #[cfg(target_os = "macos")]
    ensure!(
        rustix::fs::fstatfs(&parent)?.f_flags & 0x1000 != 0,
        "Library must be local"
    );
    let name = path.file_name().unwrap();
    match mkdirat(&parent, name, Mode::from_raw_mode(0o700)) {
        Ok(()) => {}
        Err(rustix::io::Errno::EXIST) => {}
        Err(error) => return Err(error.into()),
    }
    let folder = openat(&parent, name, flags, Mode::empty())?;
    let stat = fstat(&folder)?;
    if stat.st_uid != uid {
        ensure!(stat.st_uid == 0, "folder belongs to another account");
        for entry in Dir::read_from(&folder)? {
            let entry = entry?;
            let name = entry.file_name().to_bytes();
            ensure!(
                name == b"." || name == b"..",
                "existing administrator-owned folder is not empty"
            );
        }
        fchown(
            &folder,
            Some(rustix::fs::Uid::from_raw(uid)),
            Some(rustix::fs::Gid::from_raw(gid)),
        )?;
    }
    fchmod(&folder, Mode::from_raw_mode(0o700))?;
    fsync(&folder)?;
    fsync(&parent)?;
    Ok(())
}
// This branch is reachable only in the separate process authorized by macOS.
#[cfg(target_os = "macos")]
pub fn run_privileged(args: &[std::ffi::OsString]) -> Result<()> {
    ensure!(
        rustix::process::geteuid().as_raw() == 0,
        "administrator authorization is required"
    );
    ensure!(args.len() == 3, "invalid Library setup request");
    provision(
        Path::new(&args[0]),
        args[1].to_str().context("invalid owner")?.parse()?,
        args[2].to_str().context("invalid group")?.parse()?,
    )
}
#[cfg(target_os = "macos")]
pub fn authorize(path: &Path) -> Result<()> {
    use std::{
        process::{Command, Stdio},
        sync::atomic::{AtomicBool, Ordering},
        time::{Duration, Instant},
    };
    static PENDING: AtomicBool = AtomicBool::new(false);
    ensure!(
        PENDING
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok(),
        "another authorization is already in progress"
    );
    struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            PENDING.store(false, Ordering::SeqCst);
        }
    }
    let _guard = Guard;
    let path = normalized(path)?;
    let uid = rustix::process::geteuid().as_raw();
    let gid = rustix::process::getegid().as_raw();
    ensure!(uid != 0, "Sketos must remain unprivileged");
    let quote = |value: &str| format!("'{}'", value.replace('\'', "'\\''"));
    let command = format!(
        "{} --setup-library {} {uid} {gid}",
        quote(
            std::env::current_exe()?
                .to_str()
                .context("invalid program path")?
        ),
        quote(path.to_str().context("invalid folder")?)
    );
    let apple = |value: &str| value.replace('\\', "\\\\").replace('"', "\\\"");
    let prompt = format!(
        "Sketos needs permission to set up the Library folder at {}.",
        path.display()
    );
    let script = format!(
        "do shell script \"{}\" with administrator privileges with prompt \"{}\"",
        apple(&command),
        apple(&prompt)
    );
    let mut child = Command::new("/usr/bin/osascript")
        .args(["-e", &script])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()?;
    let start = Instant::now();
    while child.try_wait()?.is_none() {
        if start.elapsed() > Duration::from_secs(180) {
            let _ = child.kill();
            let _ = child.wait();
            anyhow::bail!("authorization timed out");
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let output = child.wait_with_output()?;
    if !output.status.success() {
        if String::from_utf8_lossy(&output.stderr).contains("(-128)") {
            anyhow::bail!("authorization cancelled");
        }
        anyhow::bail!("Library directory setup was not completed");
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn creates_private_folder_and_preserves_existing_contents() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = std::fs::canonicalize(tmp.path())?.join("Library");
        let uid = rustix::process::geteuid().as_raw();
        let gid = rustix::process::getegid().as_raw();
        if uid == 0 {
            return Ok(());
        }
        provision(&path, uid, gid)?;
        std::fs::write(path.join("kept"), "original")?;
        provision(&path, uid, gid)?;
        assert_eq!(std::fs::read_to_string(path.join("kept"))?, "original");
        Ok(())
    }
    #[test]
    fn privileged_walk_rejects_replaced_parent_links() -> Result<()> {
        use std::os::unix::fs::symlink;
        let tmp = tempfile::tempdir()?;
        let root = std::fs::canonicalize(tmp.path())?;
        std::fs::create_dir(root.join("actual"))?;
        symlink(root.join("actual"), root.join("alias"))?;
        assert!(
            provision(
                &root.join("alias/Library"),
                rustix::process::geteuid().as_raw(),
                rustix::process::getegid().as_raw()
            )
            .is_err()
        );
        assert!(!root.join("actual/Library").exists());
        Ok(())
    }
    #[test]
    fn rejects_symlink_and_parent_traversal() -> Result<()> {
        use std::os::unix::fs::symlink;
        let tmp = tempfile::tempdir()?;
        let outside = tmp.path().join("outside");
        std::fs::create_dir(&outside)?;
        let path = std::fs::canonicalize(tmp.path())?.join("Library");
        symlink(&outside, &path)?;
        let uid = rustix::process::geteuid().as_raw();
        let gid = rustix::process::getegid().as_raw();
        assert!(provision(&path, uid, gid).is_err());
        assert!(normalized(Path::new("/Library/../etc")).is_err());
        assert!(std::fs::read_dir(outside)?.next().is_none());
        Ok(())
    }
}
