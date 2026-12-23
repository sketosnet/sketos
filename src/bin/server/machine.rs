//! macOS launchd service. Only the administrator group can read the one-use
//! enrollment code. Console is separate from the mode-0700 household store.
use super::Host;
use anyhow::{Context, Result, ensure};
use std::{
    fs::{self, File},
    io::{ErrorKind, Write},
    os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
    path::Path,
    sync::Arc,
    thread,
    time::Duration,
};

const BASE: &str = "/Library/Application Support/Hearth";
const CONSOLE: &str = "/Library/Application Support/Hearth/Console";
const KEY: &str = "/Library/Application Support/Hearth/Console/enroll";

pub fn prepare(data: &Path, port: u16) -> Result<()> {
    let base = Path::new(BASE);
    let store = base.join("Data");
    ensure!(
        port == 8787 && data == store.join("core"),
        "unexpected launch configuration"
    );
    let uid = rustix::process::geteuid().as_raw();
    let gid = rustix::process::getegid().as_raw();
    let owner = fs::read_to_string(base.join("service-id"))?;
    ensure!(
        uid != 0 && uid == gid && owner.trim() == uid.to_string(),
        "unexpected service account"
    );
    for (dir, user, group, mode) in [
        (base, 0, 0, 0o755),
        (&store, uid, gid, 0o700),
        (Path::new(CONSOLE), uid, 80, 0o750),
    ] {
        let m = dir.symlink_metadata()?;
        ensure!(
            m.is_dir() && m.uid() == user && m.gid() == group && m.mode() & 0o777 == mode,
            "unsafe service permissions"
        );
    }

    // This empty fixture belongs to the service and is otherwise writable.
    // The OS write profile must block it before Core touches any user state.
    let guard = base.join("write-probe");
    let m = guard.symlink_metadata()?;
    ensure!(
        m.is_file() && m.uid() == uid && m.mode() & 0o777 == 0o600 && m.nlink() == 1,
        "wrong probe"
    );
    let denied = File::options()
        .write(true)
        .custom_flags(rustix::fs::OFlags::NOFOLLOW.bits() as i32)
        .open(&guard);
    ensure!(
        matches!(denied, Err(ref e) if e.kind()==ErrorKind::PermissionDenied),
        "service write restriction inactive"
    );
    let marker = store.join("first-install");
    if marker.try_exists()? {
        ensure!(
            marker.symlink_metadata()?.is_file(),
            "invalid installation marker"
        );
        if !data.try_exists()? {
            Core::initialize(data)?;
        }
        fs::remove_file(marker)?;
    }
    let m = data.symlink_metadata()?;
    ensure!(
        m.is_dir() && m.uid() == uid && m.mode() & 0o777 == 0o700,
        "unsafe household directory"
    );
    Ok(())
}

use hearth::core::Core;

pub fn clear() -> Result<()> {
    match fs::remove_file(KEY) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.into()),
    }
}

pub fn publish(token: &str) -> Result<()> {
    write_console(Path::new(KEY), token)
}

pub fn label(name: &str) -> Result<()> {
    write_console(&Path::new(CONSOLE).join("name"), name)
}

fn write_console(path: &Path, value: &str) -> Result<()> {
    let mut temp = tempfile::NamedTempFile::new_in(CONSOLE)?;
    ensure!(
        temp.as_file().metadata()?.gid() == 80,
        "admin group missing"
    );
    temp.write_all(value.as_bytes())?;
    temp.as_file()
        .set_permissions(fs::Permissions::from_mode(0o640))?;
    temp.as_file().sync_all()?;
    temp.persist(path)?;
    Ok(())
}

pub fn start(host: &Host) -> Result<()> {
    let pending = host
        .service
        .lock()
        .ok()
        .context("Core lock")?
        .publish_setup(true)?;
    if pending {
        let owner = Arc::downgrade(&host.service);
        thread::Builder::new()
            .name("hearth-enrollment".into())
            .spawn(move || {
                loop {
                    thread::sleep(Duration::from_secs(30));
                    let Some(service) = owner.upgrade() else {
                        return;
                    };
                    let Ok(mut service) = service.lock() else {
                        return;
                    };
                    match service.publish_setup(false) {
                        Ok(true) => (),
                        Ok(false) => return,
                        Err(_) => hearth::diagnostics::write(
                            "server",
                            "WARN",
                            format_args!("Could not refresh the enrollment code"),
                        ),
                    }
                }
            })?;
    }
    Ok(())
}
