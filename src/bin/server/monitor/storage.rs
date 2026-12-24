//! Enumerate mounted filesystems separately from block devices. Never open raw drives.
mod manager;
use hearth::core::now;
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

#[derive(Debug, Serialize)]
struct Mount {
    name: String,
    #[serde(serialize_with = "serialize_path")]
    path: PathBuf,
    fs: String,
    capacity: Option<u64>,
    available: Option<u64>,
    readonly: bool,
    core: bool,
    network: bool,
    selectable: bool,
    analytics: bool,
}

fn is_network(kind: &str) -> bool {
    matches!(
        kind,
        "cifs"
            | "smb3"
            | "smbfs"
            | "nfs"
            | "nfs4"
            | "afpfs"
            | "webdav"
            | "davfs"
            | "fuse.sshfs"
            | "sshfs"
    )
}

fn selectable_mount(path: &Path, readonly: bool) -> bool {
    !readonly
        && ![
            "/System", "/dev", "/proc", "/sys", "/run", "/boot", "/private", "/var/lib", "/var/run",
        ]
        .iter()
        .any(|prefix| path.starts_with(prefix))
        && ![
            "Recovery",
            "Preboot",
            "VM",
            "Update",
            "Hardware",
            "xarts",
            "iSCPreboot",
        ]
        .iter()
        .any(|name| path.file_name().is_some_and(|v| v == *name))
}

fn serialize_path<S: serde::Serializer>(p: &Path, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str(&p.to_string_lossy())
}

