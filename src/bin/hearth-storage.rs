//! Operator-only host integration. No browser requests can run these commands.
use anyhow::{Context, Result, ensure};
use clap::{Parser, Subcommand};
use hearth::core::valid_id;
use std::{
    net::Ipv4Addr,
    path::{Path, PathBuf},
};

/// Optional operator-only storage commands. Never installed with the Mac app.
#[derive(Parser)]
struct Args {
    /// Existing Core directory to protect from host operations.
    #[arg(long)]
    data: PathBuf,
    #[command(subcommand)]
    operation: Operation,
}

fn main() -> Result<()> {
    let args = Args::parse();
    args.operation.run(&args.data)
}

#[derive(Subcommand)]
pub enum Operation {
    /// Inspect or explicitly request a snapshot or scrub on an existing ZFS target.
    Zfs {
        #[arg(value_enum)]
        action: Maintenance,
        target: String,
        #[arg(long)]
        guid: u64,
        /// Omit for a dry run.
        #[arg(long)]
        apply: bool,
    },
    /// Print a private read-only Samba share definition for manual installation.
    SmbConfig {
        #[arg(long)]
        folder: PathBuf,
        #[arg(long)]
        name: String,
        /// Existing nonprivileged Samba/OS account.
        #[arg(long)]
        account: String,
        /// One private LAN client address.
        #[arg(long)]
        client: Ipv4Addr,
    },
    /// Preview or perform one user-authorized UDisks operation on USB media.
    #[cfg(target_os = "linux")]
    Media {
        #[arg(value_enum)]
        action: Action,
        /// The filesystem UUID and hardware serial must both match.
        #[arg(long)]
        uuid: String,
        #[arg(long)]
        serial: String,
        /// Omit for a dry run.
        #[arg(long)]
        apply: bool,
    },
}

fn samba(
    root: &Path,
    folder: &Path,
    name: &str,
    account: &str,
    client: Ipv4Addr,
) -> Result<String> {
    ensure!(
        valid_id(name) && !matches!(name, "global" | "homes" | "printers" | "ipc"),
        "invalid share name"
    );
    ensure!(
        valid_id(account) && !matches!(account, "root" | "nobody" | "guest"),
        "use a dedicated Samba account"
    );
    ensure!(
        client.is_private() || client.is_loopback(),
        "choose a private LAN client"
    );
    let root = root.canonicalize()?;
    ensure!(
        root.join("instance").is_file() && root.join("state.json").is_file(),
        "expected a Core directory"
    );
    let dir = folder.canonicalize()?;
    ensure!(
        folder == dir && dir.is_dir() && dir.components().count() >= 3,
        "choose a canonical, absolute subdirectory"
    );
    ensure!(
        !dir.starts_with(&root) && !root.starts_with(&dir),
        "cannot share Core or its parents"
    );
    for path in [
        "/etc", "/dev", "/proc", "/sys", "/run", "/boot", "/root", "/var", "/private", "/usr",
        "/bin", "/sbin", "/System", "/Library",
    ] {
        ensure!(!dir.starts_with(path), "choose a dedicated data directory");
    }
    let path = dir.to_str().context("invalid path")?;
    ensure!(
        path.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_./- ".contains(&c))
            && path.trim() == path,
        "unsupported path characters"
    );
    for part in dir.ancestors() {
        ensure!(
            !part.join("instance").is_file() || !part.join("state.json").is_file(),
            "another Core directory"
        );
        ensure!(
            !part.join("recovery-keys").exists(),
            "private recovery directory"
        );
    }
    ensure!(
        !dir.components()
            .any(|c| c.as_os_str().to_string_lossy().starts_with('.')),
        "private directory"
    );
    Ok(format!(
        "[{name}]\n    path = {path}\n    read only = yes\n    guest ok = no\n    browseable = no\n    valid users = {account}\n    hosts allow = {client}\n    hosts deny = ALL\n    follow symlinks = no\n    wide links = no\n    write list =\n    admin users =\n    veto files = /.*/backups/recovery-keys/*.key/*.hearth/*.bundle/state.json/instance/workspace/\n"
    ))
}

impl Operation {
    pub fn run(self, root: &Path) -> Result<()> {
        match self {
            Self::Zfs {
                action,
                target,
                guid,
                apply,
            } => maintain(root, action, &target, guid, apply),
            Self::SmbConfig {
                folder,
                name,
                account,
                client,
            } => {
                print!("{}", samba(root, &folder, &name, &account, client)?);
                Ok(())
            }
            #[cfg(target_os = "linux")]
            Self::Media {
                action,
                uuid,
                serial,
                apply,
            } => media(root, action, &uuid, &serial, apply),
        }
    }
}

#[cfg(any(target_os = "linux", test))]
#[derive(clap::ValueEnum, Clone, Copy, Debug)]
pub enum Action {
    Mount,
    Unmount,
    Eject,
}

