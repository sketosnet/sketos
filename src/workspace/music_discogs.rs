//! Read-only Discogs catalog requests. Credentials stay on the household server.
use super::*;
use std::{
    io::Write,
    process::{Command, Stdio},
    sync::Mutex,
    time::{Duration, Instant},
};

const UNAVAILABLE: FileError = FileError::Conflict("Discogs is unavailable. Try again shortly.");
const LIMITED: FileError =
    FileError::Conflict("Discogs request limit reached. Try again in a minute.");
const AUTH: FileError =
    FileError::Conflict("Discogs authentication failed. Check the credentials in Music settings.");
const SETUP: FileError = FileError::Conflict("Set Discogs credentials in Music settings first.");
const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS music_discogs_settings(id INTEGER PRIMARY KEY CHECK(id=1),token TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS music_discogs_app_credentials(id INTEGER PRIMARY KEY CHECK(id=1),consumer_key TEXT NOT NULL,consumer_secret TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS music_discogs_releases(id TEXT PRIMARY KEY REFERENCES music_albums(id),owner TEXT NOT NULL,release INTEGER NOT NULL CHECK(release>0));
CREATE TABLE IF NOT EXISTS music_discogs_track_credits(id TEXT PRIMARY KEY REFERENCES music_slots(id),owner TEXT NOT NULL,artist TEXT NOT NULL);";

pub(super) fn ensure_schema(db: &Connection) -> Result<()> {
    if !db.table_exists(None, "music_discogs_settings")?
        || !db.table_exists(None, "music_discogs_app_credentials")?
        || !db.table_exists(None, "music_discogs_releases")?
        || !db.table_exists(None, "music_discogs_track_credits")?
    {
        crate::workspace::write_queue::execute_batch(&db,SCHEMA)?;
    }
    Ok(())
}

enum Credentials {
    Token(String),
    App { key: String, secret: String },
}
impl Credentials {
    fn mode(&self) -> &'static str {
        match self {
            Self::Token(_) => "token",
            Self::App { .. } => "app",
        }
    }
    fn header(&self) -> String {
        match self {
            Self::Token(token) => format!("Authorization: Discogs token={token}\n"),
            Self::App { key, secret } => {
                format!("Authorization: Discogs key={key}, secret={secret}\n")
            }
        }
    }
}
fn credentials(db: &Connection) -> Result<Option<Credentials>> {
    if let Some(app) = db
        .query_row(
            "SELECT consumer_key,consumer_secret FROM music_discogs_app_credentials WHERE id=1",
            [],
            |r| {
                Ok(Credentials::App {
                    key: r.get(0)?,
                    secret: r.get(1)?,
                })
            },
        )
        .optional()?
    {
        return Ok(Some(app));
    }
    Ok(db
        .query_row(
            "SELECT token FROM music_discogs_settings WHERE id=1",
            [],
            |r| Ok(Credentials::Token(r.get(0)?)),
        )
        .optional()?)
}
fn configuration(db: &Connection) -> Result<Value> {
    let saved = credentials(db)?;
    Ok(json!({"configured":saved.is_some(),"mode":saved.as_ref().map(Credentials::mode)}))
}

fn valid_token(value: &str) -> bool {
    (8..=256).contains(&value.len())
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

struct RateLimit {
    next: Option<Instant>,
    blocked_until: Option<Instant>,
    limit: u64,
}

static RATE: Mutex<RateLimit> = Mutex::new(RateLimit {
    next: None,
    blocked_until: None,
    limit: 60,
});

fn response_header(headers: &str, name: &str) -> Option<u64> {
    headers.lines().rev().find_map(|line| {
        let (key, value) = line.split_once(':')?;
        key.eq_ignore_ascii_case(name)
            .then(|| value.trim().parse().ok())
            .flatten()
    })
}

impl RateLimit {
    fn observe(&mut self, code: u16, headers: &str) {
        if let Some(limit) = response_header(headers, "X-Discogs-Ratelimit").filter(|&n| n > 0) {
            self.limit = limit.min(60);
        }
        let exhausted = response_header(headers, "X-Discogs-Ratelimit-Remaining").map_or_else(
            || {
                response_header(headers, "X-Discogs-Ratelimit-Used")
                    .is_some_and(|used| used >= self.limit)
            },
            |remaining| remaining == 0,
        );
        if code == 429 || exhausted {
            let seconds = response_header(headers, "Retry-After")
                .unwrap_or(60)
                .max(60)
                .min(86400);
            self.blocked_until = Some(Instant::now() + Duration::from_secs(seconds));
        }
    }
    fn interval(&self) -> Duration {
        // Leave headroom below the published moving 60-second window.
        Duration::from_millis(66_000 / self.limit)
    }
}

// Curl is already available on Sketos's supported hosts. Send the token over
// stdin, so it cannot appear in the process arguments, URLs, or request logs.
// Never follow redirects to another origin with a credential attached.
fn get(
    credentials: &Credentials,
    path: &str,
    parameters: &[(&str, &str)],
    authorized: &impl Fn() -> bool,
) -> Result<Value> {
    let mut rate = RATE.lock().map_err(|_| UNAVAILABLE)?;
    require(
        !rate
            .blocked_until
            .is_some_and(|until| until > Instant::now()),
        LIMITED,
    )?;
    if let Some(delay) = rate
        .next
        .and_then(|next| next.checked_duration_since(Instant::now()))
    {
        if delay > Duration::from_secs(3) {
            return Err(LIMITED.into());
        }
        std::thread::sleep(delay);
    }
    require(authorized(), FileError::Forbidden)?;
    let header_file = tempfile::NamedTempFile::new()?;
    let mut command = Command::new("/usr/bin/curl");
    command
        .args([
            "--disable",
            "--silent",
            "--show-error",
            "--proto",
            "=https",
            "--connect-timeout",
            "5",
            "--max-time",
            "15",
            "--max-filesize",
            "4194304",
            "--user-agent",
            concat!("SketosHouseholdServer/", env!("CARGO_PKG_VERSION")),
            "--header",
            "Accept: application/vnd.discogs.v2.plaintext+json",
            "--header",
            "@-",
            "--dump-header",
        ])
        .arg(header_file.path())
        .args(["--write-out", "\n%{http_code}", "--get"]);
    for (key, value) in parameters {
        command
            .arg("--data-urlencode")
            .arg(format!("{key}={value}"));
    }
    command
        .arg(format!("https://api.discogs.com{path}"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let sent = Instant::now();
    rate.next = Some(sent + rate.interval());
    let mut child = command.spawn().map_err(|_| UNAVAILABLE)?;
    let auth = child
        .stdin
        .take()
        .ok_or(UNAVAILABLE)?
        .write_all(credentials.header().as_bytes());
    let output = child.wait_with_output().map_err(|_| UNAVAILABLE)?;
    require(auth.is_ok() && output.status.success(), UNAVAILABLE)?;
    let split = output
        .stdout
        .iter()
        .rposition(|&b| b == b'\n')
        .ok_or(UNAVAILABLE)?;
    let (body, status) = output.stdout.split_at(split);
    let status = std::str::from_utf8(&status[1..])
        .ok()
        .and_then(|s| s.parse::<u16>().ok())
        .ok_or(UNAVAILABLE)?;
    let headers = std::fs::read_to_string(header_file.path()).unwrap_or_default();
    rate.observe(status, &headers);
    rate.next = Some(sent + rate.interval());
    drop(rate);
    require(authorized(), FileError::Forbidden)?;
    match status {
        200 => serde_json::from_slice(body).map_err(|_| UNAVAILABLE.into()),
        401 | 403 => Err(AUTH.into()),
        404 => Err(FileError::Conflict("Discogs release or results page not found.").into()),
        429 => Err(LIMITED.into()),
        _ => Err(UNAVAILABLE.into()),
    }
}

fn list(value: &Value) -> &[Value] {
    value.as_array().map(Vec::as_slice).unwrap_or(&[])
}
fn image_url(value: &Value) -> Option<&str> {
    value
        .as_str()
        .filter(|s| s.starts_with("https://i.discogs.com/") && s.len() <= 4096)
}
fn text_value(value: &Value) -> String {
    value
        .as_str()
        .map(str::to_owned)
        .or_else(|| value.as_i64().map(|n| n.to_string()))
        .unwrap_or_default()
}
fn names(value: &Value) -> Vec<String> {
    list(value)
        .iter()
        .map(|item| text_value(&item["name"]))
        .filter(|s| !s.is_empty())
        .collect()
}

fn search_result(raw: Value) -> Value {
    let results:Vec<_>=list(&raw["results"]).iter().filter_map(|item| {
        let id=item["id"].as_u64().filter(|&n|n>0)?;
        Some(json!({"id":id,"title":item["title"],"year":text_value(&item["year"]),"country":item["country"],"format":item["format"],"labels":item["label"],"catalogNumber":item["catno"],"image":image_url(&item["thumb"]).or_else(||image_url(&item["cover_image"]))}))
    }).collect();
    json!({"results":results,"page":raw["pagination"]["page"],"pages":raw["pagination"]["pages"],"total":raw["pagination"]["items"]})
}
fn preview_track(track: &Value) -> Value {
    json!({"position":track["position"],"title":track["title"],"duration":track["duration"],"type":track["type_"],"artists":names(&track["artists"]),"subTracks":list(&track["sub_tracks"]).iter().map(preview_track).collect::<Vec<_>>()})
}
fn preview_result(raw: Value, id: u64) -> Value {
    let image = list(&raw["images"])
        .iter()
        .find(|i| i["type"] == "primary")
        .or_else(|| list(&raw["images"]).first());
    let formats: Vec<_> = list(&raw["formats"])
        .iter()
        .map(|f| {
            let mut parts = vec![text_value(&f["name"])];
            parts.extend(list(&f["descriptions"]).iter().map(text_value));
            parts.join(" · ")
        })
        .collect();
    let released = text_value(&raw["released"]);
    let date = if released.is_empty() || released.ends_with("-00") {
        text_value(&raw["year"])
    } else {
        released
    };
    json!({"id":id,"title":raw["title"],"artists":names(&raw["artists"]),"year":text_value(&raw["year"]),"date":date,"country":raw["country"],"formats":formats,"labels":names(&raw["labels"]),"image":image.and_then(|i|image_url(&i["uri150"]).or_else(||image_url(&i["uri"]))),"tracks":list(&raw["tracklist"]).iter().map(preview_track).collect::<Vec<_>>()})
}

pub(super) fn action(
    db: &Connection,
    actor: &Actor,
    user: &str,
    p: &Value,
    authorized: &impl Fn() -> bool,
) -> Result<Value> {
    let action = needed(p, "action")?;
    require(authorized(), FileError::Forbidden)?;
    if action == "discogs-settings" {
        return configuration(db);
    }
    if action == "discogs-configure" {
        require(actor.admin, FileError::Forbidden)?;
        let mode = p["mode"].as_str().unwrap_or("token");
        let tx = crate::workspace::write_queue::transaction(&db)?;
        match mode {
            "app" => {
                let key = needed(p, "consumerKey")?;
                let secret = needed(p, "consumerSecret")?;
                require(
                    valid_token(key) && valid_token(secret),
                    FileError::Invalid("Enter a valid Discogs consumer key and secret."),
                )?;
                tx.execute("INSERT INTO music_discogs_app_credentials VALUES(1,?,?) ON CONFLICT(id) DO UPDATE SET
                    consumer_key = excluded.consumer_key,
                    consumer_secret = excluded.consumer_secret", [key, secret])?;
                tx.execute("DELETE FROM music_discogs_settings", [])?;
            }
            "token" => {
                let value = p["token"].as_str().ok_or(BAD)?.trim();
                if value.is_empty() {
                    tx.execute("DELETE FROM music_discogs_settings", [])?;
                } else {
                    require(
                        valid_token(value),
                        FileError::Invalid("Enter a valid Discogs API token."),
                    )?;
                    tx.execute("INSERT INTO music_discogs_settings VALUES(1,?) ON CONFLICT(id) DO UPDATE SET token=excluded.token",[value])?;
                }
                tx.execute("DELETE FROM music_discogs_app_credentials", [])?;
            }
            "clear" => {
                tx.execute("DELETE FROM music_discogs_settings", [])?;
                tx.execute("DELETE FROM music_discogs_app_credentials", [])?;
            }
            _ => return Err(BAD.into()),
        }
        require(authorized(), FileError::Forbidden)?;
        tx.commit()?;
        return configuration(db);
    }
    let album = needed(p, "album")?;
    require(
        db.query_row(
            "SELECT EXISTS(SELECT 1 FROM music_albums WHERE owner=? AND id=?)",
            [user, album],
            |r| r.get(0),
        )?,
        FileError::Missing,
    )?;
    let credentials = credentials(db)?.ok_or(SETUP)?;
    match action {
        "discogs-search" => {
            let title = text(p, "title");
            let artist = text(p, "artist");
            require(
                (!title.is_empty() || !artist.is_empty())
                    && title.len() <= 512
                    && artist.len() <= 512,
                BAD,
            )?;
            let page = p["page"].as_u64().unwrap_or(1);
            require((1..=500).contains(&page), BAD)?;
            let page = page.to_string();
            let mut arguments = vec![
                ("type", "release"),
                ("page", page.as_str()),
                ("per_page", "20"),
            ];
            if !title.is_empty() {
                arguments.push(("release_title", title));
            }
            if !artist.is_empty() {
                arguments.push(("artist", artist));
            }
            Ok(search_result(get(
                &credentials,
                "/database/search",
                &arguments,
                authorized,
            )?))
        }
        "discogs-preview" => {
            let id = p["release"]
                .as_u64()
                .filter(|&n| n > 0 && n <= i64::MAX as u64)
                .ok_or(BAD)?;
            let mut preview = preview_result(
                get(&credentials, &format!("/releases/{id}"), &[], authorized)?,
                id,
            );
            let artist = list(&preview["artists"])
                .iter()
                .map(text_value)
                .collect::<Vec<_>>()
                .join(", ");
            if let Some(mut slots) = normalized_slots(list(&preview["tracks"]), &artist) {
                match_slots(db, user, album, &mut slots)?;
                preview["slots"] = json!(slots);
            } else {
                preview["reviewSlots"] = json!(review_slots(list(&preview["tracks"]), &artist));
            }
            Ok(preview)
        }
        _ => Err(BAD.into()),
    }
}

// A release can describe one playable arrangement as several song titles.
#[derive(Clone)]
struct PlayableTrack {
    position: String,
    title: String,
    artist: String,
}

fn playable_tracks(tracks: &[Value], release_artist: &str) -> Vec<PlayableTrack> {
    fn collect(tracks: &[Value], inherited_artist: &str, result: &mut Vec<PlayableTrack>) {
        for track in tracks {
            let position = text(track, "position").to_ascii_uppercase();
            let credited = list(&track["artists"])
                .iter()
                .map(text_value)
                .filter(|name| !name.is_empty())
                .collect::<Vec<_>>()
                .join(", ");
            let artist = if credited.is_empty() {
                inherited_artist
            } else {
                &credited
            };
            let children = list(&track["subTracks"]);
            if track["type"] == "heading" || (position.is_empty() && !children.is_empty()) {
                collect(children, artist, result);
                continue;
            }
            let mut title = text(track, "title").to_string();
            if !children.is_empty() && (title.is_empty() || title.eq_ignore_ascii_case("medley")) {
                let mut parts = Vec::new();
                collect(children, artist, &mut parts);
                let names = parts
                    .iter()
                    .map(|part| part.title.as_str())
                    .filter(|name| !name.is_empty())
                    .collect::<Vec<_>>()
                    .join(" / ");
                if !names.is_empty() {
                    title = names;
                }
            }
            result.push(PlayableTrack {
                position,
                title,
                artist: artist.to_string(),
            });
        }
    }
    // Discogs uses suffixes such as 4a/4b, 4.1/4.2 and A1a/A1b
    // for subdivisions of a single physical track. Only interpret them as
    // such when adjacent entries share a base and have distinct suffixes.
    fn subdivision(position: &str) -> Option<(&str, &str)> {
        let (base, suffix) = if let Some((base, suffix)) = position.rsplit_once('.') {
            if suffix.is_empty() || !suffix.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            (base, suffix)
        } else {
            let last = position.as_bytes().last()?;
            if !last.is_ascii_alphabetic() {
                return None;
            }
            position.split_at(position.len() - 1)
        };
        if !base.as_bytes().last()?.is_ascii_digit() {
            return None;
        }
        Some((base, suffix))
    }
    let mut raw = Vec::new();
    collect(tracks, release_artist, &mut raw);
    let mut result = Vec::new();
    let mut start = 0;
    while start < raw.len() {
        let mut track = raw[start].clone();
        let mut end = start + 1;
        if let Some((base, suffix)) = subdivision(&raw[start].position) {
            let mut suffixes = std::collections::HashSet::from([suffix]);
            while end < raw.len() {
                let Some((next_base, next_suffix)) = subdivision(&raw[end].position) else {
                    break;
                };
                if base != next_base || !suffixes.insert(next_suffix) {
                    break;
                }
                end += 1;
            }
            if end > start + 1 {
                track.position = base.to_string();
                track.title = raw[start..end]
                    .iter()
                    .map(|part| part.title.as_str())
                    .collect::<Vec<_>>()
                    .join(" / ");
                let mut artists = Vec::new();
                for part in &raw[start..end] {
                    if !artists.contains(&part.artist.as_str()) {
                        artists.push(part.artist.as_str());
                    }
                }
                track.artist = artists.join(", ");
            }
        }
        result.push(track);
        start = end;
    }
    result
}

// Preserve a release's displayed positions in the preview and only convert
// positions that have a clear interpretation for the official track list.
fn normalized_slots(tracks: &[Value], release_artist: &str) -> Option<Vec<Value>> {
    let playable = playable_tracks(tracks, release_artist);
    if playable.is_empty() || playable.len() > 1000 {
        return None;
    }
    let mut seen = std::collections::HashSet::new();
    let mut side_counts = std::collections::HashMap::<u32, u32>::new();
    let mut slots = Vec::new();
    for track in playable {
        let position = track.position.as_str();
        let title = track.title.as_str();
        if title.is_empty() || title.len() > 1024 {
            return None;
        }
        let (disc, number) = if let Ok(n) = position.parse::<u32>() {
            (1, n)
        } else if let Some((d, n)) = position.split_once('-') {
            let d = d.strip_prefix("CD").unwrap_or(d);
            (d.parse().ok()?, n.parse().ok()?)
        } else {
            let mut chars = position.chars();
            let side = chars.next()?;
            if !side.is_ascii_uppercase()
                || chars.as_str().is_empty()
                || !chars.as_str().bytes().all(|b| b.is_ascii_digit())
            {
                return None;
            }
            let disc = (side as u32 - 'A' as u32) / 2 + 1;
            let number = side_counts.entry(disc).or_default();
            *number += 1;
            (disc, *number)
        };
        if disc == 0 || number == 0 || disc > 9999 || number > 9999 || !seen.insert((disc, number))
        {
            return None;
        }
        slots.push(json!({"disc":disc,"position":number,"title":title,"artist":track.artist}));
    }
    Some(slots)
}

// Unrecognized numbering can still be reviewed and assigned by the listener.
fn review_slots(tracks: &[Value], release_artist: &str) -> Vec<Value> {
    let tracks = playable_tracks(tracks, release_artist);
    if tracks.len() > 1000 {
        return Vec::new();
    }
    tracks.into_iter().enumerate().map(|(i,track)| json!({"disc":1,"position":i+1,"originalPosition":track.position,"title":track.title,"artist":track.artist})).collect()
}

pub(super) fn match_slots(
    db: &Connection,
    user: &str,
    album: &str,
    slots: &mut [Value],
) -> Result<()> {
    let tracks = rows(
        db,
        "SELECT id,disc,position,title FROM music_songs WHERE owner=? AND album=? AND trashed=0",
        [user, album],
    )?;
    let comparable = |title: &str| {
        title
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase()
    };
    for slot in slots {
        let disc = num(slot, "disc")?;
        let position = num(slot, "position")?;
        let title = comparable(needed(slot, "title")?);
        let mut matching = tracks.iter().filter(|track| {
            track["disc"] == disc
                && track["position"] == position
                && comparable(text(track, "title")) == title
        });
        let first = matching.next();
        slot["song"] = if matching.next().is_none() {
            first
                .map(|track| track["id"].clone())
                .unwrap_or(Value::Null)
        } else {
            Value::Null
        };
        slot["recording"] = json!("");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn discogs_track_positions() {
        let tracks = json!([{"type":"heading","title":"Disc one"},{"position":"1-01","title":"One"},{"position":"2-01","title":"Two"}]);
        let slots = normalized_slots(list(&tracks), "Album Artist").unwrap();
        assert_eq!(
            slots[0],
            json!({"disc":1,"position":1,"title":"One","artist":"Album Artist"})
        );
        assert_eq!(
            slots[1],
            json!({"disc":2,"position":1,"title":"Two","artist":"Album Artist"})
        );
        let tracks = json!([{"position":"A1","title":"One"},{"position":"B1","title":"Two"},{"position":"C1","title":"Three"}]);
        let slots = normalized_slots(list(&tracks), "Album Artist").unwrap();
        assert_eq!(slots[1]["position"], 2);
        assert_eq!(slots[2]["disc"], 2);
        let compilation = json!([{"position":"1","title":"Guest track","artists":["Guest Artist"]},{"position":"2","title":"Album track"}]);
        let slots = normalized_slots(list(&compilation), "Album Artist").unwrap();
        assert_eq!(slots[0]["artist"], "Guest Artist");
        assert_eq!(slots[1]["artist"], "Album Artist");
        assert!(
            normalized_slots(list(&json!([{"position":"3.2","title":"Movement"}])), "").is_none()
        );
    }
    #[test]
    fn discogs_medleys_are_one_playable_track() {
        let tracks = json!([
            {"type":"heading","title":"Songs of Grace"},
            {"position":"1","title":"One"},
            {"type":"index","position":"","title":"Medley","subTracks":[
                {"position":"2a","title":"Two"},{"position":"2b","title":"Three"}
            ]},
            {"position":"3.1","title":"Four"},{"position":"3.2","title":"Five"},
            {"type":"index","position":"4","title":"Medley","subTracks":[
                {"position":"","title":"Six"},{"position":"","title":"Seven"}
            ]},
            {"position":"5","title":"Eight"}
        ]);
        let slots = normalized_slots(list(&tracks), "Album Artist").unwrap();
        assert_eq!(slots.len(), 5);
        assert_eq!(
            slots[1],
            json!({"disc":1,"position":2,"title":"Two / Three","artist":"Album Artist"})
        );
        assert_eq!(slots[2]["title"], "Four / Five");
        assert_eq!(slots[3]["title"], "Six / Seven");
        assert_eq!(slots[4]["position"], 5);
        let unknown =
            json!([{"position":"Intro","title":"Opening"},{"position":"1","title":"First"}]);
        assert!(normalized_slots(list(&unknown), "Artist").is_none());
        let review = review_slots(list(&unknown), "Artist");
        assert_eq!(review[0]["originalPosition"], "INTRO");
        assert_eq!(review[1]["position"], 2);
    }
    #[test]
    fn discogs_rate_limit_headers() {
        let mut limit = RateLimit {
            next: None,
            blocked_until: None,
            limit: 60,
        };
        limit.observe(
            200,
            "X-Discogs-Ratelimit: 30\r\nX-Discogs-Ratelimit-Remaining: 1\r\n",
        );
        assert_eq!(limit.interval(), Duration::from_millis(2200));
        limit.observe(429, "Retry-After: 90\r\n");
        assert!(limit.blocked_until.unwrap() > Instant::now() + Duration::from_secs(89));
        assert!(!valid_token("abc\nAuthorization:other"));
        assert_eq!(
            Credentials::App {
                key: "app-test-key".into(),
                secret: "app-test-secret".into()
            }
            .header(),
            "Authorization: Discogs key=app-test-key, secret=app-test-secret\n"
        );
    }
}