#[derive(Debug, Serialize)]
struct Device {
    name: String,
    size: u64,
    media: Option<String>,
    model: Option<String>,
    removable: Option<bool>,
    #[serde(flatten)]
    details: manager::Details,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DiskCounters {
    pub traffic: [u64; 4],
    pub busy_ms: Option<u64>,
}
pub type Counters = BTreeMap<String, DiskCounters>;

/// The machine service has no reason to enumerate attached media or run
/// external utilities. Query free space on its own volume only.
#[allow(clippy::unnecessary_cast)]
pub fn local_capacity(root: &Path) -> Value {
    let stat = rustix::fs::statvfs(root).ok();
    let mounts: Vec<_> = stat
        .iter()
        .map(|s| Mount {
            name: "Sketos data volume".into(),
            path: root.to_owned(),
            fs: String::new(),
            capacity: (s.f_blocks as u64).checked_mul(s.f_frsize as u64),
            available: (s.f_bavail as u64).checked_mul(s.f_frsize as u64),
            readonly: false,
            core: true,
            network: false,
            selectable: false,
            analytics: false,
        })
        .collect();
    json!({"at":now(),"localOnly":true,"mountsAvailable":stat.is_some(),"mounts":mounts,
        "devices":[], "manager":{"historyAvailable":false,"smartEnabled":false,"missing":[],"pools":{}}})
}

#[allow(clippy::unnecessary_cast)]
fn computer_capacity() -> Value {
    let path = if cfg!(target_os = "macos") {
        Path::new("/System/Volumes/Data")
    } else {
        Path::new("/")
    };
    rustix::fs::statvfs(path).ok().map(|stat|json!({"capacity":(stat.f_blocks as u64).checked_mul(stat.f_frsize as u64),"available":(stat.f_bavail as u64).checked_mul(stat.f_frsize as u64)})).unwrap_or(Value::Null)
}

pub fn discover(root: &Path, instance: &[u8]) -> Value {
    let volumes = platform::mounts();
    let mut devices = platform::devices();
    let mounts_available = volumes.is_some();
    let mut mounts = volumes.unwrap_or_default();
    for mount in &mut mounts {
        mount.selectable = selectable_mount(&mount.path, mount.readonly);
        mount.analytics = mount.network || selectable_mount(&mount.path, false);
    }
    for mount in &mut mounts {
        let external = matches!(
            mount.fs.as_str(),
            "fuse" | "fuse.apfs" | "fuse.apfs-fuse" | "apfs" | "fuseblk"
        );
        let missing =
            !matches!((mount.capacity, mount.available), (Some(t), Some(f)) if t > 0 && f <= t);
        if (mount.network || (external && missing))
            && let Some((capacity, available)) = reported_capacity(&mount.path)
        {
            mount.capacity = Some(capacity);
            mount.available = Some(available);
        }
    }
    mounts.sort_by(|a, b| a.path.cmp(&b.path));
    if let Some(best) = mounts
        .iter_mut()
        .filter(|v| root.starts_with(&v.path))
        .max_by_key(|v| v.path.components().count())
    {
        best.core = true;
    }
    mounts.sort_by_key(|m| !m.core);
    let at = now();
    let report = manager::scan(root, instance, &mut devices, at);
    json!({"at":at,"computer":computer_capacity(),"mountsAvailable":mounts_available,"mounts":mounts,"devices":devices,"manager":report})
}

fn parse_capacity(output: &[u8], path: &str) -> Option<(u64, u64)> {
    let text = std::str::from_utf8(output).ok()?;
    for line in text.lines().skip(1) {
        // After unplugging, df may return the parent filesystem instead.
        let Some(row) = line.strip_suffix(path) else {
            continue;
        };
        if !row.ends_with(char::is_whitespace) {
            continue;
        }
        let fields: Vec<_> = row.split_whitespace().collect();
        if let Some(values) = fields.windows(4).next_back() {
            if !values[3].ends_with('%') {
                continue;
            }
            let total = values[0].parse::<u64>().ok()?.checked_mul(1024)?;
            let _used = values[1].parse::<u64>().ok()?;
            let available = values[2].parse::<u64>().ok()?.checked_mul(1024)?;
            if total > 0 && available <= total {
                return Some((total, available));
            }
        }
    }
    None
}
#[cfg(unix)]
fn reported_capacity(path: &Path) -> Option<(u64, u64)> {
    let path = path.to_str()?;
    let binary = if Path::new("/bin/df").exists() {
        "/bin/df"
    } else {
        "/usr/bin/df"
    };
    parse_capacity(
        &capture(
            binary,
            &["-kP", path],
            std::time::Duration::from_secs(2),
            64 * 1024,
        )?,
        path,
    )
}
#[cfg(not(unix))]
fn reported_capacity(_path: &Path) -> Option<(u64, u64)> {
    None
}

pub fn io() -> Counters {
    platform::io()
}

#[cfg(target_os = "linux")]
use linux as platform;
#[cfg(target_os = "macos")]
use mac as platform;

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
mod platform {
    use super::*;
    pub fn mounts() -> Option<Vec<Mount>> {
        None
    }
    pub fn devices() -> Option<Vec<Device>> {
        None
    }
    pub fn io() -> Counters {
        Counters::new()
    }
}

#[cfg(any(target_os = "linux", test))]
mod linux {
    use super::*;
    #[cfg(target_os = "linux")]
    use std::fs;
    fn unescape(s: &str) -> String {
        s.replace("\\040", " ")
            .replace("\\011", "\t")
            .replace("\\012", "\n")
            .replace("\\134", "\\")
    }

    // Read mount metadata for local and network volumes; never probe remote capacity.
    fn parse_mount(line: &str) -> Option<Mount> {
        let (a, b) = line.split_once(" - ")?;
        let mut right = b.split_whitespace();
        let kind = right.next()?;
        if !is_network(kind)
            && !matches!(
                kind,
                "ext2"
                    | "ext3"
                    | "ext4"
                    | "xfs"
                    | "btrfs"
                    | "zfs"
                    | "exfat"
                    | "vfat"
                    | "ntfs"
                    | "ntfs3"
                    | "f2fs"
                    | "hfsplus"
                    | "jfs"
                    | "udf"
                    | "bcachefs"
                    | "apfs"
                    | "fuse.apfs"
                    | "fuse.apfs-fuse"
                    | "fuseblk"
                    | "fuse"
            )
        {
            return None;
        }
        let name = unescape(right.next()?);
        let mut left = a.split_whitespace().skip(3);
        let root = left.next()?;
        if root != "/" && kind != "btrfs" && !is_network(kind) {
            return None;
        }
        let path = PathBuf::from(unescape(left.next()?));
        if !path.is_absolute() {
            return None;
        }
        let readonly = left.next()?.split(',').any(|opt| opt == "ro");
        // A read-only FUSE filesystem under an external mount directory may
        // be APFS or another data disk. Exclude generic virtual FUSE mounts.
        if kind == "fuse" && !(readonly && (path.starts_with("/mnt") || path.starts_with("/media")))
        {
            return None;
        }
        Some(Mount {
            name,
            path,
            fs: kind.into(),
            capacity: None,
            available: None,
            readonly,
            core: false,
            network: is_network(kind),
            selectable: false,
            analytics: false,
        })
    }

