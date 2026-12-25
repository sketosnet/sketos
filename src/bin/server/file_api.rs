//! Bounded, resumable transfer and in-place registration endpoints.
use super::{Host, service};
use axum::{
    Json, Router,
    body::{Body, Bytes},
    extract::{ConnectInfo, DefaultBodyLimit, Path, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, head, post},
};
use futures_util::StreamExt;
use hearth::workspace::large_files::{Actor, Begin, CHUNK, Catalog, FileError};
use serde::Deserialize;
use serde_json::json;
use std::{
    net::SocketAddr,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio_util::io::ReaderStream;

type Result<T> = std::result::Result<T, Error>;
pub(super) struct Error(pub(super) anyhow::Error);
pub(super) struct Ticket {
    token: String,
    id: String,
    revision: u64,
    created: Instant,
    family: Option<(String, String)>,
}
impl From<anyhow::Error> for Error {
    fn from(value: anyhow::Error) -> Self {
        Self(value)
    }
}
impl From<std::io::Error> for Error {
    fn from(value: std::io::Error) -> Self {
        Self(value.into())
    }
}
impl From<service::Failure> for Error {
    fn from(value: service::Failure) -> Self {
        Self(anyhow::anyhow!(match value {
            service::Failure::Denied => "Sign in again.",
            _ => "Access denied.",
        }))
    }
}
#[derive(Debug)]
struct RangeError(u64);
impl std::fmt::Display for RangeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Unsatisfiable byte range")
    }
}
impl std::error::Error for RangeError {}
impl IntoResponse for Error {
    fn into_response(self) -> Response {
        if let Some(range) = self.0.downcast_ref::<RangeError>() {
            return (
                StatusCode::RANGE_NOT_SATISFIABLE,
                [(header::CONTENT_RANGE, format!("bytes */{}", range.0))],
            )
                .into_response();
        }
        let (status, message) = if let Some(e) = self.0.downcast_ref::<FileError>() {
            (
                match e {
                    FileError::Forbidden => StatusCode::FORBIDDEN,
                    FileError::Missing => StatusCode::NOT_FOUND,
                    FileError::Conflict(_) => StatusCode::CONFLICT,
                    FileError::Full => StatusCode::INSUFFICIENT_STORAGE,
                    _ => StatusCode::BAD_REQUEST,
                },
                e.to_string(),
            )
        } else if self.0.to_string() == "Sign in again." || self.0.to_string() == "Access denied." {
            (StatusCode::UNAUTHORIZED, self.0.to_string())
        } else {
            hearth::diagnostics::write(
                "media",
                "WARN",
                format_args!("File operation failed: {:#}", self.0),
            );
            (
                StatusCode::CONFLICT,
                "File operation failed. Check the folder, connection and available space.".into(),
            )
        };
        (status, message).into_response()
    }
}
fn invalid(msg: &'static str) -> Error {
    Error(FileError::Invalid(msg).into())
}
fn bearer(headers: &HeaderMap) -> String {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .unwrap_or("")
        .into()
}
fn lock(host: &Host) -> Result<std::sync::MutexGuard<'_, service::Service>> {
    host.service
        .lock()
        .map_err(|_| invalid("Server is unavailable."))
}
pub(super) struct Lease {
    service: Arc<Mutex<service::Service>>,
    key: Option<String>,
}
impl Drop for Lease {
    fn drop(&mut self) {
        if let Ok(mut s) = self.service.lock() {
            if let Some(key) = &self.key {
                s.release_transfer(key);
                s.file_busy.remove(key);
            } else {
                s.file_streams = s.file_streams.saturating_sub(1);
            }
        }
    }
}
pub(super) fn lease(host: &Host, key: Option<&str>) -> Result<Lease> {
    let mut s = lock(host)?;
    if let Some(key) = key {
        if s.file_busy.contains(key)
            || s.file_busy.len() >= 8
            || (key.starts_with("photo:")
                && s.file_busy
                    .iter()
                    .filter(|k| k.starts_with("photo:"))
                    .count()
                    >= 3)
            || (key.starts_with("photos-index-")
                && s.file_busy
                    .iter()
                    .filter(|v| v.starts_with("photos-index-"))
                    .count()
                    >= 4)
            || (key.starts_with("photos-preview-")
                && s.file_busy
                    .iter()
                    .filter(|v| v.starts_with("photos-preview-"))
                    .count()
                    >= 4)
        {
            return Err(invalid("This operation is busy. Retry shortly."));
        }
        s.file_busy.insert(key.into());
    } else {
        if s.file_streams >= 32 {
            return Err(invalid("Too many open file streams."));
        }
        s.file_streams += 1;
    }
    Ok(Lease {
        service: host.service.clone(),
        key: key.map(str::to_owned),
    })
}
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|_| invalid("File operation stopped."))?
}
fn access(host: &Host, token: &str) -> Result<(Catalog, Actor)> {
    let mut service = lock(host)?;
    service.sync_accounts()?;
    Ok(service.file_catalog(token)?)
}

