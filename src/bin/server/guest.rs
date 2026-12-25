//! Guest capabilities never create a user session or a media ticket. The two
//! links are independent and only the album manager can issue or rotate them.
use super::{Host, Stage, images, service::Service};
use crate::{file_api, web_asset};
use axum::{
    Json, Router,
    body::Body,
    extract::{Path, State},
    http::{HeaderMap, StatusCode as Status, header},
    response::{Html, IntoResponse, Response},
    routing::{get, post},
};
use hearth::{
    core,
    workspace::{
        App, Workspace,
        large_files::{self, Actor},
        photos::Catalog,
    },
};
use rusqlite::{Connection, OpenFlags, params};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    io::{Read, Seek},
    os::unix::fs::OpenOptionsExt,
    time::Duration,
};
use tokio::sync::Semaphore;

const LIMIT: i64 = 500;
const FILE_LIMIT: usize = 32 * 1024 * 1024;
const DNG_LIMIT: usize = 95 * 1024 * 1024;
const BYTE_LIMIT: i64 = 5 * 1024 * 1024 * 1024;
const LIFETIME: i64 = 30 * 86400;
const STORE: &str = "guest-albums.sqlite";
static UPLOADS: Semaphore = Semaphore::const_new(2);
static PREVIEWS: Semaphore = Semaphore::const_new(3);
const BUSY: Status = Status::CONFLICT;
const DENIED: Status = Status::FORBIDDEN;

pub(super) fn router() -> Router<Host> {
    Router::new()
        .route(
            "/guest",
            get(|| async {
                Html(web_asset(
                    "guest.html",
                    include_str!("../../../web/guest.html"),
                ))
            }),
        )
        .route(
            "/guest.js",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/javascript")],
                    web_asset("guest.js", include_str!("../../../web/guest.js")),
                )
            }),
        )
        .route(
            "/guest.css",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/css")],
                    web_asset("guest.css", include_str!("../../../web/guest.css")),
                )
            }),
        )
        .route("/guest-api/info", post(info))
        .route("/guest-api/upload", post(upload))
        .route("/guest-api/preview/{id}", post(preview))
}

fn now() -> i64 {
    (core::now() / 1000) as i64
}

// A private, disposable registry separate from Photos and Core backups. Only
// authenticated management initializes it. Losing the registry revokes links.
fn registry(s: &Service, initialize: bool) -> anyhow::Result<Connection> {
    s.core.check_identity()?;
    let path = s.core.root().join(STORE);
    if initialize {
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)
        {
            Ok(_) => (),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => (),
            Err(e) => return Err(e.into()),
        }
    }
    let db = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?;
    if initialize {
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS links(
            owner TEXT NOT NULL, album TEXT NOT NULL, kind TEXT NOT NULL,
            hostname TEXT NOT NULL, digest BLOB UNIQUE NOT NULL, secret TEXT NOT NULL,
            expires INTEGER NOT NULL, count INTEGER NOT NULL, bytes INTEGER NOT NULL,
            snapshot TEXT NOT NULL, PRIMARY KEY(owner,album,kind))",
        )?;
        db.execute("DELETE FROM links WHERE expires<=?", [now()])?;
    }
    Ok(db)
}

fn albums(s: &Service, owner: &str) -> Vec<Value> {
    s.core
        .spaces(owner, false)
        .into_iter()
        .filter(|v| {
            v["manager"] == owner
                && v["apps"] == json!(["photos"])
                && v["id"] != "Family"
                && !v["id"].as_str().unwrap_or("").starts_with("home:")
        })
        .collect()
}

// Use the same visibility, trash and live-photo rules as the signed-in album.
// A viewer only receives ordinal positions in the original approved set.
fn snapshot(c: &Catalog, a: &Actor, album: &str) -> anyhow::Result<Vec<String>> {
    let mut after = String::new();
    let mut ids = vec![];
    loop {
        let page = c.album_items(a, album, &after)?;
        for p in page["items"].as_array().unwrap() {
            if p["kind"] == "photo" && p["trashed"] != true {
                ids.push(p["id"].as_str().unwrap().to_owned());
                if ids.len() > LIMIT as usize {
                    return Ok(ids);
                }
            }
        }
        let Some(next) = page["next"].as_str() else {
            return Ok(ids);
        };
        after = next.to_owned();
    }
}

