//! Host inventory metadata. A label, device node or mount path never identifies a drive.
use super::*;
use serde::Deserialize;
use std::{
    fs,
    io::Write,
    time::{Duration, Instant},
};
use tempfile::NamedTempFile;

#[derive(Default, Debug, Serialize)]
pub(super) struct Details {
    serial: Option<String>,
    bus: Option<String>,
    #[serde(skip)]
    wwn: Option<String>,
    smart: Option<bool>,
    temperature: Option<i64>,
    layers: Vec<Layer>,
    identity: Option<String>,
    ambiguous: bool,
    history: Vec<Sample>,
}

#[derive(Debug, Serialize)]
struct Layer {
    name: String,
    kind: String,
    fs: Option<String>,
    size: Option<u64>,
    parent: String,
    mount: Option<String>,
    uuid: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    space: Option<Space>,
}

#[derive(Debug, Serialize)]
struct Space {
    capacity: u64,
    available: u64,
}

#[cfg(any(target_os = "linux", test))]
fn layer_space(node: &Value) -> Option<Space> {
    fn bytes(v: &Value) -> Option<u64> {
        v.as_u64().or_else(|| v.as_str()?.parse().ok())
    }
    let capacity = bytes(&node["fssize"])?;
    let available = bytes(&node["fsavail"])?;
    (capacity > 0 && available <= capacity).then_some(Space {
        capacity,
        available,
    })
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Sample {
    at: u64,
    smart: Option<bool>,
    temperature: Option<i64>,
}
#[derive(Serialize, Deserialize)]
struct Known {
    name: String,
    model: Option<String>,
    size: u64,
    seen: u64,
    history: Vec<Sample>,
}
type Book = BTreeMap<String, Known>;

fn identity(d: &Device) -> Option<String> {
    let stable = |s: &String| {
        let s = s.trim().to_ascii_lowercase();
        !matches!(
            s.as_str(),
            "none"
                | "unknown"
                | "n/a"
                | "default string"
                | "not specified"
                | "123456789"
                | "to be filled by o.e.m."
        ) && s.len() >= 4
            && s.len() <= 256
            && s.chars()
                .any(|c| c.is_ascii_alphanumeric() && c != '0' && c != 'x')
    };
    let key = if let Some(id) = d.details.wwn.as_ref().filter(|s| stable(s)) {
        format!("wwn:{id}")
    } else {
        let serial = d.details.serial.as_ref().filter(|s| stable(s))?;
        format!("serial:{:?}:{serial}", d.model)
    };
    let hash = orion::hash::digest(key.as_bytes()).ok()?;
    Some(
        hash.as_ref()[..16]
            .iter()
            .map(|x| format!("{x:02x}"))
            .collect(),
    )
}

// Record the last 24 changes or six-hour observations. Keep the book bounded even
// on a host which sees many different USB devices.
fn reconcile(book: &mut Book, devices: &mut [Device], at: u64) -> Vec<Value> {
    let mut ids = BTreeMap::new();
    for d in devices.iter() {
        if let Some(k) = identity(d) {
            *ids.entry(k).or_insert(0) += 1;
        }
    }
    for d in devices.iter_mut() {
        let Some(id) = identity(d) else { continue };
        if ids[&id] != 1 || book.get(&id).is_some_and(|p| p.size != d.size) {
            d.details.ambiguous = true;
            continue;
        }
        let known = book.entry(id.clone()).or_insert_with(|| Known {
            name: d.name.clone(),
            model: d.model.clone(),
            size: d.size,
            seen: at,
            history: vec![],
        });
        known.name.clone_from(&d.name);
        known.seen = at;
        let meta = &mut d.details;
        if (meta.smart.is_some() || meta.temperature.is_some())
            && known.history.first().is_none_or(|v| {
                v.smart != meta.smart
                    || v.temperature != meta.temperature
                    || at.saturating_sub(v.at) >= 21_600_000
            })
        {
            known.history.insert(
                0,
                Sample {
                    at,
                    smart: meta.smart,
                    temperature: meta.temperature,
                },
            );
            known.history.truncate(24);
        }
        meta.identity = Some(id);
        meta.history.clone_from(&known.history);
    }
    while book.len() > 128 {
        let key = book.iter().min_by_key(|(_, k)| k.seen).unwrap().0.clone();
        book.remove(&key);
    }
    // Missing metadata can be a permission change. Defer an offline assertion in that case.
    let incomplete = devices.iter().any(|d| d.details.identity.is_none());
    book.iter().filter(|(id,_)| !ids.contains_key(*id)).map(|(id,k)|
        json!({"id":id,"last":k.name,"seen":k.seen,"model":k.model,"size":k.size,"uncertain":incomplete})).collect()
}

fn load(path: &Path) -> anyhow::Result<Book> {
    match path.symlink_metadata() {
        Ok(m) => anyhow::ensure!(
            m.is_file() && m.len() < 1024 * 1024,
            "invalid drive history"
        ),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Book::new()),
        Err(e) => return Err(e.into()),
    }
    let book: Book = serde_json::from_slice(&fs::read(path)?)?;
    anyhow::ensure!(
        book.len() <= 128 && book.values().all(|k| k.history.len() <= 24),
        "invalid drive history"
    );
    Ok(book)
}
fn persist(root: &Path, book: &Book) -> anyhow::Result<()> {
    let mut file = NamedTempFile::new_in(root)?;
    file.write_all(&serde_json::to_vec(book)?)?;
    file.as_file().sync_all()?;
    file.persist(root.join("drives-v1.json"))?;
    Ok(())
}
fn string(v: &Value, key: &str) -> Option<String> {
    v.get(key)?
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= 256)
        .map(str::to_owned)
}

