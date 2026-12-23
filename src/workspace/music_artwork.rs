//! Public image downloads and MusicBrainz release lookup for the artwork editor.
use super::*;
use std::{
    io::{Read, Write},
    net::{IpAddr, ToSocketAddrs},
    process::{Command, Stdio},
    sync::Mutex,
    time::{Duration, Instant},
};

const LIMIT: u64 = 16 * 1024 * 1024;
const URL_ERROR: FileError =
    FileError::Invalid("Use a public HTTP or HTTPS image URL without sign-in credentials.");
const DOWNLOAD_ERROR: FileError =
    FileError::Conflict("Could not download the image. Check the URL and try again.");
const IMAGE_ERROR: FileError =
    FileError::Invalid("Choose a readable JPG, PNG or WebP image smaller than 16 MiB.");
const MB_ERROR: FileError = FileError::Conflict("MusicBrainz is unavailable. Try again shortly.");
const MB_LIMIT: FileError =
    FileError::Conflict("MusicBrainz returned HTTP 429 (too many requests). Try again in a minute.");
const MB_BUSY: FileError =
    FileError::Conflict("MusicBrainz returned HTTP 503 (service temporarily unavailable). Try again in a minute.");
const AGENT: &str = concat!("SketosHouseholdServer/", env!("CARGO_PKG_VERSION"), " (+https://github.com/sketosnet/sketos)");
static MB_NEXT: Mutex<Option<(Instant,u16)>> = Mutex::new(None);

fn musicbrainz_busy(status: u16) -> FileError {
    if status==503 {MB_BUSY} else {MB_LIMIT}
}

fn target(url: &str) -> Result<(&str, u16)> {
    require(
        url.len() <= 4000
            && !url.contains('\\')
            && !url.chars().any(|c| c.is_control() || c.is_whitespace()),
        URL_ERROR,
    )?;
    let (scheme, rest) = url.split_once("://").ok_or(URL_ERROR)?;
    let default = match scheme {
        "http" => 80,
        "https" => 443,
        _ => return Err(URL_ERROR.into()),
    };
    let authority = rest.split(['/', '?', '#']).next().ok_or(URL_ERROR)?;
    require(
        !authority.is_empty() && !authority.contains(['@', '%']),
        URL_ERROR,
    )?;
    let (host, port) = if let Some(part) = authority.strip_prefix('[') {
        let (host, suffix) = part.split_once(']').ok_or(URL_ERROR)?;
        require(host.parse::<std::net::Ipv6Addr>().is_ok(), URL_ERROR)?;
        (
            host,
            if suffix.is_empty() {
                default
            } else {
                suffix
                    .strip_prefix(':')
                    .ok_or(URL_ERROR)?
                    .parse()
                    .map_err(|_| URL_ERROR)?
            },
        )
    } else if let Some((host, port)) = authority.split_once(':') {
        (host, port.parse().map_err(|_| URL_ERROR)?)
    } else {
        (authority, default)
    };
    require(port > 0, URL_ERROR)?;
    if host.parse::<IpAddr>().is_err() {
        require(
            host.len() <= 253
                && host.contains('.')
                && host
                    .rsplit('.')
                    .next()
                    .is_some_and(|last| last.bytes().any(|b| b.is_ascii_alphabetic()))
                && host.split('.').all(|label| {
                    !label.is_empty()
                        && label.len() <= 63
                        && !label.starts_with('-')
                        && !label.ends_with('-')
                        && label
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
                }),
            URL_ERROR,
        )?;
    }
    Ok((host, port))
}

fn public_address(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let [a, b, c, _] = ip.octets();
            !(a == 0
                || a == 10
                || a == 127
                || a >= 224
                || a == 169 && b == 254
                || a == 172 && (16..=31).contains(&b)
                || a == 192 && (b == 168 || b == 0)
                || a == 100 && (64..=127).contains(&b)
                || a == 198 && (b == 18 || b == 19 || b == 51 && c == 100)
                || a == 203 && b == 0 && c == 113)
        }
        IpAddr::V6(ip) => {
            let s = ip.segments();
            // Public global unicast only; reject transition and documentation ranges.
            s[0] & 0xe000 == 0x2000
                && s[0] != 0x2002
                && !(s[0] == 0x2001 && (s[1] < 0x200 || s[1] == 0xdb8))
                && !(s[0] == 0x3fff && s[1] & 0xf000 == 0)
        }
    }
}