pub(super) fn manage(
    host: &Host,
    s: &mut Service,
    a: &Actor,
    action: &str,
    album: &str,
    kind: &str,
) -> Result<Response, Response> {
    let unavailable = || {
        (
            BUSY,
            "Guest links are unavailable. Check the Photos library and retry.",
        )
            .into_response()
    };
    let spaces = albums(s, &a.user);
    if action != "guest-links"
        && (!matches!(kind, "upload" | "view") || !spaces.iter().any(|v| v["id"] == album))
    {
        return Err(DENIED.into_response());
    }
    let remote = s.remote.status();
    let hostname = if remote["enabled"] == true && remote["running"] == true {
        s.remote.hostname()
    } else {
        ""
    };
    let db = registry(s, true).map_err(|_| unavailable())?;
    if action == "guest-revoke" {
        db.execute(
            "DELETE FROM links WHERE owner=? AND album=? AND kind=?",
            params![a.user, album, kind],
        )
        .map_err(|_| unavailable())?;
    } else if action == "guest-create" {
        let c = s
            .photos_catalog()
            .map_err(|_| unavailable())?
            .for_user(&s.core, &a.user);
        c.prepare_spaces().map_err(|_| unavailable())?;
        let ids = if kind == "view" {
            let ids = snapshot(&c, a, album).map_err(|_| unavailable())?;
            if ids.is_empty() || ids.len() > LIMIT as usize {
                return Err((
                    BUSY,
                    "Choose an album with 1 to 500 photos to share a gallery.",
                )
                    .into_response());
            }
            ids
        } else {
            vec![]
        };
        // Managers can copy a link again. Only the hash is used for lookup.
        let secret = format!(
            "{:x}",
            Sha256::digest(core::token().map_err(|_| unavailable())?)
        );
        db.execute(
            "INSERT OR REPLACE INTO links VALUES(?,?,?,?,?,?,?,?,0,?)",
            params![
                a.user,
                album,
                kind,
                hostname,
                Sha256::digest(secret.as_bytes()).as_slice(),
                secret,
                now() + LIFETIME,
                ids.len() as i64,
                json!(ids).to_string()
            ],
        )
        .map_err(|_| unavailable())?;
    }
    let local = format!(
        "{}://{}",
        if host.lan.is_some() { "https" } else { "http" },
        host.addr
    );
    let mut result = vec![];
    let mut q = db
        .prepare("SELECT kind,hostname,secret,expires,count FROM links WHERE owner=? AND album=?")
        .map_err(|_| unavailable())?;
    for space in spaces {
        let mut item = json!({"id":space["id"],"name":space["name"],"upload":null,"view":null});
        let rows = q
            .query_map(params![a.user, space["id"].as_str()], |r| {
                let kind: String = r.get(0)?;
                let address: String = r.get(1)?;
                let key: String = r.get(2)?;
                let url = if address.is_empty() && !host.remote {
                    Some(format!("{local}/guest#{key}"))
                } else if !address.is_empty() && address == hostname {
                    Some(format!("https://{address}/guest#{key}"))
                } else {
                    None
                };
                let expires: i64 = r.get(3)?;
                let count: i64 = r.get(4)?;
                Ok((
                    kind,
                    json!({"url":url,"local":address.is_empty(),"expires":expires,"count":count}),
                ))
            })
            .map_err(|_| unavailable())?;
        for row in rows {
            let (kind, data) = row.map_err(|_| unavailable())?;
            item[kind] = data;
        }
        result.push(item);
    }
    Ok(Json(json!({"public":!hostname.is_empty(),"albums":result})).into_response())
}