    #[cfg(target_os = "linux")]
    pub(super) fn mounts() -> Option<Vec<Mount>> {
        let input = fs::read_to_string("/proc/self/mountinfo").ok()?;
        Some(
            input
                .lines()
                .filter_map(parse_mount)
                .map(|mut m| {
                    if !m.network
                        && let Ok(stat) = rustix::fs::statvfs(&m.path)
                    {
                        let unit = if stat.f_frsize == 0 {
                            stat.f_bsize
                        } else {
                            stat.f_frsize
                        };
                        m.capacity = stat.f_blocks.checked_mul(unit);
                        m.available = stat.f_bavail.checked_mul(unit);
                    }
                    m
                })
                .collect(),
        )
    }
    #[cfg(test)]
    #[test]
    fn readonly_external_fuse_mount_is_visible() {
        let mount=parse_mount("48 25 0:77 / /mnt/mobile-vault ro,nosuid,nodev - fuse /dev/fuse ro,user_id=0,allow_other").unwrap();
        assert!(mount.readonly);
        assert_eq!(mount.path, Path::new("/mnt/mobile-vault"));
        assert!(!selectable_mount(&mount.path, mount.readonly));
        assert!(parse_mount("48 25 0:77 / /run/user/1000/doc rw - fuse portal rw").is_none());
    }

    fn digits(s: &str) -> bool {
        !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
    }

    // Exclude partitions, loop devices, software RAID and device-mapper layers. In a VM
    // these can be virtual disks, so the console deliberately calls them devices.
    fn whole(name: &str) -> bool {
        ["sd", "hd", "vd", "xvd", "dasd"].iter().any(|prefix| {
            name.strip_prefix(prefix)
                .is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_lowercase()))
        }) || name
            .strip_prefix("nvme")
            .and_then(|s| s.split_once('n'))
            .is_some_and(|(a, b)| digits(a) && digits(b))
            || name.strip_prefix("mmcblk").is_some_and(digits)
            || name.strip_prefix("pmem").is_some_and(digits)
    }

    #[cfg(target_os = "linux")]
    pub(super) fn devices() -> Option<Vec<Device>> {
        let input = fs::read_to_string("/proc/partitions").ok()?;
        Some(
            input
                .lines()
                .filter_map(|line| {
                    let mut row = line.split_whitespace().skip(2);
                    let size = row.next()?.parse::<u64>().ok()?.checked_mul(1024)?;
                    let name = row.next()?;
                    if !whole(name) {
                        return None;
                    }
                    let root = Path::new("/sys/block").join(name);
                    let field = |file: &str| {
                        fs::read_to_string(root.join(file))
                            .ok()
                            .map(|v| v.trim().to_owned())
                            .filter(|v| !v.is_empty())
                    };
                    let media = match field("queue/rotational").as_deref() {
                        Some("1") => Some("Rotational".into()),
                        Some("0") => Some("Non-rotational".into()),
                        _ => None,
                    };
                    Some(Device {
                        details: Default::default(),
                        name: name.to_owned(),
                        size,
                        media,
                        model: field("device/model"),
                        removable: field("removable").map(|s| s == "1"),
                    })
                })
                .collect(),
        )
    }

    fn diskstats(line: &str) -> Option<(String, DiskCounters)> {
        let v: Vec<_> = line.split_whitespace().collect();
        if !whole(v.get(2)?) {
            return None;
        }
        let n = |i: usize| v.get(i)?.parse::<u64>().ok();
        Some((
            v[2].into(),
            DiskCounters {
                traffic: [
                    n(5)?.checked_mul(512)?,
                    n(9)?.checked_mul(512)?,
                    n(3)?.checked_add(n(7)?)?,
                    n(6)?.checked_add(n(10)?)?,
                ],
                busy_ms: n(12),
            },
        ))
    }
    #[cfg(target_os = "linux")]
    pub(super) fn io() -> Counters {
        fs::read_to_string("/proc/diskstats")
            .unwrap_or_default()
            .lines()
            .filter_map(diskstats)
            .collect()
    }

    #[cfg(test)]
    #[test]
    fn includes_network_mounts_but_excludes_partitions_and_bind_files() {
        let row = r"712 1 8:1 / /media/Mobile\040Vault ro,relatime - exfat /dev/sda1 ro";
        let vol = parse_mount(row).unwrap();
        assert!(vol.readonly && vol.path == Path::new("/media/Mobile Vault"));
        assert!(
            parse_mount("1 2 0:1 / /remote rw - cifs //host/share rw")
                .unwrap()
                .network
        );
        assert!(parse_mount("1 2 8:1 /etc/test /test rw - ext4 /dev/vda1 rw").is_none());
        for name in [
            "sda2",
            "lo",
            "nvme0n1p2",
            "mmcblk0p1",
            "md0",
            "dm-0",
            "loop0",
        ] {
            assert!(!whole(name));
        }
        for name in ["sdb", "vdz", "nvme0n2", "mmcblk1", "xvda"] {
            assert!(whole(name));
        }
        let data = diskstats("8 0 sda 2 0 5 4 7 0 8 5 0 3 4").unwrap();
        assert_eq!(data.1.traffic, [2560, 4096, 9, 9]);
        assert_eq!(data.1.busy_ms, Some(3));
        assert!(diskstats("8 1 sda1 2 0 5 4 7 0 8 5").is_none());
    }
}

