//! Short-lived anonymous transfers. No client-supplied paths, account
//! sessions or persisted partial files. Authorization is live on every part.
use super::{
    BUSY, Host, Key, Status, UPLOADS, Upload, UploadError, checked, contributor, images,
    import_photo, key,
};
use axum::{
    Json,
    body::{Body, Bytes},
    extract::State,
    http::HeaderMap,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs::File,
    io::Write,
    sync::{LazyLock, Mutex, Once},
    time::{Duration, Instant},
};

const CHUNK: usize = 8 * 1024 * 1024;
const IDLE: Duration = Duration::from_secs(15 * 60);
const RETRY: Status = Status::TOO_MANY_REQUESTS;
type Id = (Key, String);
type Reply = Result<Json<Value>, UploadError>;
static TRANSFERS: LazyLock<Mutex<HashMap<Id, Transfer>>> = LazyLock::new(Mutex::default);
static CLEANER: Once = Once::new();

struct Partial {
    file: File,
    sha: Sha256,
    extension: &'static str,
}

enum Phase {
    Receiving(Box<Partial>),
    Processing,
    Finished(Reply),
}

struct Transfer {
    touched: Instant,
    total: usize,
    next: usize,
    last: Option<(usize, Key)>,
    label: Option<String>,
    phase: Phase,
}

impl Transfer {
    fn reply(&self) -> Reply {
        match &self.phase {
            Phase::Receiving(_) => Ok(Json(json!({"offset":self.next}))),
            Phase::Processing => Ok(Json(json!({"processing":true}))),
            Phase::Finished(result) => result.clone(),
        }
    }
}

fn id(headers: &HeaderMap) -> Result<Id, Status> {
    let key = key(headers)?;
    let upload = headers
        .get("x-sketos-upload")
        .and_then(|v| v.to_str().ok())
        .filter(|s| {
            s.len() == 32
                && s.bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        })
        .ok_or(Status::BAD_REQUEST)?;
    Ok((key, upload.to_owned()))
}

pub(super) async fn status(State(host): State<Host>, headers: HeaderMap) -> Reply {
    let id = id(&headers)?;
    let label = contributor(&headers, &id.0)?;
    tokio::task::spawn_blocking(move || {
        drop(checked(&host, &id.0, "upload")?);
        let map = TRANSFERS.lock().map_err(|_| BUSY)?;
        let tx = map.get(&id).filter(|tx| tx.label == label).ok_or(BUSY)?;
        tx.reply()
    })
    .await
    .map_err(|_| BUSY)?
}