struct Link {
    actor: Actor,
    album: String,
    title: String,
    kind: String,
    hostname: String,
    expires: i64,
    count: i64,
    bytes: i64,
    snapshot: Vec<String>,
}
type Key = [u8; 32];
fn key(h: &HeaderMap) -> Result<Key, Status> {
    let mut values = h.get_all("x-sketos-album").iter();
    let secret = values.next().ok_or(DENIED)?.as_bytes();
    if values.next().is_some()
        || !h.contains_key(header::ORIGIN)
        || secret.len() != 64
        || !secret.iter().all(u8::is_ascii_hexdigit)
    {
        return Err(DENIED);
    }
    Ok(Sha256::digest(secret).into())
}

fn lookup(host: &Host, s: &Service, key: &Key, kind: &str) -> Result<Link, Status> {
    let db = registry(s, false).map_err(|_| DENIED)?;
    let mut link = db
        .query_row(
            "SELECT owner,album,kind,hostname,expires,count,bytes,snapshot
         FROM links WHERE digest=? AND expires>?",
            params![key.as_slice(), now()],
            |r| {
                let saved: String = r.get(7)?;
                Ok(Link {
                    actor: Actor {
                        user: r.get(0)?,
                        admin: false,
                    },
                    album: r.get(1)?,
                    kind: r.get(2)?,
                    hostname: r.get(3)?,
                    expires: r.get(4)?,
                    count: r.get(5)?,
                    bytes: r.get(6)?,
                    title: String::new(),
                    snapshot: serde_json::from_str(&saved)
                        .map_err(|_| rusqlite::Error::InvalidQuery)?,
                })
            },
        )
        .map_err(|_| DENIED)?;
    if (!kind.is_empty() && kind != link.kind)
        || (host.remote && (link.hostname.is_empty() || link.hostname != s.remote.hostname()))
        || !s.core.app_allowed(&link.actor.user, App::Photos)
        || !Workspace::app_enabled(&s.core, App::Photos).unwrap_or(false)
    {
        return Err(DENIED);
    }
    let album = albums(s, &link.actor.user)
        .into_iter()
        .find(|a| a["id"] == link.album)
        .ok_or(DENIED)?;
    link.title = album["name"].as_str().ok_or(DENIED)?.to_owned();
    Ok(link)
}

impl Link {
    fn catalog(&self, s: &Service) -> Result<Catalog, Status> {
        Ok(s.photos_catalog()
            .map_err(|_| BUSY)?
            .for_user(&s.core, &self.actor.user))
    }
    // Intersect only the requested snapshot IDs with current album membership.
    // Never page the entire album per tile. The catalog also checks access to
    // the original independently when opening the signed-in owner's preview.
    fn visible(
        &self,
        s: &Service,
        catalog: &Catalog,
        requested: &[String],
    ) -> Result<HashMap<String, i64>, Status> {
        let db = Connection::open_with_flags(
            catalog.database_path(),
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )
        .map_err(|_| BUSY)?;
        let family = s.core.member_of(&self.actor.user, "Family");
        let mut q = db
            .prepare(
                "SELECT m.photo,coalesce(r.turns,0) FROM photo_space_members m
             LEFT JOIN photo_rotations r ON r.photo=m.photo
             WHERE m.album=?1 AND (m.owner=?2 OR (m.shared=1 AND (m.scope<>'Family' OR ?3)))
             AND m.photo IN (SELECT value FROM json_each(?4))",
            )
            .map_err(|_| BUSY)?;
        let ids = json!(requested).to_string();
        let rows = q
            .query_map(params![self.album, self.actor.user, family, ids], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .map_err(|_| BUSY)?;
        rows.collect::<rusqlite::Result<_>>().map_err(|_| BUSY)
    }
    fn room(&self, n: i64) -> Result<(), Status> {
        if self.count >= LIMIT || self.bytes.saturating_add(n) > BYTE_LIMIT {
            return Err(Status::INSUFFICIENT_STORAGE);
        }
        Ok(())
    }
}

async fn info(State(host): State<Host>, headers: HeaderMap) -> Result<Json<Value>, Status> {
    let key = key(&headers)?;
    tokio::task::spawn_blocking(move || {
        let (s, link) = checked(&host, &key, "")?;
        let mut ids = vec![];
        if link.kind == "view" {
            let visible = link.visible(&s, &link.catalog(&s)?, &link.snapshot)?;
            for (i, id) in link.snapshot.iter().enumerate() {
                if visible.contains_key(id) {
                    ids.push(i.to_string());
                }
            }
        }
        let remaining = if link.kind == "upload" && link.bytes < BYTE_LIMIT {
            LIMIT.saturating_sub(link.count)
        } else {
            0
        };
        Ok(Json(
            json!({"title":link.title,"kind":link.kind,"expires":link.expires,
            "remaining":remaining,"photos":ids}),
        ))
    })
    .await
    .map_err(|_| BUSY)?
}

fn checked<'a>(
    host: &'a Host,
    key: &Key,
    kind: &str,
) -> Result<(std::sync::MutexGuard<'a, Service>, Link), Status> {
    let s = host.service.lock().map_err(|_| BUSY)?;
    let link = lookup(host, &s, key, kind)?;
    Ok((s, link))
}