#[cfg(any(target_os = "macos", test))]
mod mac {
    use super::*;
    use plist::Value as Plist;

    fn disks(data: &Plist) -> Option<Vec<Device>> {
        let list = data
            .as_dictionary()?
            .get("AllDisksAndPartitions")?
            .as_array()?;
        Some(
            list.iter()
                .filter_map(|item| {
                    let disk = item.as_dictionary()?;
                    let name = disk.get("DeviceIdentifier")?.as_string()?;
                    let suffix = name.strip_prefix("disk")?;
                    if suffix.is_empty() || !suffix.bytes().all(|n| n.is_ascii_digit()) {
                        return None;
                    }
                    Some(Device {
                        details: manager::mac_partitions(item),
                        name: name.into(),
                        size: disk.get("Size")?.as_unsigned_integer()?,
                        media: None,
                        model: None,
                        removable: None,
                    })
                })
                .collect(),
        )
    }

    fn driver_counts(data: &Plist) -> Counters {
        data.as_array()
            .into_iter()
            .flatten()
            .filter_map(|driver| {
                let entry = driver.as_dictionary()?;
                let id = entry.get("IORegistryEntryID")?.as_unsigned_integer()?;
                let stats = entry.get("Statistics")?.as_dictionary()?;
                let n = |key: &str| stats.get(key)?.as_unsigned_integer();
                let ops = n("Operations (Read)")?.checked_add(n("Operations (Write)")?)?;
                let ms = n("Total Time (Read)")?.checked_add(n("Total Time (Write)")?)? / 1_000_000;
                Some((
                    id.to_string(),
                    DiskCounters {
                        traffic: [n("Bytes (Read)")?, n("Bytes (Write)")?, ops, ms],
                        busy_ms: None,
                    },
                ))
            })
            .collect()
    }

    #[cfg(target_os = "macos")]
    pub(super) fn probe(binary: &str, args: &[&str]) -> Option<Plist> {
        let bytes = capture(
            binary,
            args,
            std::time::Duration::from_secs(3),
            8 * 1024 * 1024,
        )?;
        Plist::from_reader(std::io::Cursor::new(bytes)).ok()
    }