#[cfg(any(target_os = "linux", test))]
fn linux_layers(parent: &str, v: &Value, out: &mut Vec<Layer>) {
    for c in v["children"].as_array().into_iter().flatten() {
        let Some(name) = string(c, "name") else {
            continue;
        };
        out.push(Layer {
            name: name.clone(),
            kind: string(c, "type").unwrap_or_default(),
            fs: string(c, "fstype"),
            size: c["size"].as_u64(),
            parent: parent.into(),
            mount: string(c, "mountpoint"),
            space: layer_space(c),
            uuid: string(c, "uuid"),
        });
        linux_layers(&name, c, out);
    }
}
#[cfg(any(target_os = "linux", test))]
fn enrich_linux(ds: &mut [Device], data: &Value) {
    for node in data["blockdevices"].as_array().into_iter().flatten() {
        if node["type"] != "disk" {
            continue;
        }
        if let Some(d) = ds
            .iter_mut()
            .find(|d| node["name"] == d.name && node["size"].as_u64() == Some(d.size))
        {
            d.details.wwn = string(node, "wwn");
            d.details.serial = string(node, "serial");
            d.details.bus = string(node, "tran");
            if d.model.is_none() {
                d.model = string(node, "model");
            }
            // A superfloppy disk can contain a filesystem directly, with no partition.
            if let Some(fs) = string(node, "fstype") {
                d.details.layers.push(Layer {
                    name: d.name.clone(),
                    kind: "disk filesystem".into(),
                    fs: Some(fs),
                    size: Some(d.size),
                    parent: d.name.clone(),
                    mount: string(node, "mountpoint"),
                    space: layer_space(node),
                    uuid: string(node, "uuid"),
                });
            }
            linux_layers(&d.name, node, &mut d.details.layers);
        }
    }
}