async fn preview(
    State(host): State<Host>,
    Path(position): Path<String>,
    headers: HeaderMap,
) -> Result<Response, Status> {
    let key = key(&headers)?;
    let permit = tokio::time::timeout(Duration::from_secs(30), PREVIEWS.acquire())
        .await
        .map_err(|_| BUSY)?
        .map_err(|_| BUSY)?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let (catalog, actor, id, epoch) = {
            let (s, link) = checked(&host, &key, "view")?;
            let pos = position.parse::<usize>().map_err(|_| Status::NOT_FOUND)?;
            let id = link.snapshot.get(pos).ok_or(Status::NOT_FOUND)?.clone();
            let catalog = link.catalog(&s)?;
            if !link
                .visible(&s, &catalog, std::slice::from_ref(&id))?
                .contains_key(&id)
            {
                return Err(Status::NOT_FOUND);
            }
            (catalog, link.actor, id, s.file_epoch)
        };
        let _lease = file_api::lease(
            &host,
            Some(&format!("photos-preview-guest-{}", uuid::Uuid::new_v4())),
        )
        .map_err(|_| BUSY)?;
        let (original, blob, _, _, root) =
            catalog.media(&actor, &id).map_err(|_| Status::NOT_FOUND)?;
        let (file, _, _) = images::preview(&catalog, original, &blob, &root, false, false)
            .map_err(|error| {
                hearth::diagnostics::write(
                    "media",
                    "WARN",
                    format_args!("Guest gallery preview failed · {}", images::cause(&error)),
                );
                Status::NOT_FOUND
            })?;
        let mut bytes = Vec::new();
        file.take(8 * 1024 * 1024 + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| BUSY)?;
        let clean = images::clean_jpeg(&bytes).ok_or(BUSY)?;
        // Rendering can be slow. Recheck the live grant and current membership.
        let (s, link) = checked(&host, &key, "view")?;
        if epoch != s.file_epoch {
            return Err(Status::NOT_FOUND);
        }
        let visible = link.visible(&s, &catalog, std::slice::from_ref(&id))?;
        let turns = visible.get(&id).ok_or(Status::NOT_FOUND)?.to_string();
        Ok((
            [("content-type", "image/jpeg"), ("x-sketos-turns", &turns)],
            clean,
        )
            .into_response())
    })
    .await
    .map_err(|_| BUSY)?
}

