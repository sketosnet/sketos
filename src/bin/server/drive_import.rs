//! Resumable attached-drive media imports use the normal local-operator boundary.
use super::{Host, file_api, service::Service};
use anyhow::{Context, Result, ensure};
use hearth::workspace::{App, Workspace, family, large_files::Catalog};
use std::{thread, time::Duration};

pub(super) fn permissions(service: &Service, owner: &str) -> [bool; 3] {
    let enabled = |app| Workspace::app_enabled(&service.core, app).unwrap_or(false);
    [
        service.photo_jobs_allowed(Some(owner)),
        enabled(App::Files) && enabled(App::Music) && service.family_upload_allowed(owner),
        enabled(App::Audiobooks)
            && service.core.app_allowed(owner, App::Audiobooks)
            && service.core.space_applies("Family", App::Audiobooks)
            && family::allowed(&service.core, owner),
    ]
}

pub(super) fn start(host: Host) -> Result<()> {
    thread::Builder::new()
        .name("attached-drive-import".into())
        .spawn(move || {
            #[cfg(target_os = "linux")]
            let _ = rustix::process::nice(8);
            loop {
                match run_next(&host) {
                    Ok(true) => thread::sleep(Duration::from_millis(300)),
                    Ok(false) | Err(_) => thread::sleep(Duration::from_secs(5)),
                }
            }
        })?;
    Ok(())
}
fn run_next(host: &Host) -> Result<bool> {
    let lock = || host.service.lock().ok().context("Service unavailable");
    let (catalog, job, epoch, enabled) = {
        let s = lock()?;
        if s.core.admin().is_empty() {
            return Ok(false);
        }
        let catalog = Catalog::open(&s.core)?;
        let Some(job) = catalog.next_drive_import()? else {
            return Ok(false);
        };
        if s.core.admin() != job.owner || !s.core.active(&job.owner) {
            drop(s);
            catalog.drive_import_state(&job.id, "paused", "Administrator changed")?;
            return Ok(true);
        }
        let enabled = permissions(&s, &job.owner);
        (catalog, job, s.file_epoch, enabled)
    };
    let Ok(_lease) = file_api::lease(host, Some("drive-import")) else {
        return Ok(false);
    };
    let check = || -> Result<()> {
        let s = lock()?;
        ensure!(
            s.file_epoch == epoch && s.core.admin() == job.owner && s.core.active(&job.owner),
            "Import storage or administrator changed"
        );
        let current = permissions(&s, &job.owner);
        ensure!(
            enabled
                .iter()
                .zip(current)
                .all(|(before, after)| !*before || after),
            "Destination access changed"
        );
        Ok(())
    };
    let queue = |folder: &str| -> Result<String> {
        // Wait for the catalog writer before entering the service mutex.
        loop {
            let permit = hearth::workspace::write_queue::reserve(&catalog.database_path());
            match host.service.try_lock() {
                Ok(mut s) => {
                    ensure!(
                        s.file_epoch == epoch && s.photo_jobs_allowed(Some(&job.owner)),
                        "Photos storage or access changed"
                    );
                    let photos = s.photos_catalog()?;
                    let result = photos.enqueue_photo("scan", folder, &job.owner)?;
                    s.photo_pending = true;
                    if s.photo_scan["active"] != true {
                        s.photo_scan = photos.photo_status("scan")?;
                    }
                    return Ok(result["id"]
                        .as_str()
                        .context("Missing queued scan ID")?
                        .to_owned());
                }
                Err(std::sync::TryLockError::WouldBlock) => {
                    drop(permit);
                    thread::sleep(Duration::from_millis(20));
                }
                Err(_) => anyhow::bail!("Service unavailable"),
            }
        }
    };
    let result = catalog.run_drive_import(&job, enabled, check, queue);
    if let Err(error) = result {
        if catalog.drive_import_active(&job.id)? {
            catalog.drive_import_state(&job.id, "paused", &format!("{error:#}"))?;
            hearth::diagnostics::write(
                "media",
                "WARN",
                format_args!("Attached drive import paused: {error:#}"),
            );
        }
    } else {
        hearth::diagnostics::write(
            "media",
            "INFO",
            format_args!("Attached drive import pass finished: {}", job.id),
        );
    }
    Ok(true)
}