#[cfg(any(target_os = "macos", test))]
pub(super) fn mac_partitions(data: &plist::Value) -> Details {
    let mut meta = Details::default();
    let Some(d) = data.as_dictionary() else {
        return meta;
    };
    for child in d
        .get("Partitions")
        .and_then(|v| v.as_array())
        .into_iter()
        .flatten()
    {
        let Some(p) = child.as_dictionary() else {
            continue;
        };
        let get = |k: &str| p.get(k)?.as_string().map(str::to_owned);
        let Some(name) = get("DeviceIdentifier") else {
            continue;
        };
        meta.layers.push(Layer {
            name: name.clone(),
            kind: "partition".into(),
            fs: get("Content"),
            size: p.get("Size").and_then(|x| x.as_unsigned_integer()),
            parent: d
                .get("DeviceIdentifier")
                .and_then(|x| x.as_string())
                .unwrap_or("")
                .into(),
            mount: get("MountPoint"),
            space: None,
            uuid: get("VolumeUUID"),
        });
    }
    meta
}
#[cfg(any(target_os = "macos", test))]
fn apfs(ds: &mut [Device], data: &Value) {
    for c in data["Containers"].as_array().into_iter().flatten() {
        let Some(container) = string(c, "ContainerReference") else {
            continue;
        };
        for store in c["PhysicalStores"].as_array().into_iter().flatten() {
            let Some(base) = string(store, "DeviceIdentifier") else {
                continue;
            };
            for d in ds
                .iter_mut()
                .filter(|d| d.details.layers.iter().any(|p| p.name == base))
            {
                d.details.layers.push(Layer {
                    name: container.clone(),
                    kind: "APFS container".into(),
                    fs: None,
                    size: c["CapacityCeiling"].as_u64(),
                    parent: base.clone(),
                    mount: None,
                    space: None,
                    uuid: None,
                });
                for v in c["Volumes"].as_array().into_iter().flatten() {
                    let Some(name) = string(v, "DeviceIdentifier") else {
                        continue;
                    };
                    d.details.layers.push(Layer {
                        name,
                        kind: "APFS volume".into(),
                        fs: string(v, "Name"),
                        size: None,
                        parent: container.clone(),
                        mount: string(v, "MountPoint"),
                        space: None,
                        uuid: string(v, "VolumeUUID"),
                    });
                }
            }
        }
    }
}

#[cfg(unix)]
fn command(paths: &[&str], args: &[&str], end: Instant) -> Option<Vec<u8>> {
    let binary = paths.iter().find(|s| Path::new(s).is_file())?;
    let timeout = end
        .checked_duration_since(Instant::now())?
        .min(Duration::from_secs(2));
    capture(binary, args, timeout, 4 * 1024 * 1024)
}
fn smart(d: &mut Device, v: &Value) {
    // smartctl's nonzero status may indicate a real drive failure. Inspect the
    // returned JSON, never infer good health from an exit code or a missing value.
    if let Some(s) = string(v, "serial_number") {
        if d.details
            .serial
            .as_ref()
            .is_some_and(|existing| existing != &s)
        {
            return;
        }
        d.details.serial = Some(s);
    }
    if let Some(passed) = v["smart_status"]["passed"].as_bool() {
        d.details.smart = Some(passed);
    }
    d.details.temperature = v["temperature"]["current"]
        .as_i64()
        .filter(|t| (-50..=150).contains(t));
}