struct UploadError(Status, &'static str, String);

impl From<Status> for UploadError {
    fn from(status: Status) -> Self {
        let stage = match status {
            Status::PAYLOAD_TOO_LARGE => "size",
            Status::UNSUPPORTED_MEDIA_TYPE => "format",
            Status::INSUFFICIENT_STORAGE => "capacity",
            BUSY | Status::TOO_MANY_REQUESTS => "busy",
            _ => "receive",
        };
        Self(
            status,
            stage,
            status.canonical_reason().unwrap_or("request failed").into(),
        )
    }
}

impl IntoResponse for UploadError {
    fn into_response(self) -> Response {
        // Do not let invalid tokens generate log entries. Only a random
        // reference and a fixed stage code leave the server.
        if self.0 == DENIED {
            return self.0.into_response();
        }
        let reference = format!("{:08X}", uuid::Uuid::new_v4().as_fields().0);
        hearth::diagnostics::write(
            "media",
            "WARN",
            format_args!(
                "Guest upload {reference} failed at {} (HTTP {}) · {}",
                self.1,
                self.0.as_u16(),
                self.2
            ),
        );
        (
            self.0,
            [
                ("x-sketos-reason", self.1),
                ("x-sketos-reference", &reference),
            ],
        )
            .into_response()
    }
}

struct Upload {
    file: std::fs::File,
    extension: &'static str,
    size: usize,
    hash: String,
}

// Spool to a private, unlinked file. Only a small buffer is held per upload,
// even on a slow connection with no Content-Length. The larger allowance
// requires a TIFF header here and a verified DNG before admission.
async fn receive(body: Body) -> Result<Upload, Status> {
    use futures_util::StreamExt;
    use tokio::io::{AsyncWriteExt, BufWriter};
    let tmp = tempfile::tempfile().map_err(|_| BUSY)?;
    let mut out = BufWriter::with_capacity(256 * 1024, tokio::fs::File::from_std(tmp));
    let mut stream = body.into_data_stream();
    let mut size = 0usize;
    let mut hash = Sha256::new();
    let mut head = Vec::with_capacity(12);
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|_| Status::BAD_REQUEST)?;
        if head.len() < 12 {
            head.extend_from_slice(&chunk[..chunk.len().min(12 - head.len())]);
        }
        size = size.saturating_add(chunk.len());
        if size > DNG_LIMIT || (size > FILE_LIMIT && images::extension(&head) != Some("dng")) {
            return Err(Status::PAYLOAD_TOO_LARGE);
        }
        hash.update(&chunk);
        out.write_all(&chunk)
            .await
            .map_err(|_| Status::INSUFFICIENT_STORAGE)?;
    }
    let extension = images::extension(&head).ok_or(Status::UNSUPPORTED_MEDIA_TYPE)?;
    out.flush()
        .await
        .map_err(|_| Status::INSUFFICIENT_STORAGE)?;
    let file = out.into_inner().into_std().await;
    Ok(Upload {
        file,
        extension,
        size,
        hash: format!("{:x}", hash.finalize()),
    })
}

async fn upload(
    State(host): State<Host>,
    headers: HeaderMap,
    body: Body,
) -> Result<Json<Value>, UploadError> {
    let key = key(&headers)?;
    let length = headers
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok()?.parse::<i64>().ok())
        .unwrap_or(1);
    let check = host.clone();
    tokio::task::spawn_blocking(move || {
        let (s, link) = checked(&check, &key, "upload")?;
        if length > DNG_LIMIT as i64 {
            return Err(Status::PAYLOAD_TOO_LARGE);
        }
        if s.photo_scan["active"] == true {
            return Err(BUSY);
        }
        link.room(length)
    })
    .await
    .map_err(|_| BUSY)??;
    let permit = tokio::time::timeout(Duration::from_secs(15), UPLOADS.acquire())
        .await
        .map_err(|_| Status::TOO_MANY_REQUESTS)?
        .map_err(|_| BUSY)?;
    // Also enforce the byte limit for chunked requests. Never trust an incoming
    // path, filename, extension, media type, user, or destination album.
    let received = tokio::time::timeout(Duration::from_secs(180), receive(body))
        .await
        .map_err(|_| Status::REQUEST_TIMEOUT)??;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        import_photo(host, key, received)
    })
    .await
    .map_err(|_| BUSY)?
}