#[cfg(any(target_os = "linux", test))]
fn validate_media(
    root: &Path,
    action: Action,
    uuid: &str,
    serial: &str,
    data: &serde_json::Value,
) -> Result<String> {
    ensure!(
        uuid.len() >= 4
            && uuid.bytes().all(|c| c.is_ascii_hexdigit() || c == b'-')
            && serial.trim().len() >= 4,
        "invalid media identifiers"
    );
    let drives = data["blockdevices"]
        .as_array()
        .context("cannot inspect disks")?;
    let hits: Vec<_> = drives.iter().filter(|d| d["serial"] == serial).collect();
    ensure!(hits.len() == 1, "missing or ambiguous hardware serial");
    let d = hits[0];
    ensure!(
        d["type"] == "disk" && d["tran"] == "usb" && d["rm"] == true,
        "only removable USB media is eligible"
    );
    let parts = d["children"]
        .as_array()
        .context("expected a partitioned drive")?;
    ensure!(parts.len() == 1, "only single-partition media is eligible");
    let p = &parts[0];
    ensure!(
        p["type"] == "part"
            && p["children"].is_null()
            && p["uuid"] == uuid
            && matches!(p["fstype"].as_str(), Some("exfat" | "vfat" | "ext4")),
        "unsupported or changed partition"
    );
    fn matches_uuid(v: &serde_json::Value, id: &str) -> usize {
        usize::from(v["uuid"] == id)
            + v["children"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|c| matches_uuid(c, id))
                .sum::<usize>()
    }
    ensure!(
        drives.iter().map(|d| matches_uuid(d, uuid)).sum::<usize>() == 1,
        "ambiguous UUID"
    );
    let points = |node: &serde_json::Value| -> Result<Vec<PathBuf>> {
        node["mountpoints"]
            .as_array()
            .context("mount state unavailable")?
            .iter()
            .filter(|v| !v.is_null())
            .map(|v| Ok(PathBuf::from(v.as_str().context("invalid mount")?)))
            .collect()
    };
    ensure!(points(d)?.is_empty(), "busy device");
    let mounts = points(p)?;
    if matches!(action, Action::Unmount) {
        ensure!(
            mounts.len() == 1
                && (mounts[0].starts_with("/media") || mounts[0].starts_with("/run/media"))
                && !root.starts_with(&mounts[0]),
            "protected or unexpected mount"
        );
    } else {
        ensure!(mounts.is_empty(), "unmount first");
    }
    let node = p["name"].as_str().context("unknown device")?;
    ensure!(
        node.bytes().all(|c| c.is_ascii_alphanumeric()),
        "invalid device"
    );
    Ok(format!("/dev/{node}"))
}

#[cfg(target_os = "linux")]
fn media(root: &Path, action: Action, uuid: &str, serial: &str, apply: bool) -> Result<()> {
    use std::process::Command;
    let root = root.canonicalize()?;
    ensure!(root.join("instance").is_file(), "missing Core instance");
    let path = Path::new("/dev/disk/by-uuid").join(uuid);
    let verify = || -> Result<()> {
        let output = Command::new("/usr/bin/lsblk")
            .args([
                "--json",
                "--tree",
                "--output",
                "NAME,TYPE,TRAN,SERIAL,RM,FSTYPE,UUID,MOUNTPOINTS",
            ])
            .output()?;
        ensure!(output.status.success(), "cannot verify USB media");
        let data = serde_json::from_slice(&output.stdout)?;
        let node = validate_media(&root, action, uuid, serial, &data)?;
        ensure!(
            path.canonicalize()? == Path::new(&node),
            "device link changed"
        );
        Ok(())
    };
    verify()?;
    let args: &[&str] = match action {
        Action::Mount => &["mount", "--options", "ro,nosuid,nodev,noexec"],
        Action::Unmount => &["unmount"],
        Action::Eject => &["power-off"],
    };
    if !apply {
        println!("Dry run. Verified removable USB volume {uuid} for {action:?}. No changes made.");
        return Ok(());
    }
    verify()?;
    let result = Command::new("/usr/bin/udisksctl")
        .args(args)
        .arg("--block-device")
        .arg(&path)
        .status()?;
    ensure!(result.success(), "UDisks declined the operation");
    Ok(())
}

