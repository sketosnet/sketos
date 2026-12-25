//! Photos metadata uses the normal session/app permission boundary.
use super::{Host, service};
#[path = "photos_content.rs"]
mod media;
#[path = "guest_images.rs"]
mod images;
#[path = "guest.rs"]
mod guest;
use axum::{
    Router,
    body::Bytes,
    extract::{DefaultBodyLimit, Path, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::Deserialize;
use serde_json::json;
#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Input {
    naming: Option<hearth::workspace::photos::Naming>,
    folder: String,
    after: String,
    filter: String,
    query: String,
    tag: String,
    place: String,
    camera: String,
    part: String,
    latitude: Option<f64>,
    longitude: Option<f64>,
    radius: Option<f64>,
    year: String,
    enabled: bool,
    related: String,
    role: String,
    #[serde(alias = "space")]
    album: String,
    title: String,
    position: i64,
    rotation: i64,
    ids: Vec<String>,
    expected: Vec<String>,
    order: Vec<String>,
    trash: bool,
    file: String,
    revision: u64,
    kind: String,
    id: String,
    caption: String,
    taken_at: String,
    trashed: bool,
}
pub fn router() -> Router<Host> {
    Router::new()
        .merge(guest::router())
        .route("/photos-api/upload/{name}", post(upload))
        .route("/photos-api/chunks/{name}", post(chunk))
        .route("/photos-api/upload-status/{id}", get(upload_status))
        .route("/photos-api/{action}", post(action))
        .route("/photos-api/media/{id}/{variant}", get(media::content))
        .layer(DefaultBodyLimit::max(1024 * 1024))
}
async fn action(
    State(host): State<Host>,
    Path(action): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let token = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .unwrap_or("")
        .to_owned();
    if body.len() > 8192 && !matches!(action.as_str(), "tag-photos" | "reorder" | "review-similar")
    {
        return StatusCode::PAYLOAD_TOO_LARGE.into_response();
    }
    let Ok(p) = serde_json::from_slice::<Input>(&body) else {
        return (StatusCode::BAD_REQUEST, "Invalid Photos request.").into_response();
    };
    match tokio::task::spawn_blocking(move || dispatch(host, &token, &action, p)).await {
        Ok(Ok(value)) => value,
        Ok(Err(error)) => error,
        Err(_) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            "Photos operation stopped.",
        )
            .into_response(),
    }
}
fn dispatch(host: Host, token: &str, action: &str, p: Input) -> Result<Response, Response> {
    let _operation = hearth::workspace::write_queue::operation(match action {
        "trash-photo" => "Photos · Move photo to Trash",
        "restore-visual" => "Photos · Restore photo",
        "add-photo-tag" | "remove-photo-tag" => "Photos · Edit tag",
        "save-place" | "delete-place" => "Photos · Edit place",
        "review-similar" => "Photos · Review similar photos",
        "undo-similar" => "Photos · Undo duplicate review",
        "start-purge" => "Photos · Queue empty Trash",
        "scan" | "resume-scan" => "Photos · Queue scan",
        "edit" => "Photos · Edit metadata",
        "rotate-photo" => "Photos · Rotate photo",
        _ => "Photos · Library operation",
    });
    // Keep policy changes serialized with the complete metadata transaction.
    let unavailable = || (StatusCode::SERVICE_UNAVAILABLE, "Server unavailable.").into_response();
    let (_permit, mut s) = if matches!(action,
        "trash-photo" | "restore-visual" | "add-photo-tag" | "remove-photo-tag" | "edit" | "review-similar" | "undo-similar" | "tag-photos" | "start-purge" | "rotate-photo" | "save-place"
    ) {
        // Wait for library write admission without blocking the service mutex.
        let (path, epoch) = {
            let s = host.service.lock().map_err(|_| unavailable())?;
            s.photos_actor(token).map_err(IntoResponse::into_response)?;
            let catalog = s.photos_catalog().map_err(|_| StatusCode::CONFLICT.into_response())?;
            (catalog.database_path(), s.file_epoch)
        };
        loop {
            let permit = hearth::workspace::write_queue::reserve(&path);
            match host.service.try_lock() {
                Ok(s) => {
                    if s.file_epoch != epoch {
                        return Err(StatusCode::CONFLICT.into_response());
                    }
                    break (Some(permit), s);
                }
                Err(std::sync::TryLockError::WouldBlock) => {
                    // A policy operation may itself need write admission.
                    drop(permit);
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                Err(_) => return Err(unavailable()),
            }
        }
    } else {
        (None, host.service.lock().map_err(|_| unavailable())?)
    };
    let actor = s.photos_actor(token).map_err(|e| match e {
        service::Failure::Denied => (StatusCode::UNAUTHORIZED, "Sign in again.").into_response(),
        _ => (StatusCode::FORBIDDEN, "Access denied.").into_response(),
    })?;
    if host.remote && matches!(action, "naming" | "save-naming" | "scan" | "folders") {
        return Err(StatusCode::FORBIDDEN.into_response());
    }
    if matches!(action, "guest-links" | "guest-create" | "guest-revoke") {
        return guest::manage(&host, &mut s, &actor, action, &p.album, &p.kind);
    }
    if matches!(action,"start-purge"|"purge-status"|"stop-purge") {
        let catalog=s.photos_catalog().map_err(|_|StatusCode::CONFLICT.into_response())?;
        let shared=actor.admin&&s.shared_photos(&actor.user);
        if action=="start-purge" {
            let status=catalog.enqueue_trash_purge(&actor.user,shared).map_err(|e|{
                hearth::diagnostics::write("media","WARN",format_args!("Could not queue Trash emptying: {e:#}"));
                StatusCode::CONFLICT.into_response()
            })?;
            if status["active"]==true{s.photo_pending=true;}
            return Ok(axum::Json(status).into_response());
        }
        let status=catalog.trash_purge_status(&actor.user).map_err(|_|StatusCode::CONFLICT.into_response())?;
        if action=="stop-purge" {
            if status["id"]!=p.id{return Err(StatusCode::CONFLICT.into_response());}
            cancel_job(&catalog,&mut s.photo_purge,"purge",&p.id).map_err(|_|StatusCode::CONFLICT.into_response())?;
        }
        let status=if s.photo_purge["id"]==status["id"] {s.photo_purge.clone()}else{status};
        return Ok(axum::Json(status).into_response());
    }
    if action == "upload-ready" {
        let ready = s.file_busy.len() < 8
            && s.file_busy
                .iter()
                .filter(|k| k.starts_with("photo:"))
                .count()
                < 3;
        return Ok(axum::Json(json!({"ready":ready})).into_response());
    }
    if matches!(
        action,
        "naming"
            | "save-naming"
            | "save-place"
            | "delete-place"
            | "folders"
            | "scan"
            | "resume-scan"
            | "scan-status"
            | "stop-scan"
            | "start-cleanup"
            | "cleanup-status"
            | "stop-cleanup"
            | "duplicates"
            | "review-similar"
            | "undo-similar"
            | "remove-duplicate"
    ) && !actor.admin
    {
        return Err(StatusCode::FORBIDDEN.into_response());
    }
    if matches!(
        action,
        "shared"
            | "similar"
            | "sidecar-detail"
            | "folders"
            | "scan"
            | "resume-scan"
            | "scan-status"
            | "stop-scan"
            | "start-cleanup"
            | "cleanup-status"
            | "stop-cleanup"
            | "duplicates"
            | "review-similar"
            | "undo-similar"
            | "remove-duplicate"
    ) && !s.shared_photos(&actor.user)
    {
        return Err(StatusCode::FORBIDDEN.into_response());
    }
    if matches!(
        action,
        "scan"
            | "resume-scan"
            | "start-cleanup"
            | "scan-status"
            | "stop-scan"
            | "cleanup-status"
            | "stop-cleanup"
    ) {
        let scan = action.contains("scan");
        let kind = if scan { "scan" } else { "cleanup" };
        let catalog = s
            .photos_catalog()
            .map_err(|_| StatusCode::CONFLICT.into_response())?;
        let current = if scan {
            &mut s.photo_scan
        } else {
            &mut s.photo_cleanup
        };
        let saved = catalog
            .photo_status(kind)
            .map_err(|_| StatusCode::CONFLICT.into_response())?;
        if current["state"] != "stopping" && current["id"] != saved["id"] {
            *current = saved;
        }
        if matches!(action, "scan" | "resume-scan" | "start-cleanup") {
            if action == "scan"
                && let Some(naming) = p.naming
            {
                catalog.save_naming(naming).map_err(|_| {
                    (StatusCode::BAD_REQUEST, "Check the import settings.").into_response()
                })?;
            }
            let reply = if action == "resume-scan" {
                catalog.resume_photo(&p.id, &actor.user)
            } else {
                catalog.enqueue_photo(kind, if scan { &p.folder } else { "" }, &actor.user)
            }.map_err(|_| (StatusCode::CONFLICT,"Could not queue scan. Check whether the folder is available or already queued.").into_response())?;
            let reply = if current["id"] == reply["id"] && current["active"] == true {
                current.clone()
            } else {
                reply
            };
            if current["active"] != true && current["state"] != "stopping" {
                *current = catalog
                    .photo_status(kind)
                    .map_err(|_| StatusCode::CONFLICT.into_response())?;
            }
            s.photo_pending = true;
            return Ok(axum::Json(reply).into_response());
        }
        if action.starts_with("stop-") {
            cancel_job(&catalog, current, kind, &p.id)
                .map_err(|_| StatusCode::CONFLICT.into_response())?;
        }
        return Ok(axum::Json(current.clone()).into_response());
    }
    if matches!(action, "duplicates" | "remove-duplicate") {
        let catalog = s
            .photos_catalog()
            .map_err(|_| StatusCode::CONFLICT.into_response())?;
        let epoch = s.file_epoch;
        drop(s);
        let _lease = super::file_api::lease(&host, Some("shared-import")).map_err(|_| {
            (
                StatusCode::CONFLICT,
                "Wait for the scan or upload to finish.",
            )
                .into_response()
        })?;
        catalog
            .recover_photo_change()
            .map_err(|_| StatusCode::CONFLICT.into_response())?;
        let remove = (action == "remove-duplicate").then_some((p.id.as_str(), p.related.as_str()));
        let result = catalog
            .duplicate_review(&p.after, remove, || {
                let guard = authorize(&host, Some(token), epoch)?;
                anyhow::ensure!(
                    guard.photos_actor(token).is_ok_and(|a| a.admin),
                    "access changed"
                );
                Ok(guard)
            })
            .map_err(|_| {
                (
                    StatusCode::CONFLICT,
                    "Could not verify or remove the copy. Review again.",
                )
                    .into_response()
            })?;
        return Ok(axum::Json(result).into_response());
    }
    if action == "family-library" {
        return s.prepare_family_photos(&actor.user).map(axum::Json).map(IntoResponse::into_response)
            .map_err(|_|(StatusCode::FORBIDDEN,"Enable Family sharing and Photos access before preparing shared Photos storage.").into_response());
    }
    if matches!(action, "extract-metadata" | "parse-sidecar" | "info") {
        let catalog = s
            .photos_catalog()
            .map_err(|_| (StatusCode::CONFLICT, "Photos catalog unavailable.").into_response())?;
        let catalog = catalog.for_user(&s.core, &actor.user);
        let policy = s.photo_policy;
        drop(s);
        let _lease = super::file_api::lease(&host, Some(&format!("photos-index-{}", p.id)))
            .map_err(IntoResponse::into_response)?;
        // Tools run on a bounded blocking worker, outside the household policy lock.
        let epoch = {
            let s = host
                .service
                .lock()
                .map_err(|_| StatusCode::SERVICE_UNAVAILABLE.into_response())?;
            s.photos_actor(token).map_err(IntoResponse::into_response)?;
            s.file_epoch
        };
        let value = (|| -> anyhow::Result<serde_json::Value> {
            if action == "info" {
                return catalog.original_info(&actor, &p.id);
            }
            if action == "extract-metadata" {
                let value = catalog.extract_metadata(&actor, &p.id)?;
                if value["status"] == "ready" {
                    catalog.reconcile(&actor, &p.id)?;
                }
                Ok(value)
            } else {
                catalog.parse_sidecar(&actor, &p.id)
            }
        })()
        .map_err(|_| {
            (
                StatusCode::CONFLICT,
                "Metadata could not be read. Original preserved; check format support and retry.",
            )
                .into_response()
        })?;
        let s = host
            .service
            .lock()
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE.into_response())?;
        s.photos_actor(token).map_err(IntoResponse::into_response)?;
        if s.file_epoch != epoch || s.photo_policy != policy {
            return Err((
                StatusCode::CONFLICT,
                "Photos changed during metadata reading. Refresh and retry.",
            )
                .into_response());
        }
        return Ok(axum::Json(value).into_response());
    }
    if action == "companions" && p.id.is_empty() && !s.shared_photos(&actor.user) {
        return Err(StatusCode::FORBIDDEN.into_response());
    }
    if matches!(
        action,
        "shared" | "library" | "menu-counts" | "places" | "tags" | "tag-page" | "photo-tags" | "info-cached"
    ) {
        // Count months and read the wall without serializing playback behind
        // the timeline query. Hold storage stable and recheck policy on return.
        let sharing = s.shared_photos(&actor.user);
        let policy = s.photo_policy;
        let epoch = s.file_epoch;
        let catalog = hearth::workspace::photos::Catalog::open_metadata(&s.core)
            .map_err(|_| StatusCode::CONFLICT.into_response())?;
        let catalog = catalog.for_user(&s.core, &actor.user);
        drop(s);
        let _lease = super::file_api::lease(&host, None).map_err(IntoResponse::into_response)?;
        let wall = if action == "tags" {
            catalog.tags()
        } else if action == "tag-page" {
            catalog.tagged_page(&p.tag, &p.after)
        } else if action == "photo-tags" {
            catalog.photo_tags(&p.id)
        } else if action == "info-cached" {
            catalog.basic_original_info(&actor,&p.id)
        } else if action == "places" {
            catalog.place_libraries(&actor, &p.album)
        } else if action == "menu-counts" {
            catalog.menu_counts(&actor)
        } else if action == "library" {
            catalog.place_page_part(
                &p.after, &p.filter, &p.year, &p.album, &p.place, &p.camera, &p.part,
            )
        } else {
            catalog.shared_page(&p.after, &p.filter, &p.year)
        }
        .map_err(|_| StatusCode::CONFLICT.into_response())?;
        let guard = authorize(&host, sharing.then_some(token), epoch)
            .map_err(|_| StatusCode::FORBIDDEN.into_response())?;
        if guard.photo_policy != policy {
            return Err(StatusCode::CONFLICT.into_response());
        }
        if !sharing {
            guard
                .photos_actor(token)
                .map_err(IntoResponse::into_response)?;
        }
        return Ok(axum::Json(wall).into_response());
    }
    if action == "ticket" {
        return media::ticket(&mut s, token, &actor, &p.id).map_err(IntoResponse::into_response);
    }
    let work = || -> anyhow::Result<serde_json::Value> {
        let catalog = if matches!(action, "spaces" | "albums") {
            hearth::workspace::photos::Catalog::open_metadata(&s.core)?
        } else {
            s.photos_catalog()?
        };
        if matches!(action, "spaces" | "albums" | "create-album") {
            catalog.migrate_spaces(&mut s.core)?;
        }
        let catalog = catalog.for_user(&s.core, &actor.user);
        if matches!(action, "spaces" | "albums" | "tag-photos") {
            catalog.prepare_spaces()?;
        }
        if action == "place" {
            anyhow::ensure!(
                s.core.member_of(&actor.user, &p.album)
                    && s.core
                        .space_applies(&p.album, hearth::workspace::App::Photos),
                "Space unavailable"
            );
        }
        Ok(match action {
            "history" => catalog.history_for(
                if s.photo_scan["active"] == true {
                    s.photo_scan["id"].as_str().unwrap_or("")
                } else {
                    ""
                },
                &p.id,
                &p.after,
                actor.admin && s.shared_photos(&actor.user),
            )?,
            "save-place" => catalog.save_place(
                &actor,
                &p.id,
                &p.title,
                p.latitude.unwrap_or(f64::NAN),
                p.longitude.unwrap_or(f64::NAN),
                p.radius.unwrap_or(f64::NAN),
            )?,
            "delete-place" => catalog.delete_place(&actor, &p.id)?,
            "similar" => catalog.similar(&p.id)?,
            "trash-photo" => catalog.trash_photo(&actor, &p.id)?,
            "rotate-photo" => catalog.rotate_photo(&actor,&p.id,p.rotation)?,
            "visual-trash" => catalog.visual_trash(&actor, &p.after)?,
            "restore-visual" => catalog.restore_visual(&actor, &p.id)?,
            "review-similar" => catalog.review_similar(&p.id, &p.expected, &p.ids)?,
            "undo-similar" => catalog.undo_similar_review(&p.id)?,
            "naming" => json!(catalog.naming()?),
            "save-naming" => {
                catalog.save_naming(p.naming.ok_or_else(|| anyhow::anyhow!("missing naming"))?)?
            }
            "folders" => catalog.folders(&p.folder)?,
            "companions" => catalog.shared_companions(&p.id, &p.after)?,
            "sidecar-detail" => catalog.shared_detail(&p.id)?,
            "browse" => catalog.browse(&actor, &p.after, p.trash, &p.filter, &p.query, &p.year)?,
            "show-as-video" => catalog.show_as_video(&actor, &p.id, p.enabled)?,
            "metadata" => catalog.metadata(&actor, &p.id)?,
            "relationships" => catalog.relationships_page(&actor, &p.id, &p.after)?,
            "link" => catalog.link(&actor, &p.id, &p.related, &p.kind, &p.role)?,
            "unlink" => catalog.unlink(&actor, &p.id, &p.related, &p.kind, &p.role)?,
            "reconcile" => catalog.reconcile(&actor, &p.id)?,
            "add-photo-tag" => catalog.edit_photo_tag(&p.id, &p.tag, true)?,
            "remove-photo-tag" => catalog.edit_photo_tag(&p.id, &p.tag, false)?,
            "tag-photos" => catalog.tag_photos(&actor, &p.album, &p.ids, !p.enabled)?,
            "spaces" => catalog.photo_spaces(&actor)?,
            "albums" => catalog.albums(&actor, &p.after)?,
            "space-items" | "album-items" => catalog.album_items(&actor, &p.album, &p.after)?,
            "create-album" => {
                let id = s.core.create_for_apps(
                    &actor.user,
                    &p.title,
                    "",
                    Some([hearth::workspace::App::Photos].into()),
                )?;
                catalog.for_user(&s.core, &actor.user).prepare_spaces()?;
                json!({"id":id})
            }
            "rename-album" | "delete-album" => {
                anyhow::ensure!(
                    s.core
                        .spaces(&actor.user, false)
                        .iter()
                        .any(|v| v["id"] == p.album
                            && v["apps"] == json!(["photos"])
                            && v["manager"] == actor.user
                            && !p.album.starts_with("home:")
                            && p.album != "Family"),
                    "Use Space settings"
                );
                if action == "rename-album" {
                    s.core.edit_space(&actor.user, &p.album, &p.title, None)?;
                } else {
                    s.core.delete_space(&actor.user, &p.album)?;
                }
                json!({"id":p.album})
            }
            "place" => catalog.place(&actor, &p.album, &p.id, p.position, &p.caption)?,
            "remove-placement" => catalog.remove_placement(&actor, &p.album, &p.id)?,
            "reorder" => catalog.reorder(&actor, &p.album, &p.expected, &p.order)?,
            "files" => catalog.files(&actor, &p.after)?,
            "list" => catalog.list(&actor, &p.after, p.trash)?,
            "attach" => catalog.attach(&actor, &p.file, p.revision, &p.kind)?,
            "edit" => catalog.edit(&actor, &p.id, &p.caption, &p.taken_at, p.trashed)?,
            _ => return Err(anyhow::anyhow!("Unknown Photos action")),
        })
    };
    let result = work().map(axum::Json).map(IntoResponse::into_response);
    if matches!(
        action,
        "edit"
            | "tag-photos"
            | "delete-album"
            | "trash-photo"
            | "restore-visual"
            | "review-similar"
            | "undo-similar"
    ) && result.is_ok()
    {
        s.photo_policy = s.photo_policy.wrapping_add(1);
    }
    result.map_err(|error| {
        hearth::diagnostics::write("media", "WARN", format_args!("Photos {action} failed: {error:#}"));
        if hearth::workspace::photos::database_busy(&error) {
            return (StatusCode::SERVICE_UNAVAILABLE, "Photos is busy saving changes. Retry shortly.").into_response();
        }
        (StatusCode::CONFLICT,axum::Json(json!({"error":"Photos operation could not be completed. Check ownership, metadata and original availability."}))).into_response()
    })
}