pub(super) fn scan(
    root: &Path,
    instance: &[u8],
    devices: &mut Option<Vec<Device>>,
    at: u64,
) -> Value {
    let end = Instant::now() + Duration::from_secs(7);
    let same_instance =
        || !instance.is_empty() && fs::read(root.join("instance")).is_ok_and(|id| id == instance);
    let mut book = same_instance()
        .then(|| load(&root.join("drives-v1.json")).ok())
        .flatten();
    let mut missing = vec![];
    let enabled = std::env::var("HEARTH_SMART").as_deref() == Ok("1");
    if let Some(ds) = devices {
        #[cfg(target_os = "linux")]
        if let Some(data) = command(
            &["/usr/bin/lsblk", "/bin/lsblk"],
            &[
                "--json",
                "--bytes",
                "--tree",
                "--output",
                "NAME,TYPE,SIZE,MODEL,SERIAL,WWN,TRAN,FSTYPE,UUID,MOUNTPOINT,FSSIZE,FSAVAIL",
            ],
            end,
        )
        .and_then(|v| serde_json::from_slice::<Value>(&v).ok())
        {
            enrich_linux(ds, &data);
        }
        #[cfg(target_os = "macos")]
        {
            if let Some(v) = super::mac::probe("/usr/sbin/diskutil", &["apfs", "list", "-plist"])
                .and_then(|v| serde_json::to_value(v).ok())
            {
                apfs(ds, &v);
            }
            for d in ds.iter_mut() {
                let Some(v) = command(&["/usr/sbin/diskutil"], &["info", "-plist", &d.name], end)
                    .and_then(|s| plist::Value::from_reader(std::io::Cursor::new(s)).ok())
                    .and_then(|v| serde_json::to_value(v).ok())
                else {
                    continue;
                };
                if v["DeviceIdentifier"] != d.name {
                    continue;
                }
                d.model = string(&v, "MediaName");
                d.removable = v["RemovableMedia"].as_bool();
                d.media = v["SolidState"]
                    .as_bool()
                    .map(|s| if s { "SSD" } else { "Rotational" }.to_owned());
                d.details.bus = string(&v, "BusProtocol");
                d.details.serial = string(&v, "SerialNumber");
                d.details.wwn = string(&v, "WWN");
                d.details.smart = match v["SMARTStatus"].as_str() {
                    Some("Verified") => Some(true),
                    Some("Failing") => Some(false),
                    _ => None,
                };
            }
        }
        #[cfg(unix)]
        if enabled {
            for d in ds.iter_mut() {
                // Only sanitized whole-device names from the OS inventory reach this probe.
                let path = format!("/dev/{}", d.name);
                let bin = [
                    "/usr/sbin/smartctl",
                    "/opt/homebrew/sbin/smartctl",
                    "/usr/local/sbin/smartctl",
                ];
                if let Some(v) =
                    command(&bin, &["-n", "standby", "-j", "-i", "-H", "-A", &path], end)
                        .and_then(|s| serde_json::from_slice(&s).ok())
                {
                    smart(d, &v);
                }
            }
        }
        let mut mem = Book::new();
        let data = book.as_mut().unwrap_or(&mut mem);
        missing = reconcile(data, ds, at);
        if !data.is_empty()
            && book.is_some()
            && (!same_instance() || persist(root, book.as_ref().unwrap()).is_err())
        {
            book = None;
        }
    }
    json!({"historyAvailable":book.is_some(),"missing":missing,"smartEnabled":enabled,"pools":pools(end)})
}

fn pools(end: Instant) -> Value {
    #[cfg(unix)]
    let output = command(
        &[
            "/usr/sbin/zpool",
            "/sbin/zpool",
            "/usr/local/zfs/bin/zpool",
            "/usr/local/sbin/zpool",
        ],
        &["list", "-H", "-p", "-o", "name,health,size,alloc,free,guid"],
        end,
    );
    #[cfg(not(unix))]
    let output: Option<Vec<u8>> = None;
    let zfs = output.map(|s| parse_pools(&String::from_utf8_lossy(&s)));
    #[cfg(unix)]
    let datasets=zfs.as_ref().and_then(|_|command(&["/usr/sbin/zfs","/sbin/zfs","/usr/local/zfs/bin/zfs","/usr/local/sbin/zfs"],
        &["list","-H","-p","-o","name,guid,used,avail,mountpoint"],end)).map(|bytes|{
        String::from_utf8_lossy(&bytes).lines().take(256).filter_map(|line|{
            let fields=line.split('\t').collect::<Vec<_>>();
            (fields.len()==5).then(||json!({"name":fields[0],"guid":fields[1],"used":fields[2].parse::<u64>().ok(),
                "available":fields[3].parse::<u64>().ok(),"path":fields[4]}))
        }).collect::<Vec<_>>()
    });
    #[cfg(not(unix))]
    let datasets: Option<Vec<Value>> = None;
    let md = fs::read_to_string("/proc/mdstat")
        .ok()
        .map(|s| parse_md(&s));
    json!({"zfs":zfs,"datasets":datasets,"md":md})
}
fn parse_pools(s: &str) -> Vec<Value> {
    s.lines()
        .filter_map(|line| {
            let mut cols = line.split('\t');
            let (name, state) = (cols.next()?, cols.next()?);
            let number = |v:Option<&str>| v.and_then(|n| n.parse::<u64>().ok());
            let (size,used,free)=(number(cols.next()),number(cols.next()),number(cols.next()));
            Some(
                json!({"name":name,"health":state,"size":size,"used":used,"free":free,"guid":cols.next()}),
            )
        })
        .collect()
}
fn parse_md(s: &str) -> Vec<Value> {
    let mut arr = Vec::new();
    for chunk in s.split("\n\n") {
        let Some(head) = chunk
            .lines()
            .find(|l| l.starts_with("md") && l.contains(" : "))
        else {
            continue;
        };
        let (name, rest) = head.split_once(" : ").unwrap();
        let degraded = chunk
            .split_whitespace()
            .any(|v| v.starts_with('[') && v.contains('_'))
            || head.contains("(F)");
        arr.push(json!({"name":name,"layout":rest.split_whitespace().nth(1),"degraded":degraded,
             "active":rest.starts_with("active "),"rebuilding":chunk.contains("recovery =")||chunk.contains("resync =")}));
    }
    arr
}