#[derive(Clone, Copy, clap::ValueEnum)]
pub enum Maintenance {
    Scrub,
    Snapshot,
}
fn validate_target(mode: Maintenance, target: &str) -> Result<()> {
    ensure!(
        target
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphabetic)
            && target
                .split('/')
                .all(|part| !matches!(part, "" | "." | "..")
                    && part
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))),
        "expected a pool or dataset name"
    );
    ensure!(
        !matches!(mode, Maintenance::Scrub) || !target.contains('/'),
        "scrubs apply to pools"
    );
    Ok(())
}
fn maintenance_plan(
    mode: Maintenance,
    target: &str,
    expected: u64,
    identity: &str,
    stamp: u64,
) -> Result<Vec<String>> {
    validate_target(mode, target)?;
    ensure!(
        expected != 0 && identity.trim_end() == format!("{target}\t{expected}"),
        "ZFS identity changed or unavailable"
    );
    match mode {
        Maintenance::Scrub => Ok(vec!["scrub".into(), target.into()]),
        Maintenance::Snapshot => Ok(vec!["snapshot".into(), format!("{target}@hearth-{stamp}")]),
    }
}
fn maintain(root: &Path, mode: Maintenance, target: &str, guid: u64, apply: bool) -> Result<()> {
    use std::process::Command;
    ensure!(
        root.join("instance").is_file() && root.join("state.json").is_file(),
        "expected a Core directory"
    );
    let binary = match mode {
        Maintenance::Snapshot => "zfs",
        Maintenance::Scrub => "zpool",
    };
    let bin = [
        "/usr/sbin",
        "/sbin",
        "/usr/local/zfs/bin",
        "/usr/local/sbin",
    ]
    .iter()
    .map(|dir| Path::new(dir).join(binary))
    .find(|p| p.is_file())
    .context("OpenZFS utility unavailable")?;
    let now = hearth::core::now();
    validate_target(mode, target)?;
    let check = || -> Result<Vec<String>> {
        let out = Command::new(&bin)
            .args(["list", "-H", "-p", "-o", "name,guid", target])
            .output()?;
        ensure!(out.status.success(), "cannot read ZFS identity");
        maintenance_plan(mode, target, guid, std::str::from_utf8(&out.stdout)?, now)
    };
    let args = check()?;
    if !apply {
        println!(
            "Dry run. Verified {target} ({guid}) for {}. No changes made.",
            args[0]
        );
        return Ok(());
    }
    let args = check()?;
    ensure!(
        Command::new(bin).args(args).status()?.success(),
        "OpenZFS operation failed"
    );
    Ok(())
}

#[test]
fn zfs_maintenance_accepts_only_one_matching_target() {
    use Maintenance::*;
    let plan = |mode, target, guid| maintenance_plan(mode, target, guid, "vault\t123\n", 10);
    assert_eq!(plan(Scrub, "vault", 123).unwrap(), ["scrub", "vault"]);
    assert_eq!(
        plan(Snapshot, "vault", 123).unwrap(),
        ["snapshot", "vault@hearth-10"]
    );
    assert!(plan(Snapshot, "vault", 124).is_err());
    assert!(plan(Snapshot, "-r", 123).is_err());
    assert!(plan(Snapshot, "vault@name", 123).is_err());
    assert!(maintenance_plan(Scrub, "vault/sub", 123, "vault/sub\t123", 10).is_err());
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn protects_core_and_only_emits_restricted_samba_config() -> Result<()> {
        let tmp = tempfile::Builder::new().prefix("hearth-share-").tempdir()?;
        let root = tmp.path().join("private");
        hearth::core::Core::initialize(&root)?;
        let path = tmp.path().canonicalize()?.join("photos");
        std::fs::create_dir(&path)?;
        let share =
            |p: &Path, name: &str| samba(&root, p, name, "alex", Ipv4Addr::new(192, 168, 1, 11));
        assert!(share(&root.canonicalize()?, "data").is_err());
        assert!(share(&path, "bad\n[other]").is_err());
        #[cfg(target_os = "linux")]
        if path.starts_with("/tmp") {
            let out = share(&path, "photos")?;
            for item in [
                "read only = yes",
                "valid users = alex",
                "hosts deny = ALL",
                "follow symlinks = no",
            ] {
                assert!(out.contains(item));
            }
        }
        Ok(())
    }
    #[test]
    fn refuses_replacement_mounts_clones_and_busy_ejection() {
        let mut data = json!({"blockdevices":[{"type":"disk","name":"sda","rm":true,"tran":"usb","serial":"test-id","mountpoints":[null],"children":[{"name":"sda1","type":"part","uuid":"abcd","fstype":"exfat","mountpoints":[null]}]}]});
        let check = |action, data: &serde_json::Value| {
            validate_media(
                Path::new("/media/usb/core"),
                action,
                "abcd",
                "test-id",
                data,
            )
        };
        assert!(check(Action::Mount, &data).is_ok());
        assert!(check(Action::Eject, &data).is_ok());
        data["blockdevices"][0]["children"][0]["mountpoints"] = json!(["/media/usb"]);
        assert!(check(Action::Unmount, &data).is_err());
        assert!(check(Action::Eject, &data).is_err());
        data["blockdevices"][0]["children"][0]["mountpoints"] = json!(["/media/other"]);
        assert!(check(Action::Unmount, &data).is_ok());
        let same = data["blockdevices"][0].clone();
        data["blockdevices"].as_array_mut().unwrap().push(same);
        assert!(check(Action::Unmount, &data).is_err());
        data["blockdevices"][0]["serial"] = json!("different");
        assert!(check(Action::Unmount, &data).is_err());
    }
}