fn import_photo(host: Host, key: Key, received: Upload) -> Result<Json<Value>, UploadError> {
    let _lease = file_api::lease(
        &host,
        Some(&format!("photo:guest-{}", uuid::Uuid::new_v4())),
    )
    .map_err(|_| BUSY)?;
    let Upload {
        file: mut incoming,
        extension,
        size,
        hash,
    } = received;
    let size = size as i64;
    let (catalog, files, epoch, policy) = {
        let (s, link) = checked(&host, &key, "upload")?;
        link.room(size)?;
        let c = link
            .catalog(&s)?
            .upload_to(&link.album)
            .map_err(|_| DENIED)?;
        (
            c,
            large_files::Catalog::open(&s.core).map_err(|_| BUSY)?,
            s.file_epoch,
            s.photo_policy,
        )
    };
    let batch = uuid::Uuid::new_v4().simple().to_string();
    let name = format!("Guest-{batch}.{extension}");
    let failure = |stage, detail: &str| {
        UploadError(
            Status::UNPROCESSABLE_ENTITY,
            stage,
            format!("{extension}, {size} bytes · {detail}"),
        )
    };
    let (_, volume) = files
        .root("originals")
        .map_err(|_| failure("import", "originals unavailable"))?;
    images::validate(&incoming, extension, &catalog, &volume, hash, size as u64)
        .map_err(|(stage, detail)| failure(stage, detail))?;
    incoming
        .rewind()
        .map_err(|_| failure("import", "temporary file unavailable"))?;
    let (root, tmp, mut file) = catalog
        .stage_photo(&name)
        .map_err(|_| failure("import", "could not stage original"))?;
    let stage = Stage(root, tmp);
    if std::io::copy(&mut incoming, &mut file)
        .and_then(|n| file.sync_all().map(|_| n))
        .ok()
        != Some(size as u64)
    {
        return Err(failure("import", "could not write or sync original"));
    }
    drop(file);
    drop(incoming);

    // Serialize with native scans and uploads. Charge before publication,
    // so a crash cannot reset the limit or permit overlapping reservations.
    let started = std::time::Instant::now();
    let _publish = loop {
        if let Ok(lease) = file_api::lease(&host, Some("shared-import")) {
            break lease;
        }
        if started.elapsed() >= Duration::from_secs(10) {
            return Err(BUSY.into());
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    let authorize = || -> anyhow::Result<_> {
        let (s, _) =
            checked(&host, &key, "upload").map_err(|_| anyhow::anyhow!("link unavailable"))?;
        anyhow::ensure!(
            s.file_epoch == epoch && s.photo_policy == policy,
            "access changed"
        );
        Ok(s)
    };
    {
        let s = authorize().map_err(|_| DENIED)?;
        let db = registry(&s, false).map_err(|_| BUSY)?;
        let reserved = db
            .execute(
                "UPDATE links SET count=count+1,bytes=bytes+?1
             WHERE digest=?2 AND count<?3 AND bytes+?1<=?4",
                params![size, key.as_slice(), LIMIT, BYTE_LIMIT],
            )
            .map_err(|_| BUSY)?;
        if reserved != 1 {
            return Err(Status::INSUFFICIENT_STORAGE.into());
        }
    }
    let result = catalog.scan_photos("", Some((&stage.1, &name, &batch)), authorize);
    if result
        .as_ref()
        .is_ok_and(|v| v["added"] == 1 || v["duplicates"] == 1)
    {
        return Ok(Json(json!({"ok":true})));
    }
    let (s, _) = checked(&host, &key, "upload")?;
    registry(&s, false)
        .map_err(|_| BUSY)?
        .execute(
            "UPDATE links SET count=count-1,bytes=bytes-? WHERE digest=?",
            params![size, key.as_slice()],
        )
        .map_err(|_| BUSY)?;
    let detail = match result {
        Err(e) => images::cause(&e),
        Ok(v) if v["previously_deleted"] == 1 => "skipped a previously deleted item",
        Ok(v) if v["failed"] == 1 => "catalog scan failed",
        _ => "catalog did not add the photo",
    };
    Err(failure("import", detail))
}