    #[cfg(all(test, unix))]
    #[test]
    fn probe_limits_output_and_reaps_a_slow_child() {
        use std::time::Duration;
        let timeout = Duration::from_secs(3);
        assert_eq!(
            capture("/bin/echo", &["ok"], timeout, 3),
            Some(b"ok\n".to_vec())
        );
        assert!(capture("/bin/echo", &["too long"], timeout, 3).is_none());
        assert!(capture("/bin/sleep", &["3"], Duration::from_millis(50), 100).is_none());
    }

    #[cfg(target_os = "macos")]
    pub(super) fn devices() -> Option<Vec<Device>> {
        disks(&probe(
            "/usr/sbin/diskutil",
            &["list", "-plist", "physical"],
        )?)
    }

    fn listed_mount(line: &str) -> Option<Mount> {
        let (source, rest) = line.split_once(" on ")?;
        let (path, options) = rest.rsplit_once(" (")?;
        let mut flags = options.strip_suffix(')')?.split(',').map(str::trim);
        let kind = flags.next()?;
        if (!is_network(kind)
            && !matches!(
                kind,
                "apfs" | "hfs" | "exfat" | "msdos" | "ntfs" | "zfs" | "udf"
            ))
            || !Path::new(path).is_absolute()
        {
            return None;
        }
        Some(Mount {
            name: source.rsplit('@').next()?.into(),
            path: PathBuf::from(path),
            fs: kind.into(),
            capacity: None,
            available: None,
            readonly: flags.any(|v| v == "read-only"),
            core: false,
            network: is_network(kind),
            selectable: false,
            analytics: false,
        })
    }
    #[cfg(test)]
    fn network_mount(line: &str) -> Option<Mount> {
        listed_mount(line).filter(|mount| mount.network)
    }
    #[cfg(target_os = "macos")]
    pub(super) fn mounts() -> Option<Vec<Mount>> {
        let bytes = capture(
            "/sbin/mount",
            &[],
            std::time::Duration::from_secs(3),
            1024 * 1024,
        )?;
        Some(
            String::from_utf8_lossy(&bytes)
                .lines()
                .filter_map(listed_mount)
                .map(|mut mount| {
                    if !mount.network
                        && let Ok(stat) = rustix::fs::statvfs(&mount.path)
                    {
                        mount.capacity = stat.f_blocks.checked_mul(stat.f_frsize);
                        mount.available = stat.f_bavail.checked_mul(stat.f_frsize);
                    }
                    mount
                })
                .collect(),
        )
    }
    #[test]
    fn parses_network_mounts_without_querying_servers() {
        let mount=network_mount("//alex@nas/Household on /Volumes/Household Data (smbfs, nodev, nosuid, mounted by alex)").unwrap();
        assert!(mount.network && mount.capacity.is_none());
        assert_eq!(mount.path, Path::new("/Volumes/Household Data"));
        assert_eq!(mount.name, "nas/Household");
        assert!(network_mount("/dev/disk3 on /Volumes/Disk (apfs, local)").is_none());
        assert!(
            network_mount("nas:/photos on /Volumes/Photos (nfs, read-only)")
                .unwrap()
                .readonly
        );
    }

    #[cfg(target_os = "macos")]
    pub(super) fn io() -> Counters {
        probe(
            "/usr/sbin/ioreg",
            &["-a", "-r", "-c", "IOBlockStorageDriver", "-d", "1"],
        )
        .as_ref()
        .map(driver_counts)
        .unwrap_or_default()
    }

