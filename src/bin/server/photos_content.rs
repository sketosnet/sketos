//! Scoped browser media cookies and bounded range streams for private Photos.
use super::super::{Host, file_api, service};
use axum::{
    Json,
    body::Body,
    extract::{Path, State},
    http::{HeaderMap, Method, StatusCode, header},
    response::{IntoResponse, Response},
};
use base64::prelude::{BASE64_URL_SAFE_NO_PAD as B64, Engine};
use futures_util::StreamExt;
use hearth::workspace::{
    large_files::{Actor, FileError},
    photos::Catalog,
};
use orion::aead;
use serde_json::json;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio_util::io::ReaderStream;
type Result<T> = std::result::Result<T, file_api::Error>;
fn invalid(message: &'static str) -> file_api::Error {
    file_api::Error(FileError::Invalid(message).into())
}
fn lock(host: &Host) -> Result<std::sync::MutexGuard<'_, service::Service>> {
    host.service
        .lock()
        .map_err(|_| invalid("Server unavailable."))
}
fn bearer(headers: &HeaderMap) -> String {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .unwrap_or("")
        .to_owned()
}
fn mime(name: &str) -> String {
    mime_guess::from_path(name)
        .first_or_octet_stream()
        .to_string()
}
fn safe(mime: &str) -> bool {
    mime.starts_with("video/")
        || matches!(
            mime,
            "image/jpeg" | "image/png" | "image/webp" | "image/gif" | "image/avif"
        )
}
// The process keeps one ephemeral key. Each cookie is bound to one photo and
// session, and access is still checked against the live session on every read.
const PASS_LIFETIME: Duration = Duration::from_secs(1800);
fn media_pass(
    key: &aead::SecretKey,
    start: Instant,
    token: &str,
    id: &str,
) -> anyhow::Result<String> {
    let payload = serde_json::to_vec(&(token, id, start.elapsed().as_secs()))?;
    Ok(B64.encode(aead::seal(key, &payload)?))
}
fn read_pass(
    key: &aead::SecretKey,
    start: Instant,
    cookie: &str,
    id: &str,
) -> Option<(String, Instant)> {
    let bytes = B64.decode(cookie).ok()?;
    let payload = aead::open(key, &bytes).ok()?;
    let (token, photo, issued): (String, String, u64) = serde_json::from_slice(&payload).ok()?;
    let expiry = start
        .checked_add(Duration::from_secs(issued))?
        .checked_add(PASS_LIFETIME)?;
    (photo == id && Instant::now() < expiry).then_some((token, expiry))
}

#[test]
fn media_passes_are_independent_scoped_and_expiring() -> anyhow::Result<()> {
    let key = aead::SecretKey::generate()?;
    let start = Instant::now();
    let first = media_pass(&key, start, "session", "first")?;
    for n in 0..1024 {
        let id = n.to_string();
        let pass = media_pass(&key, start, "session", &id)?;
        assert_eq!(read_pass(&key, start, &pass, &id).unwrap().0, "session");
    }
    assert!(read_pass(&key, start, &first, "first").is_some());
    assert!(read_pass(&key, start, &first, "other").is_none());
    assert!(read_pass(&key, start - PASS_LIFETIME, &first, "first").is_none());
    assert!(read_pass(&aead::SecretKey::generate()?, start, &first, "first").is_none());
    Ok(())
}