fn resolve(host: &str, port: u16) -> Result<IpAddr> {
    let addresses: Vec<_> = (host, port)
        .to_socket_addrs()
        .map_err(|_| DOWNLOAD_ERROR)?
        .map(|a| a.ip())
        .collect();
    require(
        !addresses.is_empty() && addresses.iter().copied().all(public_address),
        URL_ERROR,
    )?;
    Ok(addresses
        .iter()
        .copied()
        .find(IpAddr::is_ipv4)
        .unwrap_or(addresses[0]))
}

// Resolve and pin each redirect separately. A DNS change cannot turn an image
// download into a request to the household network.
fn public_get(url: &str, limit: u64, accept: &str) -> Result<(u16, Vec<u8>)> {
    let deadline = Instant::now() + Duration::from_secs(25);
    let mut url = url.to_owned();
    for _ in 0..6 {
        let (host, port) = target(&url)?;
        let address = resolve(host, port)?;
        let remaining = deadline
            .checked_duration_since(Instant::now())
            .ok_or(DOWNLOAD_ERROR)?;
        let mut command = Command::new("/usr/bin/curl");
        command
            .args([
                "--disable",
                "--silent",
                "--show-error",
                "--globoff",
                "--proto",
                "=http,https",
                "--noproxy",
                "*",
                "--connect-timeout",
                "5",
            ])
            .arg("--max-time")
            .arg(remaining.as_secs().max(1).to_string())
            .arg("--max-filesize")
            .arg(limit.to_string())
            .args(["--user-agent", AGENT, "--header"])
            .arg(format!("Accept: {accept}"));
        if host.parse::<IpAddr>().is_err() {
            let ip = if address.is_ipv6() {
                format!("[{address}]")
            } else {
                address.to_string()
            };
            command.arg("--resolve").arg(format!("{host}:{port}:{ip}"));
        }
        command
            .args([
                "--write-out",
                "%{stderr}%{http_code}\n%{redirect_url}\n",
                "--url",
            ])
            .arg(&url);
        let mut child = command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|_| DOWNLOAD_ERROR)?;
        let mut body = Vec::new();
        let read = child
            .stdout
            .take()
            .ok_or(DOWNLOAD_ERROR)?
            .take(limit + 1)
            .read_to_end(&mut body);
        if read.is_err() || body.len() as u64 > limit {
            let _ = child.kill();
            let _ = child.wait();
            return Err(DOWNLOAD_ERROR.into());
        }
        let output = child.wait_with_output().map_err(|_| DOWNLOAD_ERROR)?;
        require(output.status.success(), DOWNLOAD_ERROR)?;
        let header = std::str::from_utf8(&output.stderr).map_err(|_| DOWNLOAD_ERROR)?;
        let mut fields = header.lines();
        let status = fields
            .next()
            .and_then(|s| s.parse::<u16>().ok())
            .ok_or(DOWNLOAD_ERROR)?;
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            url = fields
                .next()
                .filter(|s| !s.is_empty())
                .ok_or(DOWNLOAD_ERROR)?
                .to_owned();
            continue;
        }
        return Ok((status, body));
    }
    Err(DOWNLOAD_ERROR.into())
}

fn image_type(bytes: &[u8]) -> Result<(&'static str, &'static str)> {
    require(
        !bytes.is_empty() && bytes.len() as u64 <= LIMIT,
        IMAGE_ERROR,
    )?;
    if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Ok(("jpg", "jpeg_pipe"))
    } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Ok(("png", "png_pipe"))
    } else if bytes.len() >= 12 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP" {
        Ok(("webp", "webp_pipe"))
    } else {
        Err(IMAGE_ERROR.into())
    }
}