pub(super) fn stop_job(
    catalog: &hearth::workspace::photos::Catalog,
    current: &mut serde_json::Value,
    id: &str,
) -> anyhow::Result<()> {
    anyhow::ensure!(
        current["active"] == true && current["id"] == id,
        "stale operation"
    );
    let mut stopped = current.clone();
    stopped["active"] = json!(false);
    stopped["state"] = json!("stopped");
    catalog.cancel_photo_job(id, &stopped)?;
    if current["state"] == "queued" {
        *current = stopped;
    } else {
        current["state"] = json!("stopping");
    }
    Ok(())
}

pub(super) fn cancel_job(
    catalog: &hearth::workspace::photos::Catalog,
    current: &mut serde_json::Value,
    kind: &str,
    id: &str,
) -> anyhow::Result<()> {
    if current["id"] == id {
        return stop_job(catalog, current, id);
    }
    let mut queued = catalog.photo_job_status(kind, id)?;
    anyhow::ensure!(
        queued["state"] == "queued" && queued["active"] == true,
        "stale operation"
    );
    stop_job(catalog, &mut queued, id)
}

fn authorize<'a>(
    host: &'a Host,
    token: Option<&str>,
    epoch: u64,
) -> anyhow::Result<std::sync::MutexGuard<'a, service::Service>> {
    let s = host
        .service
        .lock()
        .map_err(|_| anyhow::anyhow!("server unavailable"))?;
    anyhow::ensure!(s.file_epoch == epoch, "access changed");
    if let Some(token) = token {
        let actor = s
            .photos_actor(token)
            .map_err(|_| anyhow::anyhow!("sign in again"))?;
        anyhow::ensure!(s.shared_photos(&actor.user), "sharing off");
    }
    Ok(s)
}
// Release abandoned slots even while a long scan owns the import lease.
pub(super) fn expire_uploads(host: &Host) {
    let abandoned = {
        let Ok(mut slots) = host.photo_upload.lock() else {
            return;
        };
        let Ok(s) = host.service.lock() else { return };
        slots
            .extract_if(.., |upload| {
                s.photo_transfers
                    .get(&upload.key)
                    .is_none_or(|j| j["state"] == "stopping")
                    || upload.updated.elapsed().as_secs() >= 120
                    || s.file_epoch != upload.epoch
                    || s.photo_policy != upload.policy
            })
            .collect::<Vec<_>>()
    };
    // Lease drop takes the service lock.
    drop(abandoned);
}