pub fn router() -> Router<Host> {
    Router::new()
        .route(
            "/file-api/uploads/{id}",
            head(upload_head).patch(upload_patch).delete(upload_delete),
        )
        .route("/file-api/content/{id}", get(content))
        .route("/music-api", post(music))
        .route("/audiobooks-api", post(audiobooks))
        .route("/file-api/{action}", post(action))
        .layer(DefaultBodyLimit::max(CHUNK as usize))
}
#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Input {
    file: String,
    job: String,
    after: String,
    path: String,
    label: String,
    action: String,
    name: String,
    person: String,
    enabled: bool,
    revision: u64,
    begin: Option<Begin>,
}
fn issue_ticket(
    host: &Host,
    token: String,
    file: String,
    revision: u64,
    family: Option<(String, String)>,
) -> Result<Response> {
    let mut s = lock(host)?;
    s.file_tickets
        .retain(|_, v| v.created.elapsed() < Duration::from_secs(1800));
    // A browser has one ticket cookie per content path. Reissue the same
    // authorized token instead of accumulating redundant download slots.
    let key = s
        .file_tickets
        .iter()
        .find(|(_, v)| {
            v.token == token && v.id == file && v.revision == revision && v.family == family
        })
        .map(|(key, _)| key.clone())
        .map_or_else(hearth::core::token, Ok)?;
    s.file_tickets.insert(
        key.clone(),
        Ticket {
            token,
            id: file.clone(),
            revision,
            created: Instant::now(),
            family,
        },
    );
    let path = format!("/file-api/content/{}", file);
    Ok((
        [(
            header::SET_COOKIE,
            format!("hearth-file={key}; Path={path}; HttpOnly; SameSite=Strict; Max-Age=1800"),
        )],
        Json(json!({"url":path})),
    )
        .into_response())
}
async fn audiobooks(State(host): State<Host>, headers: HeaderMap, body: Bytes) -> Result<Response> {
    if body.len() > 128 * 1024 {
        return Err(invalid("Audiobook request too large."));
    }
    let input: serde_json::Value =
        serde_json::from_slice(&body).map_err(|_| invalid("Invalid audiobook request."))?;
    let token = bearer(&headers);
    blocking(move || {
        let _guard = lease(&host, None)?;
        let (catalog, actor) = lock(&host)?.audiobooks_catalog(&token)?;
        if input["action"] == "ticket" {
            let file = input["file"]
                .as_str()
                .ok_or_else(|| invalid("Missing file."))?;
            catalog.audiobook_source(file, 1)?;
            return issue_ticket(&host, token, format!("audiobooks_{file}"), 1, None);
        }
        Ok(Json(catalog.audiobooks(&actor, input, || {
            lock(&host).is_ok_and(|s| s.audiobooks_allowed(&token))
        })?)
        .into_response())
    })
    .await
}
async fn music(State(host): State<Host>, headers: HeaderMap, body: Bytes) -> Result<Response> {
    if body.len() > 512 * 1024 {
        return Err(invalid("Split this change into smaller batches."));
    }
    let input: serde_json::Value =
        serde_json::from_slice(&body).map_err(|_| invalid("Invalid music request."))?;
    if host.remote && input["action"].as_str().is_some_and(|op| {
        matches!(op, "discogs-settings" | "discogs-configure") || op.starts_with("organizer-")
    }) {
        return Err(Error(FileError::Forbidden.into()));
    }
    let token = bearer(&headers);
    blocking(move || {
        let _guard = match input["action"].as_str() {
            Some("upload") => lease(&host, Some("file-creation"))?,
            Some("cover-url" | "cover-musicbrainz") => lease(&host, Some("music-artwork"))?,
            Some("import" | "artwork") => lease(
                &host,
                Some(&format!(
                    "music-{}-{}",
                    input["action"].as_str().unwrap(),
                    hearth::core::token()?
                )),
            )?,
            _ => lease(&host, None)?,
        };
        let personal = input["personal"] == true;
        let browse = input["action"] == "browse"
            || input["action"] == "ticket"
            || input["action"] == "musicbrainz-artwork-search"
            || input["action"]
                .as_str()
                .is_some_and(|action| action.starts_with("discogs-"));
        let (catalog, actor) = lock(&host)?.music_catalog(&token, personal, browse)?;
        if !personal && matches!(input["action"].as_str(),Some("upload"|"cover-url"|"cover-musicbrainz")) {
            lock(&host)?.prepare_music_folder(&actor.user)?;
        }
        if input["action"] == "artwork" {
            let audio = input["audio"]
                .as_str()
                .ok_or_else(|| invalid("Missing recording."))?;
            let bytes = catalog.embedded_cover(&actor, personal, audio)?;
            if !lock(&host)?.music_allowed(&token, personal) {
                return Err(Error(FileError::Forbidden.into()));
            }
            return Ok((
                [
                    (header::CONTENT_TYPE, "image/jpeg"),
                    (header::CACHE_CONTROL, "private, no-store"),
                ],
                bytes,
            )
                .into_response());
        }
        if input["action"] == "ticket" && !personal {
            let file = input["file"]
                .as_str()
                .ok_or_else(|| invalid("Missing file."))?;
            let rev = input["revision"]
                .as_u64()
                .ok_or_else(|| invalid("Missing version."))?;
            catalog.family_source(file, rev)?;
            return issue_ticket(&host, token, format!("music_{file}"), rev, None);
        }
        let title = match input["action"].as_str() {
            Some("import") => Some("Music import"),
            _ => None,
        };
        if let Some(title) = title {
            hearth::diagnostics::write("media", "INFO", format_args!("{title} started"));
        }
        let result = catalog.music(&actor, personal, input, || {
            lock(&host).is_ok_and(|s| {
                !_guard
                    .key
                    .as_ref()
                    .is_some_and(|key| s.cancel_work.contains(key))
                    && s.music_allowed(&token, personal)
            })
        });
        if let Some(title) = title {
            let cancelled = _guard
                .key
                .as_ref()
                .is_some_and(|key| lock(&host).is_ok_and(|s| s.cancel_work.contains(key)));
            let state = if result.is_ok() {
                "complete"
            } else if cancelled {
                "cancelled"
            } else {
                "error"
            };
            if catalog.record_job(title, state).is_err() {
                hearth::diagnostics::write(
                    "media",
                    "WARN",
                    format_args!("Could not save Music job history."),
                );
            }
        }
        if browse && !lock(&host)?.music_allowed(&token, personal) {
            return Err(Error(FileError::Forbidden.into()));
        }
        Ok(Json(result?).into_response())
    })
    .await
}
async fn action(
    State(host): State<Host>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Path(action): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response> {
    if body.len() > 8192 {
        return Err(invalid("Request is too large."));
    }
    let p: Input = serde_json::from_slice(&body).map_err(|_| invalid("Invalid file request."))?;
    let token = bearer(&headers);
    #[cfg(debug_assertions)]
    let local = super::dev_network::local_client(&headers, peer.ip());
    #[cfg(not(debug_assertions))]
    let local = peer.ip().is_loopback() && !headers.contains_key("x-hearth-proxy");
    blocking(move || dispatch(host, token, action, p, local)).await
}
fn dispatch(host: Host, token: String, action: String, p: Input, local: bool) -> Result<Response> {
    let (catalog, actor) = access(&host, &token)?;
    if host.remote && (matches!(action.as_str(), "roots" | "approve-root" | "register")
        || (action == "ticket" && p.file == "library")) {
        return Err(Error(FileError::Forbidden.into()));
    }
    let value = match action.as_str() {
        "list" => catalog.list(&actor, &p.after)?,
        "info" => catalog.info(&actor, &p.file)?,
        "jobs" => json!({"jobs":catalog.jobs(&actor)?}),
        "job" => json!(catalog.get_job(&actor, &p.job)?),
        "roots" => json!({"roots":catalog.roots(&actor)?,"canApprove":local && actor.admin}),
        "approve-root" => {
            let _guard = lease(&host, Some("file-creation"))?;
            if !local || !actor.admin {
                return Err(Error(FileError::Forbidden.into()));
            }
            json!(catalog.add_root(&actor, std::path::Path::new(&p.path), &p.label)?)
        }
        "upload" | "register" => {
            let _guard = lease(&host, Some("file-creation"))?;
            let request = p
                .begin
                .ok_or_else(|| invalid("File details are required."))?;
            let job = catalog.begin(&actor, &request, action == "register")?;
            json!(job)
        }
        "finish" => {
            let guard = lease(&host, Some(&p.job))?;
            if Catalog::family_upload(&p.job)
                && (!lock(&host)?.family_upload_allowed(&actor.user) || !catalog.music_enabled()?)
            {
                return Err(Error(FileError::Forbidden.into()));
            }
            let job = catalog.prepare_verify(&actor, &p.job)?;
            if job.state != "complete" {
                let id = job.id.clone();
                let epoch = lock(&host)?.file_epoch;
                let worker_host = host.clone();
                let title = if job.kind == "register" {
                    "File registration"
                } else {
                    "File upload"
                };
                let total = job.total;
                hearth::diagnostics::write(
                    "media",
                    "INFO",
                    format_args!("{title} verification started ({total} bytes)"),
                );
                tokio::task::spawn_blocking(move || {
                    let _guard = guard;
                    let work = (|| -> Result<()> {
                        let verified = catalog.verify(&actor, &id, |_| {
                            let s = worker_host
                                .service
                                .lock()
                                .map_err(|_| anyhow::anyhow!("Server unavailable"))?;
                            if s.cancel_work.contains(&id)
                                || s.file_epoch != epoch
                                || s.file_actor(&token).is_err()
                            {
                                anyhow::bail!("File access ended. Sign in and retry.");
                            }
                            Ok(())
                        })?;
                        let s = lock(&worker_host)?;
                        if s.cancel_work.contains(&id)
                            || s.file_epoch != epoch
                            || s.file_actor(&token).is_err()
                        {
                            return Err(invalid("File access ended. Sign in and retry."));
                        }
                        if Catalog::family_upload(&id)
                            && (!s.family_upload_allowed(&actor.user)
                                || !catalog.music_enabled()?)
                        {
                            return Err(Error(FileError::Forbidden.into()));
                        }
                        catalog.complete(
                            &actor,
                            &id,
                            &verified.0,
                            &verified.1,
                            &verified.2,
                            verified.3,
                        )?;
                        Ok(())
                    })();
                    if let Err(error) = work {
                        hearth::diagnostics::write(
                            "media",
                            "WARN",
                            format_args!("{title} failed: {}", error.0),
                        );
                        let _ = catalog.fail(&actor, &id, &error.0.to_string());
                    } else {
                        hearth::diagnostics::write(
                            "media",
                            "INFO",
                            format_args!("{title} complete ({total} bytes)"),
                        );
                    }
                });
            }
            return Ok((StatusCode::ACCEPTED, Json(json!(job))).into_response());
        }
        "edit" => {
            let mut s = lock(&host)?;
            if p.action == "grant" && p.enabled && !s.file_recipient(&p.person) {
                return Err(invalid("Choose an active household username."));
            }
            let result = catalog.edit(&actor, &p.file, &p.action, &p.name, &p.person, p.enabled)?;
            if matches!(p.action.as_str(), "grant" | "archive") {
                s.file_epoch = s.file_epoch.wrapping_add(1);
            }
            result
        }
        "ticket" | "family-ticket" => {
            let family = action == "family-ticket";
            let id = if family {
                hearth::core::token()?
            } else {
                p.file.clone()
            };
            if family {
                drop(lock(&host)?.family_file(&actor.user, &p.path, &p.name)?);
            } else if p.file == "library" {
                if !actor.admin {
                    return Err(Error(FileError::Forbidden.into()));
                }
            } else {
                catalog.info(&actor, &p.file)?;
            }
            return issue_ticket(
                &host,
                token,
                id,
                p.revision,
                family.then_some((p.path, p.name)),
            );
        }
        _ => return Err(invalid("Unknown file operation.")),
    };
    Ok(Json(value).into_response())
}

async fn upload_head(
    State(host): State<Host>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Result<Response> {
    blocking(move || {
        let (c, a) = access(&host, &bearer(&headers))?;
        let job = c.get_job(&a, &id)?;
        Ok((
            [
                ("Upload-Offset", job.offset.to_string()),
                ("Upload-Length", job.total.to_string()),
                ("Upload-State", job.state),
            ],
            StatusCode::NO_CONTENT,
        )
            .into_response())
    })
    .await
}
async fn upload_patch(
    State(host): State<Host>,
    Path(id): Path<String>,
    headers: HeaderMap,
    bytes: Bytes,
) -> Result<Response> {
    if headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        != Some("application/offset+octet-stream")
    {
        return Err(invalid("Use application/offset+octet-stream."));
    }
    let offset = headers
        .get("Upload-Offset")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok())
        .ok_or_else(|| invalid("Upload-Offset is required."))?;
    blocking(move || {
        let _lease = lease(&host, Some(&id))?;
        let token = bearer(&headers);
        let (c, a) = access(&host, &token)?;
        let epoch = lock(&host)?.file_epoch;
        if Catalog::family_upload(&id)
            && (!lock(&host)?.family_upload_allowed(&a.user) || !c.music_enabled()?)
        {
            return Err(Error(FileError::Forbidden.into()));
        }
        let job = c.append(&a, &id, offset, &bytes)?;
        let mut s = lock(&host)?;
        s.file_touch
            .retain(|_, t| t.elapsed() < Duration::from_secs(6));
        s.file_touch.insert(id.clone(), Instant::now());
        if s.file_epoch != epoch || s.file_actor(&token).is_err() {
            return Err(invalid("File access ended. Sign in and retry."));
        }
        Ok((
            [("Upload-Offset", job.offset.to_string())],
            StatusCode::NO_CONTENT,
        )
            .into_response())
    })
    .await
}
async fn upload_delete(
    State(host): State<Host>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Result<Response> {
    blocking(move || {
        let _lease = lease(&host, Some(&id))?;
        let (c, a) = access(&host, &bearer(&headers))?;
        c.cancel(&a, &id)?;
        Ok(StatusCode::NO_CONTENT.into_response())
    })
    .await
}
#[derive(Default, Deserialize)]
struct ContentQuery {
    #[serde(default)]
    revision: u64,
    #[serde(default)]
    inline: bool,
}
pub(super) fn encoded(name: &str) -> String {
    name.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}
async fn content(
    State(host): State<Host>,
    Path(id): Path<String>,
    Query(query): Query<ContentQuery>,
    method: axum::http::Method,
    headers: HeaderMap,
) -> Result<Response> {
    if host.remote && id == "library" {
        return Err(Error(FileError::Forbidden.into()));
    }
    let stream_host = host.clone();
    let range_headers = headers.clone();
    let music_stream = id.starts_with("music_");
    let audiobook_stream = id.starts_with("audiobooks_");
    let (catalog, token, opened, blob, name, folder, lease, epoch, ticket_expiry) =
        blocking(move || {
            let mut token = bearer(&headers);
            let mut revision = query.revision;
            let mut family = None;
            let mut expiry = Instant::now() + Duration::from_secs(1800);
            if token.is_empty() {
                let cookie = headers
                    .get(header::COOKIE)
                    .and_then(|v| v.to_str().ok())
                    .and_then(|v| {
                        v.split(';')
                            .find_map(|p| p.trim().strip_prefix("hearth-file="))
                    })
                    .ok_or_else(|| Error::from(service::Failure::Denied))?;
                let s = lock(&host)?;
                let ticket = s
                    .file_tickets
                    .get(cookie)
                    .filter(|v| v.id == id && v.created.elapsed() < Duration::from_secs(1800))
                    .ok_or_else(|| Error::from(service::Failure::Denied))?;
                token = ticket.token.clone();
                if host.remote && !s.public_session(&token) {return Err(Error::from(service::Failure::Denied));}
                family = ticket.family.clone();
                revision = ticket.revision;
                expiry = ticket.created + Duration::from_secs(1800);
            }
            let guard = lease(&host, None)?;
            let (c, a, id) = if let Some(file) = id.strip_prefix("music_") {
                let (c, _) = lock(&host)?.music_catalog(&token, false, false)?;
                let a = c.family_source(file, revision)?;
                (c, a, file.to_owned())
            } else if let Some(file) = id.strip_prefix("audiobooks_") {
                let (c, _) = lock(&host)?.audiobooks_catalog(&token)?;
                let a = c.audiobook_source(file, revision)?;
                (c, a, file.to_owned())
            } else {
                let (c, a) = access(&host, &token)?;
                (c, a, id)
            };
            let (f, b, n, folder) = if let Some((path, name)) = family {
                let file = lock(&host)?.family_file(&a.user, &path, &name)?;
                let blob = hearth::workspace::large_files::Blob {
                    id,
                    root: String::new(),
                    path,
                    size: file.metadata()?.len(),
                    sha256: hearth::core::token()?,
                    modified: 0,
                    kind: "family".into(),
                };
                (file, blob, name, std::fs::File::open("/")?)
            } else if id == "library" {
                if !a.admin {
                    return Err(Error(FileError::Forbidden.into()));
                }
                let temp = tempfile::NamedTempFile::new()?;
                c.snapshot(temp.path())?;
                let file = temp.into_file();
                let size = file.metadata()?.len();
                (
                    file,
                    hearth::workspace::large_files::Blob {
                        id: "library".into(),
                        root: String::new(),
                        path: String::new(),
                        size,
                        sha256: hearth::core::token()?,
                        modified: 0,
                        kind: "snapshot".into(),
                    },
                    "hearth.sqlite".into(),
                    std::fs::File::open("/")?,
                )
            } else {
                let (f, b, n, _, folder) = c.content(&a, &id, revision)?;
                (f, b, n, folder)
            };
            let epoch = lock(&host)?.file_epoch;
            Ok((c, token, f, b, n, folder, guard, epoch, expiry))
        })
        .await?;
    let family = blob.kind == "family";
    let size = blob.size;
    let range = if range_headers
        .get(header::IF_RANGE)
        .is_some_and(|v| v.as_bytes() != format!("\"{}\"", blob.sha256).as_bytes())
    {
        None
    } else {
        headers_range(&range_headers, size)?
    };
    let (start, length, status) = if let Some((start, len)) = range {
        (start, len, StatusCode::PARTIAL_CONTENT)
    } else {
        (0, size, StatusCode::OK)
    };
    let mut response = Response::builder()
        .status(status)
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CONTENT_LENGTH, length.to_string())
        .header(header::ETAG, format!("\"{}\"", blob.sha256));
    if status == StatusCode::PARTIAL_CONTENT {
        response = response.header(
            header::CONTENT_RANGE,
            format!("bytes {}-{}/{}", start, start + length - 1, size),
        );
    }
    let mime = mime_guess::from_path(&name)
        .first_or_octet_stream()
        .to_string();
    let safe = mime.starts_with("audio/")
        || mime.starts_with("video/")
        || matches!(
            mime.as_str(),
            "image/jpeg" | "image/png" | "image/webp" | "image/gif" | "image/avif"
        );
    response = response
        .header(
            header::CONTENT_TYPE,
            if safe {
                &mime
            } else {
                "application/octet-stream"
            },
        )
        .header(
            header::CONTENT_DISPOSITION,
            format!(
                "{}; filename=\"download\"; filename*=UTF-8''{}",
                if query.inline && safe {
                    "inline"
                } else {
                    "attachment"
                },
                encoded(&name)
            ),
        );
    if method == axum::http::Method::HEAD {
        return Ok(response.body(Body::empty()).unwrap());
    }
    let mut file = tokio::fs::File::from_std(opened);
    file.seek(std::io::SeekFrom::Start(start))
        .await
        .map_err(anyhow::Error::from)?;
    let reader = ReaderStream::with_capacity(file.take(length), 128 * 1024);
    let state = (reader, lease, Instant::now() - Duration::from_secs(2));
    let stream =
        futures_util::stream::try_unfold(state, move |(mut reader, lease, mut checked)| {
            let host = stream_host.clone();
            let token = token.clone();
            let c = catalog.clone();
            let folder = folder.try_clone();
            let root = blob.root.clone();
            async move {
                {
                    let s = host.playback_lock()?;
                    if s.file_epoch != epoch
                        || (if music_stream {
                            !s.music_allowed(&token, false)
                        } else if audiobook_stream {
                            !s.audiobooks_allowed(&token)
                        } else {
                            s.file_actor(&token).is_err()
                        })
                        || (family && !s.family_access(&token))
                        || Instant::now() > ticket_expiry
                    {
                        return Err(std::io::Error::other("File access ended"));
                    }
                }
                if !root.is_empty() && checked.elapsed() > Duration::from_secs(1) {
                    let folder = folder?;
                    tokio::task::spawn_blocking(move || c.check_root(&root, &folder))
                        .await
                        .map_err(std::io::Error::other)?
                        .map_err(std::io::Error::other)?;
                    checked = Instant::now();
                }
                match reader.next().await {
                    Some(Ok(bytes)) => Ok(Some((bytes, (reader, lease, checked)))),
                    Some(Err(e)) => Err(e),
                    None => Ok(None),
                }
            }
        });
    Ok(response.body(Body::from_stream(stream)).unwrap())
}
pub(super) fn headers_range(headers: &HeaderMap, size: u64) -> Result<Option<(u64, u64)>> {
    let Some(range) = headers.get(header::RANGE) else {
        return Ok(None);
    };
    let parsed = range
        .to_str()
        .ok()
        .and_then(|s| http_range::HttpRange::parse(s, size).ok());
    match parsed {
        Some(r) if r.len() == 1 => Ok(Some((r[0].start, r[0].length))),
        _ => Err(Error(RangeError(size).into())),
    }
}