fn verified_image(bytes: &[u8]) -> Result<&'static str> {
    let (extension, demuxer) = image_type(bytes)?;
    let mut input = tempfile::tempfile()?;
    input.write_all(bytes)?;
    input.rewind()?;
    let mut child = crate::workspace::media_command("ffmpeg")
        .args([
            "-v",
            "error",
            "-xerror",
            "-nostdin",
            "-threads",
            "1",
            "-max_pixels",
            "40000000",
            "-protocol_whitelist",
            "pipe",
            "-f",
            demuxer,
            "-i",
            "pipe:0",
            "-frames:v",
            "1",
            "-f",
            "null",
            "-",
        ])
        .stdin(input)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| IMAGE_ERROR)?;
    let deadline = Instant::now() + Duration::from_secs(12);
    let success = loop {
        if let Some(status) = child.try_wait()? {
            break status.success();
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            break false;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    require(success, IMAGE_ERROR)?;
    Ok(extension)
}

fn mbid(id: &str) -> bool {
    id.len() == 36
        && id.bytes().enumerate().all(|(i, b)| {
            if [8, 13, 18, 23].contains(&i) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
}
fn cover_url(release: &str, size: u16) -> Result<String> {
    require(mbid(release), BAD)?;
    Ok(format!(
        "https://coverartarchive.org/release/{release}/front-{size}"
    ))
}
fn encode(value: &str) -> String {
    let mut out = String::new();
    for b in value.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            out.push(b as char);
        } else {
            use std::fmt::Write;
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}
fn release_query(title: &str, artist: &str) -> String {
    let quote = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
    let title = format!("release:\"{}\"", quote(title));
    if artist.is_empty() {
        title
    } else {
        format!("{title} AND artist:\"{}\"", quote(artist))
    }
}
fn releases(data: &Value, page: u64) -> Value {
    let results: Vec<_>=data["releases"].as_array().into_iter().flatten().filter_map(|r|{
        let release=r["id"].as_str().filter(|id|mbid(id))?;
        let artist=r["artist-credit"].as_array().into_iter().flatten().map(|credit|format!("{}{}",credit["name"].as_str().or_else(||credit["artist"]["name"].as_str()).unwrap_or(""),credit["joinphrase"].as_str().unwrap_or(""))).collect::<String>();
        Some(json!({"id":release,"title":r["title"],"artist":artist,"date":r["date"],"country":r["country"],"format":r["media"].as_array().and_then(|media|media.first()).and_then(|m|m["format"].as_str()),"image":cover_url(release,250).ok()?}))
    }).collect();
    let count = data["count"].as_u64().unwrap_or(results.len() as u64);
    json!({"results":results,"page":page,"pages":count.div_ceil(20).max(1),"total":count})
}

pub(super) fn search(
    conn: &Connection,
    user: &str,
    p: &Value,
    authorized: &impl Fn() -> bool,
) -> Result<Value> {
    let album = needed(p, "album")?;
    require(
        conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM music_albums WHERE id=? AND owner=?)",
            [album, user],
            |r| r.get::<_, bool>(0),
        )?,
        BAD,
    )?;
    let title = needed(p, "title")?.trim();
    let artist = text(p, "artist");
    let page = p["page"].as_u64().unwrap_or(1);
    require(
        !title.is_empty() && title.len() <= 500 && artist.len() <= 500 && (1..=100).contains(&page),
        BAD,
    )?;
    let mut next = MB_NEXT.lock().map_err(|_| MB_ERROR)?;
    if let Some((time,status))=*next && let Some(delay)=time.checked_duration_since(Instant::now()) {
        if delay > Duration::from_secs(3) {
            return Err(musicbrainz_busy(status).into());
        }
        std::thread::sleep(delay);
    }
    require(authorized(), FileError::Forbidden)?;
    *next = Some((Instant::now() + Duration::from_millis(1100),0));
    let url = format!(
        "https://musicbrainz.org/ws/2/release/?query={}&fmt=json&limit=20&offset={}",
        encode(&release_query(title, artist.trim())),
        (page - 1) * 20
    );
    let (status, body) =
        public_get(&url, 4 * 1024 * 1024, "application/json").map_err(|_| MB_ERROR)?;
    if matches!(status, 429 | 503) {
        *next = Some((Instant::now() + Duration::from_secs(60),status));
        crate::diagnostics::write("media","WARN",format_args!("MusicBrainz release search returned HTTP {status}; backing off for 60 seconds"));
        return Err(musicbrainz_busy(status).into());
    }
    require(status == 200, MB_ERROR)?;
    require(authorized(), FileError::Forbidden)?;
    let data = serde_json::from_slice(&body).map_err(|_| MB_ERROR)?;
    Ok(releases(&data, page))
}

// The verified upload is resumable like a browser upload. Its operation ID
// incorporates the artwork request so a retry cannot reuse a different image.
fn store_bytes(
    catalog: &Catalog,
    actor: &Actor,
    personal: bool,
    operation: &str,
    bytes: &[u8],
    authorized: &impl Fn() -> bool,
) -> Result<String> {
    require(authorized(), FileError::Forbidden)?;
    let extension = verified_image(bytes)?;
    let begin = Begin {
        operation: operation.into(),
        name: format!("Album artwork.{extension}"),
        size: bytes.len() as u64,
        sha256: format!("{:x}", Sha256::digest(bytes)),
        ..Default::default()
    };
    if personal {
        require(
            !Path::new(&catalog.folder.to_lowercase()).starts_with(family::ROOT.to_lowercase()),
            FileError::Conflict(
                "Choose a private Files folder outside Shared/Family before uploading.",
            ),
        )?;
    }
    let mut job = catalog.begin_in(actor, &begin, false, !personal)?;
    if job.state == "complete" {
        return Ok(job.file);
    }
    let result = (|| -> Result<String> {
        require(
            matches!(job.state.as_str(), "uploading" | "verifying"),
            FileError::Conflict("Artwork upload was interrupted. Try again."),
        )?;
        while job.offset < job.total {
            require(authorized(), FileError::Forbidden)?;
            let start = job.offset as usize;
            let end = (start + CHUNK as usize).min(bytes.len());
            job = catalog.append(actor, &job.id, job.offset, &bytes[start..end])?;
        }
        catalog.prepare_verify(actor, &job.id)?;
        let (folder, file, digest, stamp) = catalog.verify(actor, &job.id, |_| {
            require(authorized(), FileError::Forbidden)
        })?;
        require(authorized(), FileError::Forbidden)?;
        let result = catalog.complete(actor, &job.id, &folder, &file, &digest, stamp)?;
        Ok(result["id"].as_str().ok_or(BAD)?.to_owned())
    })();
    if result.is_err() {
        let _ = catalog.cancel(actor, &job.id);
    }
    result
}

pub(super) fn store(
    catalog: &Catalog,
    conn: &Connection,
    actor: &Actor,
    personal: bool,
    user: &str,
    p: &Value,
    authorized: &impl Fn() -> bool,
) -> Result<String> {
    require(authorized(), FileError::Forbidden)?;
    let album = needed(p, "id")?;
    id(needed(p, "operation")?)?;
    require(
        conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM music_albums WHERE id=? AND owner=?)",
            [album, user],
            |r| r.get::<_, bool>(0),
        )?,
        BAD,
    )?;
    let url = if p["action"] == "cover-musicbrainz" {
        cover_url(needed(p, "release")?, 1200)?
    } else {
        needed(p, "url")?.to_owned()
    };
    let operation = format!(
        "{:x}",
        Sha256::digest(format!("music-cover:{user}:{}", p).as_bytes())
    );
    if let Some(file) = conn
        .query_row(
            "SELECT file FROM file_jobs WHERE owner=? AND operation=? AND state='complete'",
            [actor.user.as_str(), &operation],
            |r| r.get::<_, String>(0),
        )
        .optional()?
    {
        return Ok(file);
    }
    require(p["version"].as_i64() == Some(version(conn, user)?), STALE)?;
    let (status, bytes) = public_get(&url, LIMIT, "image/jpeg,image/png,image/webp,image/*")?;
    if status == 404 && p["action"] == "cover-musicbrainz" {
        return Err(FileError::Conflict(
            "No front cover is available for this MusicBrainz release.",
        )
        .into());
    }
    require(status == 200, DOWNLOAD_ERROR)?;
    require(p["version"].as_i64() == Some(version(conn, user)?), STALE)?;
    store_bytes(catalog, actor, personal, &operation, &bytes, authorized)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_public_web_targets_and_images_are_allowed() {
        for url in [
            "file:///etc/passwd",
            "http://user@host.example/img",
            "http://host.example%2f@127.0.0.1/",
            "http://2130706433/",
            "https://host.example\\\\foo",
            "https://host.example:0/",
        ] {
            assert!(target(url).is_err(), "{url}");
        }
        assert_eq!(
            target("https://example.org/image.jpg").unwrap(),
            ("example.org", 443)
        );
        assert_eq!(
            target("http://[2606:4700::1111]/a").unwrap(),
            ("2606:4700::1111", 80)
        );
        for ip in [
            "127.0.0.1",
            "10.1.2.3",
            "192.168.0.1",
            "169.254.169.254",
            "100.64.1.1",
            "198.18.0.1",
            "::1",
            "::ffff:127.0.0.1",
            "fd00::1",
            "fe80::1",
            "2001:db8::1",
        ] {
            assert!(!public_address(ip.parse().unwrap()), "{ip}");
        }
        assert!(public_address("8.8.8.8".parse().unwrap()));
        assert!(public_address("2606:4700::1111".parse().unwrap()));
        assert!(image_type(b"<html>not artwork</html>").is_err());
        assert_eq!(image_type(b"\xff\xd8\xff\x00").unwrap().0, "jpg");
    }
    #[test]
    fn remote_bytes_use_verified_files_and_reuse_completed_upload() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("core");
        Core::initialize(&root)?;
        let mut core = Core::open(&root)?;
        core.claim("Artwork fixture", "alex", &core::token()?)?;
        let mut workspace = Workspace::open(&core)?;
        workspace.enabled.insert(App::Files);
        workspace.enabled.insert(App::Music);
        workspace.save(&core)?;
        let catalog = Catalog::open(&core)?;
        let actor = Actor {
            user: "alex".into(),
            admin: true,
        };
        let bytes = include_bytes!("../../tests/fixtures/photos-live.jpg");
        let id = store_bytes(
            &catalog,
            &actor,
            true,
            "fixture-artwork-upload",
            bytes,
            &|| true,
        )?;
        assert_eq!(
            store_bytes(
                &catalog,
                &actor,
                true,
                "fixture-artwork-upload",
                bytes,
                &|| true
            )?,
            id
        );
        let (mut file, _, name, _, _) = catalog.content(&actor, &id, 1)?;
        let mut stored = Vec::new();
        file.read_to_end(&mut stored)?;
        assert_eq!(name, "Album artwork.jpg");
        assert_eq!(stored, bytes);
        assert!(
            store_bytes(
                &catalog,
                &actor,
                true,
                "fixture-invalid-upload",
                b"not an image",
                &|| true
            )
            .is_err()
        );
        Ok(())
    }

    #[test]
    fn release_lookup_escapes_queries_and_supplies_front_covers() {
        assert_eq!(
            release_query("A \"title\"", "The Artist"),
            "release:\"A \\\"title\\\"\" AND artist:\"The Artist\""
        );
        let release = "62d1c4ef-fc00-37af-8df7-485f6a31fcc4";
        let data = json!({"count":22,"releases":[{"id":release,"title":"Example","artist-credit":[{"name":"A","joinphrase":" & "},{"name":"B"}],"date":"2000"},{"id":"invalid"}]});
        let result = releases(&data, 1);
        assert_eq!(result["pages"], 2);
        assert_eq!(result["results"].as_array().unwrap().len(), 1);
        assert_eq!(result["results"][0]["artist"], "A & B");
        assert_eq!(
            result["results"][0]["image"],
            format!("https://coverartarchive.org/release/{release}/front-250")
        );
    }
}