pub(super) async fn chunk(State(host): State<Host>, headers: HeaderMap, body: Body) -> Reply {
    let id = id(&headers)?;
    let label = contributor(&headers, &id.0)?;
    let number = |name: &str| {
        headers
            .get(name)
            .and_then(|v| v.to_str().ok()?.parse::<usize>().ok())
            .ok_or(Status::BAD_REQUEST)
    };
    let total = number("upload-length")?;
    let offset = number("upload-offset")?;
    if offset >= total || total > i64::MAX as usize || !offset.is_multiple_of(CHUNK) {
        return Err(Status::BAD_REQUEST.into());
    }
    let check = host.clone();
    let token = id.0;
    tokio::task::spawn_blocking(move || {
        drop(checked(&check, &token, "upload")?);
        Ok::<_, Status>(())
    })
    .await
    .map_err(|_| BUSY)??;
    let permit = tokio::time::timeout(Duration::from_secs(15), UPLOADS.acquire())
        .await
        .map_err(|_| RETRY)?
        .map_err(|_| BUSY)?;
    // Bound memory by the part size even if Content-Length is absent.
    let bytes = tokio::time::timeout(Duration::from_secs(120), axum::body::to_bytes(body, CHUNK))
        .await
        .map_err(|_| Status::REQUEST_TIMEOUT)?
        .map_err(|_| Status::PAYLOAD_TOO_LARGE)?;
    if bytes.len() != CHUNK.min(total - offset) {
        return Err(Status::BAD_REQUEST.into());
    }

    CLEANER.call_once(|| {
        tokio::spawn(async {
            loop {
                tokio::time::sleep(Duration::from_secs(60)).await;
                let _ = tokio::task::spawn_blocking(|| {
                    if let Ok(mut map) = TRANSFERS.lock() {
                        map.retain(|_, tx| {
                            matches!(tx.phase, Phase::Processing) || tx.touched.elapsed() < IDLE
                        });
                    }
                })
                .await;
            }
        });
    });
    tokio::task::spawn_blocking(move || {
        drop(checked(&host, &token, "upload")?);
        let digest = Sha256::digest(&bytes).into();
        let mut map = TRANSFERS.lock().map_err(|_| BUSY)?;
        if !map.contains_key(&id) {
            if offset != 0 {
                return Err(BUSY.into());
            }
            // Only active transfers occupy temporary storage. Retain a small
            // window of finished receipts to make a lost final reply safe.
            if map
                .values()
                .filter(|tx| !matches!(tx.phase, Phase::Finished(_)))
                .count()
                >= 16
            {
                return Err(RETRY.into());
            }
            if map.len() >= 1024
                && let Some(old) = map
                    .iter()
                    .filter(|(_, tx)| matches!(tx.phase, Phase::Finished(_)))
                    .min_by_key(|(_, tx)| tx.touched)
                    .map(|(id, _)| id.clone())
            {
                map.remove(&old);
            }
            let extension = images::extension(&bytes).ok_or(Status::UNSUPPORTED_MEDIA_TYPE)?;
            let file = tempfile::tempfile().map_err(|_| Status::INSUFFICIENT_STORAGE)?;
            map.insert(
                id.clone(),
                Transfer {
                    touched: Instant::now(),
                    total,
                    next: 0,
                    last: None,
                    label: label.clone(),
                    phase: Phase::Receiving(Box::new(Partial {
                        file,
                        sha: Sha256::new(),
                        extension,
                    })),
                },
            );
        }
        let tx = map.get_mut(&id).ok_or(BUSY)?;
        if tx.total != total || tx.label != label {
            return Err(BUSY.into());
        }
        if tx.last == Some((offset, digest)) {
            return tx.reply();
        }
        if tx.next != offset {
            return Err(BUSY.into());
        }
        let Phase::Receiving(part) = &mut tx.phase else {
            return Err(BUSY.into());
        };
        if let Err(e) = append(part, &bytes) {
            map.remove(&id);
            return Err(e.into());
        }
        tx.touched = Instant::now();
        tx.last = Some((offset, digest));
        tx.next += bytes.len();
        if tx.next < total {
            return tx.reply();
        }
        let Phase::Receiving(part) = std::mem::replace(&mut tx.phase, Phase::Processing) else {
            unreachable!()
        };
        let received = Upload {
            file: part.file,
            hash: format!("{:x}", part.sha.finalize()),
            size: total,
            extension: part.extension,
            label,
        };
        drop(map);
        // A slow import must outlive the request. Retrying the final part
        // replays the receipt instead of publishing or counting the photo twice.
        tokio::spawn(async move {
            let reply = tokio::task::spawn_blocking(move || {
                let _permit = permit;
                import_photo(host, token, received)
            })
            .await
            .unwrap_or_else(|_| Err(BUSY.into()));
            if let Ok(mut map) = TRANSFERS.lock()
                && let Some(tx) = map.get_mut(&id)
            {
                tx.phase = Phase::Finished(reply);
                tx.touched = Instant::now();
            }
        });
        Ok(Json(json!({"processing":true})))
    })
    .await
    .map_err(|_| BUSY)?
}

fn append(part: &mut Partial, bytes: &Bytes) -> Result<(), Status> {
    super::space_for(&part.file, bytes.len() as u64)?;
    part.file
        .write_all(bytes)
        .map_err(|_| Status::INSUFFICIENT_STORAGE)?;
    part.sha.update(bytes);
    Ok(())
}