// Only one scan, cleanup, or upload can publish library changes at once.
pub(super) fn run_next(host: &Host) -> anyhow::Result<bool> {
    let lock = || {
        host.service
            .lock()
            .map_err(|_| anyhow::anyhow!("service unavailable"))
    };
    {
        let s = lock()?;
        if !s.photo_pending || !hearth::workspace::Workspace::app_enabled(&s.core,hearth::workspace::App::Photos)? {
            return Ok(false);
        }
    }
    let Ok(_lease) = super::file_api::lease(host, Some("shared-import")) else {
        return Ok(false);
    };
    let catalog = lock()?.photos_catalog()?;
    catalog.recover_photo_change()?;
    let (catalog, job, epoch) = {
        let mut s = lock()?;
        let Some(job) = catalog.next_photo_job()? else {
            s.photo_pending = false;
            return Ok(false);
        };
        let owner=job["owner"].as_str().unwrap_or("");
        let purge=job["kind"]=="purge";
        if !(if purge{s.photo_purge_allowed(owner,job["shared"]==true)}else{s.photo_jobs_allowed(Some(owner))}) {
            return Ok(false);
        }
        let scan = job["kind"] == "scan";
        if scan {
            s.photo_scan_rate = Default::default();
        }
        let current = if scan {
            &mut s.photo_scan
        } else if purge {
            &mut s.photo_purge
        } else {
            &mut s.photo_cleanup
        };
        *current = json!({"id":job["id"],"folder":job["folder"],"delete_duplicates":job["delete_duplicates"],"active":true,"state":if scan{"finding"}else{"running"},"removed":job["removed"],"bytes":job["bytes"],"skipped":0});
        if purge {current["total"]=job["total"].clone();current["done"]=job["removed"].clone();current["shared"]=job["shared"].clone();}
        (catalog, job, s.file_epoch)
    };
    let id = job["id"].as_str().unwrap();
    let owner = job["owner"].as_str().unwrap();
    let folder = job["folder"].as_str().unwrap();
    let scan = job["kind"] == "scan";
    let purge = job["kind"] == "purge";
    let title = if scan {"Photo scan"} else if purge {"Empty photo trash"} else {"Exact duplicate cleanup"};
    hearth::diagnostics::write(
        "media",
        "INFO",
        format_args!(
            "{title} started: {}",
            if folder.is_empty() {
                "All Photos"
            } else {
                folder
            }
        ),
    );
    let authorize_job = || {
        let s = lock()?;
        anyhow::ensure!(
            s.file_epoch == epoch && (if purge{s.photo_purge_allowed(owner,job["shared"]==true)}else{s.photo_jobs_allowed(Some(owner))}),
            "permissions changed"
        );
        Ok(s)
    };
    let result = (|| -> anyhow::Result<serde_json::Value> {
        anyhow::ensure!(
            job["unchanged"] == true,
            "storage or import settings changed"
        );
        drop(authorize_job()?);
        if scan {
            let _operation = hearth::workspace::write_queue::operation("Photos · Scan");
            let logged = std::cell::Cell::new(std::time::Instant::now());
            let rules = serde_json::from_value(job["rules"].clone())?;
            // The shared-import lease prevents storage moves and concurrent
            // scan publication. Release the service lock after checking access
            // so slow NAS writes cannot block browsing or authentication.
            catalog.scan_with_rules(
                folder,
                None,
                id,
                rules,
                || {
                    drop(authorize_job()?);
                    Ok(())
                },
                |mut progress| {
                    let Ok(mut s) = lock() else { return false };
                    if s.photo_scan["state"] == "stopping" {
                        return false;
                    }
                    progress["id"] = json!(id);
                    progress["state"] = json!("running");
                    progress["folder"] = json!(folder);
                    progress["active"] = json!(true);
                    progress["delete_duplicates"] = job["delete_duplicates"].clone();
                    if let Some(done) = progress["processed"].as_u64() {
                        s.photo_scan_rate.observe(std::time::Instant::now(), done);
                    }
                    s.photo_scan = progress.clone();
                    drop(s);
                    if logged.get().elapsed() >= std::time::Duration::from_secs(60) {
                        hearth::diagnostics::write("media", "INFO", format_args!("Photo scan: {} of {} processed, {} added, {} duplicates, {} failed", progress["processed"], progress["total"], progress["added"], progress["duplicates"], progress["failed"]));
                        logged.set(std::time::Instant::now());
                    }
                    true
                },
            )
        } else if purge {
            let _operation=hearth::workspace::write_queue::operation("Photos · Permanently remove trashed originals");
            let complete=catalog.purge_trash(id, |progress|{
                let mut s=authorize_job()?;
                let status=&mut s.photo_purge;
                if status["state"]=="stopping"{return Ok(false);}
                if let Some(fields)=progress.as_object(){status.as_object_mut().unwrap().extend(fields.clone());}
                Ok(true)
            })?;
            let mut last=lock()?.photo_purge.clone();last["stopped"]=json!(!complete);Ok(last)
        } else {
            let _operation = hearth::workspace::write_queue::operation("Photos · Exact duplicate cleanup");
            let complete = catalog.cleanup_duplicates(|removed, bytes, skipped| {
                let mut s = authorize_job()?;
                let status = &mut s.photo_cleanup;
                status["removed"] = json!(job["removed"].as_u64().unwrap() + removed);
                status["bytes"] = json!(job["bytes"].as_u64().unwrap() + bytes);
                status["skipped"] = json!(skipped);
                Ok((status["state"] != "stopping").then_some(s))
            }, |entry| {
                let mut s = lock()?;
                let status = &mut s.photo_cleanup;
                if !status["recent"].is_array() {
                    status["recent"] = json!([]);
                }
                let recent = status["recent"].as_array_mut().unwrap();
                recent.push(entry);
                if recent.len() > 100 {
                    recent.remove(0);
                }
                Ok(())
            })?;
            let mut last = lock()?.photo_cleanup.clone();
            last["stopped"] = json!(!complete);
            Ok(last)
        }
    })();
    let mut s = lock()?;
    let current = if scan {
        &mut s.photo_scan
    } else if purge {
        &mut s.photo_purge
    } else {
        &mut s.photo_cleanup
    };
    if current["state"] != "stopping"
        && result
            .as_ref()
            .err()
            .is_some_and(hearth::workspace::photos::database_busy)
    {
        current["state"] = json!("queued");
        // Keep the persisted job and its completed-file checkpoints. The next
        // queue pass recovers any outstanding filesystem change before retrying.
        return Err(result.unwrap_err());
    }
    let mut last = result.unwrap_or_else(|error| {
        hearth::diagnostics::write(
            "media",
            "WARN",
            format_args!("Photo {id} interrupted: {error:#}"),
        );
        let mut state = current.clone();
        state["error"] = json!(true);
        state
    });
    last["id"] = json!(id);
    last["active"] = json!(false);
    last["folder"] = json!(folder);
    last["state"] = json!(if current["state"] == "stopping"
        || last["stopped"] == true && last["denied"] != true
    {
        "stopped"
    } else if last["error"] == true || last["denied"] == true {
        "interrupted"
    } else {
        "complete"
    });
    catalog.finish_photo_job(id, &last)?;
    let state = last["state"].as_str().unwrap_or("unknown");
    let message = if scan {
        format!(
            "{title} {state}: {} processed, {} added, {} duplicates, {} failed",
            last["processed"], last["added"], last["duplicates"], last["failed"]
        )
    } else {
        format!("{title} {state}: {} removed", last["removed"])
    };
    *current = last;
    drop(s);
    hearth::diagnostics::write("media", "INFO", format_args!("{message}"));
    Ok(true)
}
struct Stage(std::fs::File, String);
impl Drop for Stage {
    fn drop(&mut self) {
        let _ = rustix::fs::unlinkat(&self.0, &*self.1, rustix::fs::AtFlags::empty());
    }
}
// Keep the staged file open across requests so a
// client cannot supply a path or replace a previous chunk by guessing an offset.
pub(super) struct PendingUpload {
    lease: super::file_api::Lease,
    stage: Stage,
    out: tokio::fs::File,
    updated: std::time::Instant,
    key: String,
    name: String,
    batch: String,
    epoch: u64,
    policy: u64,
    total: Option<u64>,
    bytes: u64,
    reimport_deleted: bool,
}