    #[cfg(test)]
    #[test]
    fn mac_metadata_excludes_partitions_and_counts_each_driver_once() {
        let data=Plist::from_reader_xml(br#"<plist version="1.0"><dict><key>AllDisksAndPartitions</key><array>
            <dict><key>DeviceIdentifier</key><string>disk2</string><key>Size</key><integer>1000</integer></dict>
            <dict><key>DeviceIdentifier</key><string>disk2s1</string><key>Size</key><integer>500</integer></dict>
            </array></dict></plist>"#.as_slice()).unwrap();
        assert_eq!(disks(&data).unwrap().len(), 1);
        let drivers=Plist::from_reader_xml(br#"<plist version="1.0"><array><dict>
            <key>IORegistryEntryID</key><integer>125</integer><key>Statistics</key><dict>
            <key>Bytes (Read)</key><integer>1234</integer><key>Bytes (Write)</key><integer>456</integer>
            <key>Operations (Read)</key><integer>42</integer><key>Operations (Write)</key><integer>38</integer>
            <key>Total Time (Read)</key><integer>4000000</integer><key>Total Time (Write)</key><integer>5000000</integer>
            </dict></dict></array></plist>"#.as_slice()).unwrap();
        assert_eq!(driver_counts(&drivers)["125"].traffic, [1234, 456, 80, 9]);
    }
}

// A wedged system utility must not stop sampling or grow the worker indefinitely.
// Read the pipe while the utility runs so large property lists cannot deadlock it.
#[cfg(unix)]
fn capture(
    binary: &str,
    args: &[&str],
    timeout: std::time::Duration,
    limit: usize,
) -> Option<Vec<u8>> {
    use rustix::fs::{OFlags, fcntl_setfl};
    use std::{
        io::{ErrorKind, Read},
        process::{Command, Stdio},
        time::{Duration, Instant},
    };
    let mut child = Command::new(binary)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let start = Instant::now();
    let result = (|| {
        let mut pipe = child.stdout.take()?;
        fcntl_setfl(&pipe, OFlags::NONBLOCK).ok()?;
        let mut data = Vec::new();
        let mut buf = [0; 16384];
        while start.elapsed() < timeout {
            match pipe.read(&mut buf) {
                Ok(0) => {
                    if let Some(status) = child.try_wait().ok()? {
                        // smartctl encodes device faults in its exit bitmask while
                        // still emitting valid health data. Other programs must succeed.
                        let smart = binary.ends_with("/smartctl")
                            && status.code().is_some_and(|c| c & 3 == 0);
                        return (status.success() || smart).then_some(data);
                    }
                }
                Ok(n) if data.len() + n <= limit => {
                    data.extend_from_slice(&buf[..n]);
                    continue;
                }
                Err(ref e) if e.kind() == ErrorKind::WouldBlock => {}
                _ => return None,
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        None
    })();
    if result.is_none() {
        let _ = child.kill();
        let _ = child.wait();
    }
    result
}

#[cfg(test)]
mod destination_tests {
    use super::*;
    #[test]
    fn parses_smb_capacity_and_rejects_invalid_reports() {
        let report=b"Filesystem 1024-blocks Used Available Capacity Mounted on\n//host/share 950585404 745369816 205215588 79% /Volumes/Family Files\n";
        assert_eq!(
            parse_capacity(report, "/Volumes/Family Files"),
            Some((950585404 * 1024, 205215588 * 1024))
        );
        assert!(
            parse_capacity(
                b"Filesystem Blocks Used Available Capacity Mounted\nshare 10 2 99 20% /share\n",
                "/share"
            )
            .is_none()
        );
        assert!(parse_capacity(b"unavailable", "/share").is_none());
    }
    #[test]
    fn external_capacity_requires_the_exact_mounted_path() {
        let df=b"Filesystem Blocks Used Available Capacity Mounted\n/dev/fuse 2048 512 1536 25% /mnt/usb photos\n";
        assert_eq!(
            parse_capacity(df, "/mnt/usb photos"),
            Some((2097152, 1572864))
        );
        assert_eq!(parse_capacity(df, "/mnt/photos"), None);
        assert_eq!(
            parse_capacity(b"Header\n/dev/sda1 100 20 80 20% /\n", "/mnt/usb"),
            None
        );
        assert_eq!(
            parse_capacity(b"Header\n/dev/fuse 0 0 0 0% /mnt/usb\n", "/mnt/usb"),
            None
        );
    }
    #[test]
    fn hides_system_mounts_without_restricting_manual_folder_paths() {
        for path in [
            "/System/Volumes/Data",
            "/System/Volumes/VM",
            "/Volumes/Recovery",
            "/proc",
            "/sys",
            "/dev",
            "/run/user",
            "/boot/efi",
        ] {
            assert!(!selectable_mount(Path::new(path), false), "{path}");
        }
        for path in ["/Volumes/Vault", "/mnt/nas", "/media/Photos", "/Library"] {
            assert!(selectable_mount(Path::new(path), false));
        }
        assert!(!selectable_mount(Path::new("/"), true));
    }
}