#[cfg(test)]
mod tests {
    use super::*;
    fn drive(name: &str, serial: &str) -> Device {
        let mut d = Device {
            name: name.into(),
            model: Some("External".into()),
            size: 4096,
            media: None,
            removable: Some(true),
            details: Details::default(),
        };
        d.details.serial = Some(serial.into());
        d
    }
    #[test]
    fn remembers_media_across_restart_and_never_matches_a_reused_path() {
        let tmp = tempfile::tempdir().unwrap();
        let mut book = Book::new();
        let mut a = drive("sda", "1234A");
        smart(
            &mut a,
            &json!({"smart_status":{"passed":false},"temperature":{"current":55}}),
        );
        reconcile(&mut book, std::slice::from_mut(&mut a), 1);
        persist(tmp.path(), &book).unwrap();
        let path = tmp.path().join("drives-v1.json");
        assert!(!fs::read_to_string(&path).unwrap().contains("1234A"));
        let mut book = load(&path).unwrap();
        let missing = reconcile(&mut book, &mut [drive("sda", "1234B")], 2);
        assert_eq!(missing[0]["uncertain"], false);
        let mut returned = drive("sdc", "1234A");
        reconcile(&mut book, std::slice::from_mut(&mut returned), 3);
        assert_eq!(returned.details.identity, a.details.identity);
        assert_eq!(returned.details.history[0].smart, Some(false));
        assert!(returned.details.smart.is_none());
    }
    #[test]
    fn missing_and_duplicate_identifiers_are_untrusted() {
        let mut book = Book::new();
        let mut ds = [
            drive("sda", "twin"),
            drive("sdb", "twin"),
            drive("sdc", "000000"),
        ];
        reconcile(&mut book, &mut ds, 10);
        assert!(book.is_empty() && ds.iter().all(|d| d.details.identity.is_none()));
        assert!(ds[0].details.ambiguous);
        reconcile(&mut book, &mut [drive("sda", "different")], 11);
        assert_eq!(reconcile(&mut book, &mut ds, 12)[0]["uncertain"], true);
    }
    #[test]
    fn links_apfs_and_linux_layers_without_counting_them_as_disks() {
        let mut ds = [drive("sda", "")];
        enrich_linux(
            &mut ds,
            &json!({"blockdevices":[{"name":"sda","type":"disk","size":4096,"serial":"unique","tran":"usb","children":[{"name":"sda1","type":"part","mountpoint":"/media/test","fstype":"exfat","fssize":"4000","fsavail":1250}]}]}),
        );
        assert_eq!(
            ds[0].details.layers[0].mount.as_deref(),
            Some("/media/test")
        );
        assert_eq!(
            ds[0].details.layers[0].space.as_ref().unwrap().available,
            1250
        );
        assert!(layer_space(&json!({"size":50,"fsavail":30})).is_none());
        assert!(layer_space(&json!({"fssize":40,"fsavail":41})).is_none());
        apfs(
            &mut ds,
            &json!({"Containers":[{"ContainerReference":"disk8","PhysicalStores":[{"DeviceIdentifier":"sda1"}],"Volumes":[{"DeviceIdentifier":"disk8s1","Name":"Archive"}]}]}),
        );
        assert_eq!(ds[0].details.layers.len(), 3);
        assert_eq!(ds[0].details.layers[2].parent, "disk8");
        assert_eq!(parse_pools("vault\tDEGRADED\t120\t30\t90")[0]["free"], 90);
        assert_eq!(
            parse_md("md0 : active raid1 sda1[0]\n 123 blocks [2/1] [U_]")[0]["degraded"],
            true
        );
    }
}