// Only retain the last few outcomes, without paths or original names.
pub(super) struct UploadResult {
    owner: String,
    id: String,
    outcome: Option<Result<serde_json::Value, StatusCode>>,
}

async fn upload_status(
    State(host): State<Host>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Result<Response, StatusCode> {
    let token = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .ok_or(StatusCode::UNAUTHORIZED)?;
    let user = host
        .service
        .lock()
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
        .photos_actor(token)
        .map_err(|_| StatusCode::FORBIDDEN)?
        .user;
    let results = host
        .photo_results
        .lock()
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    let job = results
        .iter()
        .find(|r| r.owner == user && r.id == id)
        .ok_or(StatusCode::NOT_FOUND)?;
    match &job.outcome {
        None => Ok(StatusCode::ACCEPTED.into_response()),
        Some(Ok(summary)) => Ok(axum::Json(summary.clone()).into_response()),
        Some(Err(status)) => Err(*status),
    }
}

async fn chunk(
    State(host): State<Host>,
    Path(name): Path<String>,
    headers: HeaderMap,
    body: axum::body::Body,
) -> Result<Response, StatusCode> {
    receive(host, name, headers, body, true).await
}
async fn upload(
    State(host): State<Host>,
    Path(name): Path<String>,
    headers: HeaderMap,
    body: axum::body::Body,
) -> Result<Response, StatusCode> {
    receive(host, name, headers, body, false).await
}
async fn receive(
    host: Host,
    name: String,
    headers: HeaderMap,
    body: axum::body::Body,
    chunked: bool,
) -> Result<Response, StatusCode> {
    use futures_util::StreamExt;
    use tokio::io::AsyncWriteExt;
    let token = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .ok_or(StatusCode::UNAUTHORIZED)?
        .to_owned();
    let number = |key: &str| {
        headers
            .get(key)
            .and_then(|v| v.to_str().ok()?.parse::<u64>().ok())
    };
    let length = number("content-length");
    let reimport_deleted=headers.get("x-hearth-reimport-deleted").and_then(|v|v.to_str().ok())==Some("true");
    let (offset, total, id) = if chunked {
        let offset = number("upload-offset").ok_or(StatusCode::BAD_REQUEST)?;
        let total = number("upload-length").ok_or(StatusCode::BAD_REQUEST)?;
        let size = length.ok_or(StatusCode::LENGTH_REQUIRED)?;
        if total > hearth::workspace::large_files::MAX_FILE || size > 8 * 1024 * 1024 {
            return Err(StatusCode::PAYLOAD_TOO_LARGE);
        }
        if size == 0 || offset >= total || size > total - offset {
            return Err(StatusCode::BAD_REQUEST);
        }
        let id = headers
            .get("x-hearth-upload")
            .and_then(|v| v.to_str().ok())
            .filter(|v| v.len() == 32 && v.bytes().all(|b| b.is_ascii_hexdigit()))
            .ok_or(StatusCode::BAD_REQUEST)?;
        (offset, Some(total), id.to_string())
    } else {
        (
            0,
            length,
            hearth::core::token().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?,
        )
    };
    let key = format!("photo:{id}");
    let lease = if offset == 0 {
        Some(super::file_api::lease(&host, Some(&key)).map_err(|_| {
            if chunked {
                StatusCode::LOCKED
            } else {
                StatusCode::CONFLICT
            }
        })?)
    } else {
        None
    };
    let (catalog, epoch, user, policy) = {
        let s = host
            .service
            .lock()
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
        let a = s.photos_actor(&token).map_err(|_| StatusCode::FORBIDDEN)?;
        let target = headers
            .get("x-hearth-space")
            .map(|v| v.to_str().map_err(|_| StatusCode::BAD_REQUEST))
            .transpose()?
            .unwrap_or("");
        let catalog = s
            .photos_catalog()
            .map_err(|_| StatusCode::CONFLICT)?
            .for_user(&s.core, &a.user)
            .upload_to(target)
            .map_err(|_| StatusCode::FORBIDDEN)?;
        if offset == 0 && !target.is_empty() {
            catalog.prepare_spaces().map_err(|_| StatusCode::CONFLICT)?;
        }
        (catalog, s.file_epoch, a.user, s.photo_policy)
    };
    let batch = match headers
        .get("x-hearth-batch")
        .and_then(|v| v.to_str().ok())
        .filter(|s| s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        Some(v) => v.to_owned(),
        None if chunked => return Err(StatusCode::BAD_REQUEST),
        None => hearth::core::token().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?,
    };
    let batch = format!(
        "{user}:{}:{batch}",
        headers
            .get("x-hearth-space")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
    );
    let mut transfer = if let Some(lease) = lease {
        let (root, tmp, file) = catalog
            .stage_photo(&name)
            .map_err(|_| StatusCode::BAD_REQUEST)?;

        host.service
            .lock()
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
            .photo_transfers.insert(key.clone(),
            json!({"id":key,"title":"Photo upload","label":user,"state":"running","cancel":true,"unit":"bytes","done":0,"total":total}),
        );
        PendingUpload {
            lease,
            stage: Stage(root, tmp),
            out: tokio::fs::File::from_std(file),
            updated: std::time::Instant::now(),
            key: key.clone(),
            name: name.clone(),
            batch: batch.clone(),
            epoch,
            policy,
            total,
            bytes: 0,
            reimport_deleted,
        }
    } else {
        let mut slot = host
            .photo_upload
            .lock()
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
        let index = slot
            .iter()
            .position(|u| {
                u.key == key
                    && u.name == name
                    && u.batch == batch
                    && u.epoch == epoch
                    && u.policy == policy
                    && u.total == total
                    && u.reimport_deleted == reimport_deleted
                    && u.bytes == offset
            })
            .ok_or(StatusCode::CONFLICT)?;
        slot.swap_remove(index)
    };
    let mut bytes = offset;
    let mut stream = body.into_data_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|_| StatusCode::BAD_REQUEST)?;
        bytes += chunk.len() as u64;
        if let Some(job) = host
            .service
            .lock()
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
            .photo_transfers
            .get_mut(&key)
        {
            if job["state"] == "stopping" {
                return Err(StatusCode::CONFLICT);
            }
            job["done"] = json!(bytes);
        }
        if (!chunked && bytes > 4 * 1024 * 1024 * 1024) || total.is_some_and(|t| bytes > t) {
            return Err(StatusCode::PAYLOAD_TOO_LARGE);
        }
        transfer
            .out
            .write_all(&chunk)
            .await
            .map_err(|_| StatusCode::INSUFFICIENT_STORAGE)?;
    }
    transfer
        .out
        .flush()
        .await
        .map_err(|_| StatusCode::INSUFFICIENT_STORAGE)?;
    if length.is_some_and(|n| bytes - offset != n) {
        return Err(StatusCode::BAD_REQUEST);
    }
    if chunked && total.is_some_and(|n| bytes < n) {
        transfer.bytes = bytes;
        transfer.updated = std::time::Instant::now();
        host.photo_upload
            .lock()
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
            .push(transfer);
        return Ok(axum::Json(json!({"offset":bytes})).into_response());
    }
    let PendingUpload {
        lease: _lease,
        stage,
        out,
        ..
    } = transfer;
    out.sync_all()
        .await
        .map_err(|_| StatusCode::INSUFFICIENT_STORAGE)?;
    drop(out);
    let results = host.photo_results.clone();
    let mut publish = super::file_api::lease(&host, Some("shared-import")).ok();
    if !chunked && publish.is_none() {
        return Err(StatusCode::CONFLICT);
    }
    let background = chunked && (offset > 0 || publish.is_none());
    let owner = user.clone();
    let finish = async move {
        // Staging is parallel. Serialize duplicate checks and publication with scans.
        loop {
            {
                let mut s = host
                    .service
                    .lock()
                    .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
                if s.file_epoch != epoch || s.photo_policy != policy {
                    return Err(StatusCode::CONFLICT);
                }
                let job = s
                    .photo_transfers
                    .get_mut(&key)
                    .ok_or(StatusCode::CONFLICT)?;
                if job["state"] == "stopping" {
                    return Err(StatusCode::CONFLICT);
                }
                if publish.is_some() {
                    job["state"] = json!("running");
                    job["stage"] = json!("Verifying");
                    break;
                }
                job["state"] = json!("queued");
                job["stage"] = json!("Waiting to import");
            }
            tokio::time::sleep(std::time::Duration::from_millis(400)).await;
            publish = super::file_api::lease(&host, Some("shared-import")).ok();
        }
        let result = tokio::task::spawn_blocking(move || {
            let _lease = _lease;
            let _publish = publish;
            let mut rules=catalog.naming()?;rules.reimport_deleted=reimport_deleted;
            catalog.scan_with_rules("", Some((&stage.1, &name, &batch)), &hearth::core::token()?,rules, || {
                let s = authorize(&host, None, epoch)?;
                let current = s
                    .photos_actor(&token)
                    .map_err(|_| anyhow::anyhow!("session expired"))?;
                anyhow::ensure!(
                    current.user == user && s.photo_policy == policy,
                    "user changed"
                );
                anyhow::ensure!(
                    !s.photo_transfers
                        .get(&key)
                        .is_some_and(|job| job["state"] == "stopping"),
                    "upload cancelled"
                );
                Ok(s)
            }, |_|true)
        })
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .map_err(|_| StatusCode::CONFLICT)?;
        if result["added"] != 1 && result["duplicates"] != 1 && result["previously_deleted"] != 1 {
            return Err(StatusCode::UNPROCESSABLE_ENTITY);
        }
        Ok(result)
    };
    let finish = async {
        let result = finish.await;
        match &result {
            Ok(value) => hearth::diagnostics::write(
                "media",
                "INFO",
                format_args!(
                    "Photo upload complete: {} added, {} exact duplicates",
                    value["added"], value["duplicates"]
                ),
            ),
            Err(status) => hearth::diagnostics::write(
                "media",
                "WARN",
                format_args!("Photo upload failed or interrupted ({status})"),
            ),
        }
        result
    };
    if !background {
        return finish.await.map(|value| axum::Json(value).into_response());
    }
    // Hashing a large video on a network volume may take longer than the
    // proxy timeout. Keep the import lease until publication completes.
    let receipt = hearth::core::token().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    {
        let mut jobs = results
            .lock()
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
        jobs.push_front(UploadResult {
            owner,
            id: receipt.clone(),
            outcome: None,
        });
        jobs.truncate(64);
    }
    let response = axum::Json(json!({"receipt":receipt}));
    tokio::spawn(async move {
        let outcome = finish.await.map(|v| json!({"duplicates":v["duplicates"],"added":v["added"],"previously_deleted":v["previously_deleted"]}));
        if let Ok(mut jobs) = results.lock()
            && let Some(job) = jobs.iter_mut().find(|j| j.id == receipt)
        {
            job.outcome = Some(outcome);
        }
    });
    Ok((StatusCode::ACCEPTED, response).into_response())
}
