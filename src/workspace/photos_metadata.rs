//! Read-only extraction into typed fields; original bytes and manual edits remain authoritative.
use super::*;
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    process::Stdio,
    time::{Duration, Instant},
};
pub(super) const SCHEMA: &str = "CREATE TABLE photos_metadata(photo TEXT PRIMARY KEY REFERENCES photos_items(id),status TEXT NOT NULL, width INTEGER,height INTEGER,duration REAL,format TEXT,codec TEXT,captured_at TEXT,offset TEXT,make TEXT,model TEXT,lens TEXT,orientation INTEGER,latitude REAL,longitude REAL,altitude REAL,content_identifier TEXT,tags TEXT NOT NULL,error TEXT NOT NULL DEFAULT '');";
impl Catalog {
    pub fn metadata(&self, a: &Actor, id: &str) -> Result<Value> {
        let db = self.0.db()?;
        Self::owned(&db, a, id)?;
        let mut value = db.query_row("SELECT status,width,height,duration,format,codec,captured_at,offset,make,model,lens,orientation,latitude,longitude,altitude,content_identifier,tags,error FROM photos_metadata WHERE photo=?1",[id],|r|Ok(json!({"status":r.get::<_,String>(0)?,"metadata":{"width":r.get::<_,Option<i64>>(1)?,"height":r.get::<_,Option<i64>>(2)?,"duration":r.get::<_,Option<f64>>(3)?,"format":r.get::<_,Option<String>>(4)?,"codec":r.get::<_,Option<String>>(5)?,"captured_at":r.get::<_,Option<String>>(6)?,"offset":r.get::<_,Option<String>>(7)?,"make":r.get::<_,Option<String>>(8)?,"model":r.get::<_,Option<String>>(9)?,"lens":r.get::<_,Option<String>>(10)?,"orientation":r.get::<_,Option<i64>>(11)?,"latitude":r.get::<_,Option<f64>>(12)?,"longitude":r.get::<_,Option<f64>>(13)?,"altitude":r.get::<_,Option<f64>>(14)?,"content_identifier":r.get::<_,Option<String>>(15)?,"tags":serde_json::from_str::<Value>(&r.get::<_,String>(16)?).unwrap_or(Value::Null)},"error":r.get::<_,String>(17)?}))).optional()?.unwrap_or(json!({"status":"pending","metadata":null,"error":""}));
        value["inherited_capture"] = Value::Null;
        if value["metadata"]["captured_at"].is_null() {
            let mut q=db.prepare("SELECT p.id,m.captured_at,m.offset FROM photos_links l JOIN photos_items p ON p.id=l.photo JOIN photos_metadata m ON m.photo=p.id JOIN file_entries f ON f.id=p.file WHERE l.related=?1 AND l.kind='live' AND p.owner=?2 AND f.owner=?2 AND p.trashed=0 AND f.archived=0 AND m.status='ready' AND m.captured_at IS NOT NULL ORDER BY p.id LIMIT 2")?;
            let sources=q.query_map(params![id,a.user],|r|Ok(json!({"photo":r.get::<_,String>(0)?,"captured_at":r.get::<_,String>(1)?,"offset":r.get::<_,Option<String>>(2)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
            if sources.len() == 1 {
                value["inherited_capture"] = sources[0].clone();
            }
        }
        Ok(value)
    }
    pub fn extract_metadata(&self, a: &Actor, id: &str) -> Result<Value> {
        let (original, blob, _, _, root) = self.media(a, id)?;
        if self.metadata(a, id)?["status"] == "ready" {
            return self.metadata(a, id);
        }
        let extracted = extract(original);
        self.check_root(&blob.root, &root)?;
        let (_, current, _, _, _) = self.media(a, id)?;
        ensure!(
            current.sha256 == blob.sha256 && current.modified == blob.modified,
            "Original changed during extraction"
        );
        let (status, tags, error) = match extracted {
            Ok(tags) => ("ready", tags, ""),
            Err(_) => (
                "error",
                json!({}),
                "Metadata could not be read. Check format support and that exiftool is installed, then retry.",
            ),
        };
        let get = |names: &[&str]| -> Value {
            names
                .iter()
                .find_map(|n| {
                    tags.get(format!("Composite:{n}"))
                        .or_else(|| tags.get(*n))
                        .or_else(|| {
                            tags.as_object()?
                                .iter()
                                .find(|(key, _)| key.rsplit(':').next() == Some(*n))
                                .map(|(_, v)| v)
                        })
                        .filter(|v| !v.is_null())
                        .cloned()
                })
                .unwrap_or(Value::Null)
        };
        let width = get(&["ImageWidth", "ExifImageWidth", "SourceImageWidth"]);
        let height = get(&["ImageHeight", "ExifImageHeight", "SourceImageHeight"]);
        let duration = get(&["Duration"]);
        let format = get(&["FileType"]);
        let codec = get(&["CompressorID", "VideoCodec", "Compression"]);
        let (captured, offset) = capture_fields(&get);
        let make = get(&["Make"]);
        let model = get(&["Model"]);
        let lens = get(&["LensModel", "LensID"]);
        let orientation = get(&["Orientation"]);
        let latitude = coordinate(get(&["GPSLatitude"]), 90.0);
        let longitude = coordinate(get(&["GPSLongitude"]), 180.0);
        let altitude = get(&["GPSAltitude"]);
        let identifier = get(&["ContentIdentifier", "MediaGroupUUID"]);
        let sql_value = |v: &Value| -> rusqlite::types::Value {
            match v {
                Value::Null => rusqlite::types::Value::Null,
                Value::Number(n) => n
                    .as_i64()
                    .map(rusqlite::types::Value::Integer)
                    .or_else(|| n.as_f64().map(rusqlite::types::Value::Real))
                    .unwrap_or(rusqlite::types::Value::Null),
                Value::String(s) => rusqlite::types::Value::Text(s.clone()),
                _ => rusqlite::types::Value::Null,
            }
        };
        let db = self.0.db()?;
        let tx = crate::workspace::write_queue::transaction(&db)?;
        Self::owned(&tx, a, id)?;
        tx.execute("INSERT INTO photos_metadata VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19) ON CONFLICT(photo) DO UPDATE SET status=excluded.status,width=excluded.width,height=excluded.height,duration=excluded.duration,format=excluded.format,codec=excluded.codec,captured_at=excluded.captured_at,offset=excluded.offset,make=excluded.make,model=excluded.model,lens=excluded.lens,orientation=excluded.orientation,latitude=excluded.latitude,longitude=excluded.longitude,altitude=excluded.altitude,content_identifier=excluded.content_identifier,tags=excluded.tags,error=excluded.error",params![id,status,sql_value(&width),sql_value(&height),sql_value(&duration),sql_value(&format),sql_value(&codec),sql_value(&captured),sql_value(&offset),sql_value(&make),sql_value(&model),sql_value(&lens),sql_value(&orientation),sql_value(&latitude),sql_value(&longitude),sql_value(&altitude),sql_value(&identifier),serde_json::to_string(&tags)?,error])?;
        tx.commit()?;
        self.metadata(a, id)
    }
}
fn coordinate(value: Value, limit: f64) -> Value {
    if value
        .as_f64()
        .is_some_and(|v| v.is_finite() && v.abs() <= limit)
    {
        value
    } else {
        Value::Null
    }
}
fn timezone(s: &str) -> Option<String> {
    if s == "Z" {
        return Some("+00:00".into());
    }
    if !(s.len() == 5 || (s.len() == 6 && s.as_bytes().get(3) == Some(&b':'))) {
        return None;
    }
    let compact = s.replace(':', "");
    if compact.len() != 5 || !compact.is_ascii() || !matches!(compact.as_bytes()[0], b'+' | b'-') {
        return None;
    }
    let hour = compact[1..3].parse::<u8>().ok()?;
    let minute = compact[3..5].parse::<u8>().ok()?;
    if hour > 14 || minute > 59 || (hour == 14 && minute != 0) {
        return None;
    }
    Some(format!(
        "{}{}:{}",
        &compact[..1],
        &compact[1..3],
        &compact[3..]
    ))
}
fn timestamp(s: &str) -> Option<Option<String>> {
    if !s.is_ascii() || s.len() < 19 || s.len() > 64 {
        return None;
    }
    let date = s[..10].replace(':', "-");
    if !crate::workspace::valid_date(&date)
        || !matches!(s.as_bytes()[10], b' ' | b'T')
        || &s[13..14] != ":"
        || &s[16..17] != ":"
    {
        return None;
    }
    if !crate::workspace::valid_time(&s[11..16]) || s[17..19].parse::<u8>().ok()? > 59 {
        return None;
    }
    let mut rest = &s[19..];
    if let Some(fraction) = rest.strip_prefix('.') {
        let length = fraction.bytes().take_while(u8::is_ascii_digit).count();
        if length == 0 {
            return None;
        }
        rest = &fraction[length..];
    }
    if rest.is_empty() {
        Some(None)
    } else {
        timezone(rest).map(Some)
    }
}
fn capture_fields(get: &impl Fn(&[&str]) -> Value) -> (Value, Value) {
    if !get(&["MIMEType"])
        .as_str()
        .is_some_and(|mime| mime.starts_with("image/") || mime.starts_with("video/"))
    {
        return (Value::Null, Value::Null);
    }
    let explicit = get(&["OffsetTimeOriginal", "OffsetTime", "TimeZone"])
        .as_str()
        .and_then(timezone);
    for name in [
        "SubSecDateTimeOriginal",
        "DateTimeOriginal",
        "CreationDate",
        "CreateDate",
    ] {
        let value = get(&[name]);
        if let Some(date) = value.as_str()
            && let Some(suffix) = timestamp(date)
        {
            return (
                value,
                explicit
                    .or(suffix)
                    .map(Value::String)
                    .unwrap_or(Value::Null),
            );
        }
    }
    (Value::Null, Value::Null)
}
pub(super) fn import_fields(file: File) -> Result<(String, String, String, bool, places::Index)> {
    fields_from_tags(extract(file)?)
}
fn fields_from_tags(tags: Value) -> Result<(String, String, String, bool, places::Index)> {
    let get = |names: &[&str]| {
        names
            .iter()
            .find_map(|n| {
                tags.as_object()?
                    .iter()
                    .find(|(k, _)| k.rsplit(':').next() == Some(*n))
                    .map(|(_, v)| v.clone())
            })
            .unwrap_or(Value::Null)
    };
    let kind = match get(&["MIMEType"])
        .as_str()
        .and_then(|s| s.split('/').next())
    {
        Some("image") => "photo",
        Some("video") => "video",
        _ => anyhow::bail!("unsupported file"),
    };
    let (date, _) = capture_fields(&get);
    let identifier = get(&["ContentIdentifier", "MediaGroupUUID"]);
    let screenshot = [
        "UserComment",
        "ImageDescription",
        "Description",
        "Software",
        "Comment",
    ]
    .iter()
    .any(|key| {
        get(&[key]).as_str().is_some_and(|v| {
            matches!(
                v.trim().to_lowercase().as_str(),
                "screenshot" | "screen shot" | "screen capture"
            )
        })
    });
    let identifier = identifier.as_str().unwrap_or("").trim();
    Ok((
        date.as_str().unwrap_or("").to_owned(),
        kind.into(),
        if identifier.len() <= 256 {
            identifier.into()
        } else {
            String::new()
        },
        screenshot,
        places::Index {
            point: places::coordinates(&tags),
            model: get(&["Model", "CameraModelName"])
                .as_str()
                .unwrap_or("")
                .trim()
                .chars()
                .take(160)
                .collect(),
            serial: match get(&["BodySerialNumber", "CameraSerialNumber", "SerialNumber"]) {
                Value::String(v) => v.trim().chars().take(160).collect(),
                Value::Number(n) => n.to_string(),
                _ => String::new(),
            },
            tags,
        },
    ))
}
// Only the scan lookahead shares this process. A failed request discards
// the session before the source descriptor can be reused. The scanner then
// retries through its existing one-file path.
#[derive(Clone, Default)]
pub(super) struct ScanReader(
    #[cfg(target_os = "linux")] std::sync::Arc<std::sync::Mutex<Option<Session>>>,
);
impl ScanReader {
    pub(super) fn fields(
        &self,
        file: File,
    ) -> Result<(String, String, String, bool, places::Index)> {
        #[cfg(not(target_os = "linux"))]
        return import_fields(file);
        #[cfg(target_os = "linux")]
        {
            use std::os::fd::AsRawFd;
            let mut slot = self
                .0
                .lock()
                .map_err(|_| anyhow::anyhow!("metadata worker unavailable"))?;
            let mut session = match slot.take() {
                Some(s) => s,
                None => Session::start()?,
            };
            // Pass only a server-generated descriptor reference, never a
            // user filename or a path that could be swapped during the read.
            let path = format!("/proc/{}/fd/{}", std::process::id(), file.as_raw_fd());
            let tags = session.read(&path)?;
            *slot = Some(session);
            fields_from_tags(tags)
        }
    }
}

#[cfg(any(target_os = "linux", test))]
struct Session {
    child: std::process::Child,
    output: std::os::unix::net::UnixStream,
}
#[cfg(any(target_os = "linux", test))]
impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
#[cfg(any(target_os = "linux", test))]
impl Session {
    fn start() -> Result<Self> {
        use std::os::fd::OwnedFd;
        let (output, writer) = std::os::unix::net::UnixStream::pair()?;
        let child = crate::workspace::media_command("exiftool")
            .args(["-config", "", "-stay_open", "True", "-@", "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::from(OwnedFd::from(writer)))
            .stderr(Stdio::null())
            .spawn()?;
        Ok(Self { child, output })
    }
    fn read(&mut self, path: &str) -> Result<Value> {
        use std::io::Write;
        ensure!(
            path.starts_with('/') && !path.contains(['\r', '\n']),
            "invalid metadata input"
        );
        let input = self.child.stdin.as_mut().context("metadata input")?;
        writeln!(
            input,
            "-j\n-n\n-api\nLargeFileSupport=1\n-G1\n-u\n-echo3\nstatus=${{status}}\n{path}\n-execute1"
        )?;
        let start = Instant::now();
        let mut bytes = Vec::new();
        let mut buf = [0u8; 8192];
        while !bytes.ends_with(b"{ready1}\n") {
            let timeout = Duration::from_secs(30)
                .checked_sub(start.elapsed())
                .context("metadata timeout")?;
            self.output.set_read_timeout(Some(timeout))?;
            let n = self.output.read(&mut buf)?;
            ensure!(
                n > 0 && bytes.len() + n <= 1024 * 1024 + 32,
                "metadata response limit"
            );
            bytes.extend_from_slice(&buf[..n]);
        }
        let json = bytes
            .strip_suffix(b"status=0\n{ready1}\n")
            .context("metadata decoding failed")?;
        ensure!(json.len() <= 1024 * 1024, "metadata output limit");
        parse_tags(json)
    }
}

pub(super) fn extract(original: File) -> Result<Value> {
    let output = tempfile::tempfile()?;
    let mut child = crate::workspace::media_command("exiftool")
        .args([
            "-config",
            "",
            "-j",
            "-n",
            "-api",
            "LargeFileSupport=1",
            "-G1",
            "-u",
            "/dev/fd/0",
        ])
        .stdin(Stdio::from(original))
        .stdout(Stdio::from(output.try_clone()?))
        .stderr(Stdio::null())
        .spawn()?;
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            ensure!(status.success(), "Metadata decoding failed");
            break;
        }
        if start.elapsed() > Duration::from_secs(30) || output.metadata()?.len() > 1024 * 1024 {
            let _ = child.kill();
            let _ = child.wait();
            anyhow::bail!("Metadata extraction limit");
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    ensure!(
        output.metadata()?.len() <= 1024 * 1024,
        "Metadata output limit"
    );
    let mut output = output;
    output.seek(SeekFrom::Start(0))?;
    let mut bytes = Vec::new();
    output.take(1024 * 1024 + 1).read_to_end(&mut bytes)?;
    parse_tags(&bytes)
}
fn parse_tags(bytes: &[u8]) -> Result<Value> {
    let parsed: Value = serde_json::from_slice(bytes)?;
    let mut tags = parsed
        .as_array()
        .and_then(|v| v.first())
        .and_then(Value::as_object)
        .context("Invalid metadata output")?
        .clone();
    ensure!(
        !tags
            .keys()
            .any(|key| key.rsplit(':').next() == Some("Error")),
        "Unsupported original"
    );
    tags.retain(|key, _| {
        !matches!(
            key.rsplit(':').next().unwrap_or(key),
            "SourceFile"
                | "FileName"
                | "Directory"
                | "FilePermissions"
                | "FileModifyDate"
                | "FileAccessDate"
                | "FileInodeChangeDate"
                | "ExifToolVersion"
                | "FileSize"
        )
    });
    // Avoid publishing host-local paths or interpreting adjustment dates as capture dates.
    Ok(Value::Object(tags))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scan_session_matches_one_shot_metadata() -> Result<()> {
        if std::process::Command::new("exiftool")
            .arg("-ver")
            .output()
            .is_err()
        {
            return Ok(());
        }
        let mut reader = Session::start()?;
        for name in [
            "photos-live.jpg",
            "photos-live.mov",
            "photos.heic",
            "photos-live.jpg",
        ] {
            let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures")
                .join(name);
            let expected = import_fields(File::open(&path)?)?;
            assert_eq!(
                fields_from_tags(reader.read(path.to_str().unwrap())?)?,
                expected
            );
            #[cfg(target_os = "linux")]
            assert_eq!(ScanReader::default().fields(File::open(&path)?)?, expected);
        }
        assert!(reader.read("/nonexistent/hearth-missing.jpg").is_err());
        Ok(())
    }
    #[test]
    fn nonempty_v1_upgrade_and_unrelated_note_save_preserve_photos() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("core");
        Core::initialize(&path)?;
        let core = Core::open(&path)?;
        Workspace::open(&core)?.save(&core)?;
        let a = Actor {
            user: "alex".into(),
            admin: true,
        };
        let b = Actor {
            user: "bea".into(),
            admin: true,
        };
        let files = large_files::Catalog::open(&core)?;
        let j = files.begin(
            &a,
            &large_files::Begin {
                operation: core::token()?,
                name: "original.jpg".into(),
                size: 3,
                ..Default::default()
            },
            false,
        )?;
        files.append(&a, &j.id, 0, b"abc")?;
        files.prepare_verify(&a, &j.id)?;
        let (root, file, hash, stamp) = files.verify(&a, &j.id, |_| Ok(()))?;
        files.complete(&a, &j.id, &root, &file, &hash, stamp)?;
        let file = files.get_job(&a, &j.id)?.file;
        let c = Catalog::open(&core)?;
        let photo = c.attach(&a, &file, 1, "photo")?["id"]
            .as_str()
            .unwrap()
            .to_owned();
        c.edit(&a, &photo, "Preserved caption", "2020-01-02", false)?;
        let album = c.create_album(&a, "Old album")?["id"]
            .as_str()
            .unwrap()
            .to_owned();
        c.place(&a, &album, &photo, 42, "Old placement")?;
        // Simulate a genuine nonempty version-1 Library using disposable fixture metadata only.
        c.0.db()?.execute_batch("DROP TABLE photos_metadata;DROP TABLE photos_links;DROP TABLE photos_link_exclusions;DROP TABLE photos_sidecars;DROP TABLE photos_companion_trash;DROP TABLE photos_video_preferences;DELETE FROM photos_migrations WHERE version>1;")?;
        drop(c);
        let c = Catalog::open(&core)?;
        assert_eq!(
            c.0.db()?
                .query_row("SELECT MAX(version) FROM photos_migrations", [], |r| r
                    .get::<_, i64>(0))?,
            10
        );
        assert_eq!(
            c.list(&a, "", false)?["items"][0]["caption"],
            "Preserved caption"
        );
        assert_eq!(c.list(&a, "", false)?["items"][0]["taken_at"], "2020-01-02");
        assert_eq!(c.list(&b, "", false)?["items"], json!([]));
        assert!(c.media(&b, &photo).is_err());
        assert_eq!(c.album_items(&a, &album, "")?["items"][0]["position"], 42);
        assert_eq!(
            c.album_items(&a, &album, "")?["items"][0]["placement_caption"],
            "Old placement"
        );
        c.0.db()?.execute("INSERT INTO photos_metadata(photo,status,captured_at,tags) VALUES(?1,'ready','2019:01:02 03:04:05','{}')",[&photo])?;
        let mut workspace = Workspace::open(&core)?;
        workspace.enabled.insert(App::Notes);
        assert!(
            workspace
                .change(
                    App::Notes,
                    "alex",
                    "save",
                    Change {
                        op: core::token()?,
                        data: Some(Content {
                            title: "Unrelated note".into(),
                            body: "Notes writes preserve media rows".into(),
                            fields: BTreeMap::new()
                        }),
                        ..Default::default()
                    }
                )
                .is_ok()
        );
        workspace.save(&core)?;
        drop(c);
        let c = Catalog::open(&core)?;
        assert_eq!(
            c.metadata(&a, &photo)?["metadata"]["captured_at"],
            "2019:01:02 03:04:05"
        );
        assert_eq!(c.list(&a, "", false)?["items"][0]["taken_at"], "2020-01-02");
        assert_eq!(
            c.album_items(&a, &album, "")?["items"][0]["placement_caption"],
            "Old placement"
        );
        let (mut original, _, _, _, _) = c.media(&a, &photo)?;
        let mut bytes = Vec::new();
        original.read_to_end(&mut bytes)?;
        assert_eq!(bytes, b"abc");
        Ok(())
    }
    #[test]
    fn invalid_capture_dates_fall_back_and_coordinates_are_bounded() {
        let choose = |tags: Value| {
            capture_fields(&|names| {
                names
                    .iter()
                    .find_map(|n| tags.get(*n).cloned())
                    .unwrap_or(Value::Null)
            })
        };
        let (date, offset) = choose(
            json!({"MIMEType":"video/quicktime","SubSecDateTimeOriginal":"invalid","DateTimeOriginal":"0000:00:00 00:00:00","CreationDate":"2020:06:15 14:30:00-0400"}),
        );
        assert_eq!(date, "2020:06:15 14:30:00-0400");
        assert_eq!(offset, "-04:00");
        assert_eq!(
            choose(json!({"MIMEType":"video/quicktime","CreateDate":"0000:00:00 00:00:00"})),
            (Value::Null, Value::Null)
        );
        assert_eq!(
            choose(json!({"MIMEType":"application/xml","DateTimeOriginal":"2020:06:15 14:30:00"})),
            (Value::Null, Value::Null)
        );
        for invalid in [
            "2020:02:30 12:00:00",
            "2020:01:01 25:00:00",
            "2020:01:01 12:00:00+9900",
            "2020:01:01 12:00:00garbage",
        ] {
            assert!(timestamp(invalid).is_none());
        }
        assert_eq!(coordinate(json!(91.0), 90.0), Value::Null);
        assert_eq!(coordinate(json!(-181.0), 180.0), Value::Null);
        assert_eq!(coordinate(json!(-90.0), 90.0), json!(-90.0));
    }
    #[test]
    fn exif_capture_gps_and_manual_edits_survive_reextract() -> Result<()> {
        if std::process::Command::new("exiftool")
            .arg("-ver")
            .output()
            .is_err()
        {
            return Ok(());
        }
        let tmp = tempfile::tempdir()?;
        let image = tmp.path().join("fixture.jpg");
        ensure!(
            std::process::Command::new("ffmpeg")
                .args([
                    "-nostdin",
                    "-v",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "color=blue:s=64x48",
                    "-frames:v",
                    "1"
                ])
                .arg(&image)
                .status()?
                .success(),
            "Generate JPEG fixture"
        );
        ensure!(
            std::process::Command::new("exiftool")
                .args([
                    "-overwrite_original",
                    "-DateTimeOriginal=2020:06:15 14:30:00",
                    "-OffsetTimeOriginal=-04:00",
                    "-Make=Fixture camera",
                    "-Model=Test model",
                    "-GPSLatitude=40.25",
                    "-GPSLatitudeRef=N",
                    "-GPSLongitude=73.75",
                    "-GPSLongitudeRef=W"
                ])
                .arg(&image)
                .stdout(Stdio::null())
                .status()?
                .success(),
            "Set fixture EXIF"
        );
        let before = std::fs::read(&image)?;
        let path = tmp.path().join("core");
        Core::initialize(&path)?;
        let core = Core::open(&path)?;
        Workspace::open(&core)?.save(&core)?;
        let a = Actor {
            user: "alex".into(),
            admin: true,
        };
        let b = Actor {
            user: "bea".into(),
            admin: true,
        };
        let files = large_files::Catalog::open(&core)?;
        let j = files.begin(
            &a,
            &large_files::Begin {
                operation: core::token()?,
                name: "fixture.jpg".into(),
                size: before.len() as u64,
                ..Default::default()
            },
            false,
        )?;
        files.append(&a, &j.id, 0, &before)?;
        files.prepare_verify(&a, &j.id)?;
        let (root, file, hash, stamp) = files.verify(&a, &j.id, |_| Ok(()))?;
        files.complete(&a, &j.id, &root, &file, &hash, stamp)?;
        let job = files.get_job(&a, &j.id)?;
        let c = Catalog::open(&core)?;
        let photo = c.attach(&a, &job.file, 1, "photo")?;
        let id = photo["id"].as_str().unwrap();
        assert_eq!(c.metadata(&a, id)?["status"], "pending");
        assert!(c.metadata(&b, id).is_err());
        let result = c.extract_metadata(&a, id)?;
        assert_eq!(result["status"], "ready");
        let m = &result["metadata"];
        assert_eq!(m["width"], 64);
        assert_eq!(m["height"], 48);
        assert_eq!(m["captured_at"], "2020:06:15 14:30:00-04:00");
        assert_eq!(m["offset"], "-04:00");
        assert_eq!(m["make"], "Fixture camera");
        assert_eq!(m["latitude"], 40.25);
        assert_eq!(m["longitude"], -73.75);
        assert!(m["tags"].get("SourceFile").is_none());
        c.edit(&a, id, "Manual caption", "2022-01-01", false)?;
        assert_eq!(c.extract_metadata(&a, id)?, result);
        assert_eq!(c.list(&a, "", false)?["items"][0]["taken_at"], "2022-01-01");
        assert_eq!(before, std::fs::read(&image)?);
        let j = files.begin(
            &a,
            &large_files::Begin {
                operation: core::token()?,
                name: "motion.mov".into(),
                size: 4,
                ..Default::default()
            },
            false,
        )?;
        files.append(&a, &j.id, 0, b"clip")?;
        files.prepare_verify(&a, &j.id)?;
        let (root, file, hash, stamp) = files.verify(&a, &j.id, |_| Ok(()))?;
        files.complete(&a, &j.id, &root, &file, &hash, stamp)?;
        let motion = c.attach(&a, &files.get_job(&a, &j.id)?.file, 1, "video")?["id"]
            .as_str()
            .unwrap()
            .to_owned();
        c.link(&a, id, &motion, "live", "motion")?;
        assert_eq!(
            c.metadata(&a, &motion)?["inherited_capture"]["captured_at"],
            "2020:06:15 14:30:00-04:00"
        );
        assert!(c.metadata(&a, &motion)?["metadata"].is_null());
        c.unlink(&a, id, &motion, "live", "motion")?;
        assert!(c.metadata(&a, &motion)?["inherited_capture"].is_null());
        c.link(&a, id, &motion, "live", "motion")?;
        c.edit(&a, id, "Manual caption", "2022-01-01", true)?;
        assert!(c.metadata(&a, &motion)?["inherited_capture"].is_null());
        assert_eq!(c.metadata(&a, id)?["status"], "ready");
        assert!(c.extract_metadata(&a, id).is_err());
        Ok(())
    }
}