pub(super) fn ticket(
    s: &mut service::Service,
    token: &str,
    actor: &Actor,
    id: &str,
) -> Result<Response> {
    let (_, _, name, _, _) = s
        .photos_catalog()?
        .for_user(&s.core, &actor.user)
        .media(actor, id)?;
    let key = media_pass(&s.photo_ticket_key, s.start, token, id).map_err(file_api::Error)?;
    let base = format!("/photos-api/media/{id}/");
    Ok(([(header::SET_COOKIE,format!("hearth-photo={key}; Path={base}; HttpOnly; SameSite=Strict; Max-Age=1800"))],Json(json!({"url":format!("{base}original"),"preview":format!("{base}preview"),"thumbnail":format!("{base}thumbnail"),"mime":mime(&name),"name":name}))).into_response())
}
struct Opened {
    catalog: Catalog,
    token: String,
    expiry: Instant,
    epoch: (u64, u64),
    original: std::fs::File,
    blob: hearth::workspace::large_files::Blob,
    name: String,
    root: std::fs::File,
    lease: file_api::Lease,
}
fn open(host: &Host, id: &str, variant: &str, headers: &HeaderMap) -> Result<Opened> {
    let mut token = bearer(headers);
    let mut expiry = Instant::now() + PASS_LIFETIME;
    // Keep storage pinned while opening media, without holding the server
    // mutex across potentially slow filesystem operations.
    let lease = file_api::lease(host, None)?;
    let s = lock(host)?;
    if token.is_empty() {
        let cookie = headers
            .get(header::COOKIE)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| {
                v.split(';')
                    .find_map(|p| p.trim().strip_prefix("hearth-photo="))
            })
            .ok_or(service::Failure::Denied)?;
        (token, expiry) =
            read_pass(&s.photo_ticket_key, s.start, cookie, id).ok_or(service::Failure::Denied)?;
    }
    if host.remote && !s.public_session(&token) {return Err(service::Failure::Denied.into());}
    let actor = s.photos_actor(&token)?;
    let catalog = s.photos_catalog()?.for_user(&s.core, &actor.user);
    let epoch = (s.file_epoch, s.photo_policy);
    // Preview workers share the transfer lease so storage moves cannot race them.
    if variant != "original"
        && s.file_busy
            .iter()
            .filter(|key| key.starts_with("photos-preview-"))
            .count()
            >= 4
    {
        return Err(invalid("Photo previews are busy. Retry shortly."));
    }
    drop(s);
    let (original, blob, name, _, root) = catalog.media(&actor, id)?;
    let s = lock(host)?;
    if s.photos_identity(&token)?.user != actor.user {
        return Err(service::Failure::Forbidden.into());
    }
    if (s.file_epoch, s.photo_policy) != epoch {
        return Err(file_api::Error(FileError::Conflict("Photo library changed while loading. Retry shortly.").into()));
    }
    drop(s);
    Ok(Opened {
        catalog,
        token,
        expiry,
        epoch,
        original,
        blob,
        name,
        root,
        lease,
    })
}
pub(super) async fn content(
    State(host): State<Host>,
    Path((id, variant)): Path<(String, String)>,
    method: Method,
    axum::extract::Query(query): axum::extract::Query<std::collections::HashMap<String, String>>,
    headers: HeaderMap,
) -> Result<Response> {
    if !matches!(variant.as_str(), "original" | "preview" | "thumbnail") {
        return Ok(StatusCode::NOT_FOUND.into_response());
    }
    let prepare_host = host.clone();
    let prepare_id = id.clone();
    let prepare_headers = headers.clone();
    let prepare_variant = variant.clone();
    let refresh =
        method == Method::GET && query.get("refresh").is_some_and(|value| value == "true");
    let (opened, file, size, mime, etag) = tokio::task::spawn_blocking(move || -> Result<_> {
        let opened = open(
            &prepare_host,
            &prepare_id,
            &prepare_variant,
            &prepare_headers,
        )?;
        if prepare_variant == "original" {
            let file = opened.original.try_clone()?;
            let content_type = mime(&opened.name);
            let size = opened.blob.size;
            let etag = opened.blob.sha256.clone();
            Ok((opened, file, size, content_type, etag))
        } else {
            let _work = file_api::lease(
                &prepare_host,
                Some(&format!("photos-preview-{prepare_id}-{prepare_variant}")),
            )?;
            lock(&prepare_host)?.photos_actor(&opened.token)?;
            let result = super::images::preview(
                &opened.catalog,
                opened.original.try_clone()?,
                &opened.blob,
                &opened.root,
                prepare_variant == "thumbnail",
                refresh,
            );
            let s = lock(&prepare_host)?;
            let (file, size, _) = result?;
            // Recheck revocation/trash after decoding, before publishing any derivative bytes.
            s.photos_actor(&opened.token)?;
            if (s.file_epoch, s.photo_policy) != opened.epoch {
                return Err(file_api::Error(FileError::Conflict("Photo library changed while loading. Retry shortly.").into()));
            }
            let etag = format!("{}-{}-v2", opened.blob.sha256, prepare_variant);
            Ok((opened, file, size, "image/jpeg".to_owned(), etag))
        }
    })
    .await
    .map_err(|_| invalid("Photo operation stopped."))??;
    let range = if headers
        .get(header::IF_RANGE)
        .is_some_and(|v| v.as_bytes() != format!("\"{etag}\"").as_bytes())
    {
        None
    } else {
        file_api::headers_range(&headers, size)?
    };
    let (start, length, status) = range
        .map(|(start, len)| (start, len, StatusCode::PARTIAL_CONTENT))
        .unwrap_or((0, size, StatusCode::OK));
    let inline = safe(&mime);
    let mut response = Response::builder()
        .status(status)
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CONTENT_LENGTH, length.to_string())
        .header(header::ETAG, format!("\"{etag}\""))
        .header(
            header::CONTENT_TYPE,
            if inline {
                mime.as_str()
            } else {
                "application/octet-stream"
            },
        )
        .header(
            header::CONTENT_DISPOSITION,
            format!(
                "{}; filename=\"download\"; filename*=UTF-8''{}",
                if inline { "inline" } else { "attachment" },
                file_api::encoded(&opened.name)
            ),
        );
    if status == StatusCode::PARTIAL_CONTENT {
        response = response.header(
            header::CONTENT_RANGE,
            format!("bytes {}-{}/{}", start, start + length - 1, size),
        );
    }
    if method == Method::HEAD {
        return Ok(response.body(Body::empty()).unwrap());
    }
    let mut file = tokio::fs::File::from_std(file);
    file.seek(std::io::SeekFrom::Start(start)).await?;
    let reader = ReaderStream::with_capacity(file.take(length), 128 * 1024);
    let state = (reader, opened, Instant::now() - Duration::from_secs(2));
    let stream =
        futures_util::stream::try_unfold(state, move |(mut reader, opened, mut checked)| {
            let host = host.clone();
            async move {
                {
                    let s = host.playback_lock()?;
                    if (s.file_epoch, s.photo_policy) != opened.epoch
                        || s.photos_identity(&opened.token).is_err()
                        || Instant::now() > opened.expiry
                    {
                        return Err(std::io::Error::other("Photo access ended"));
                    }
                }
                if checked.elapsed() > Duration::from_secs(1) {
                    let c = opened.catalog.clone();
                    let root = opened.root.try_clone()?;
                    let root_id = opened.blob.root.clone();
                    tokio::task::spawn_blocking(move || c.check_root(&root_id, &root))
                        .await
                        .map_err(std::io::Error::other)?
                        .map_err(std::io::Error::other)?;
                    checked = Instant::now();
                }
                // Keep the stream lease alive until the response is consumed or dropped.
                let _ = &opened.lease;
                match reader.next().await {
                    Some(Ok(bytes)) => Ok(Some((bytes, (reader, opened, checked)))),
                    Some(Err(e)) => Err(e),
                    None => Ok(None),
                }
            }
        });
    Ok(response.body(Body::from_stream(stream)).unwrap())
}
