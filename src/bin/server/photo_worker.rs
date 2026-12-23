//! One low-priority pass, outside the service lock. Existing cache files are
//! checkpoints, so a restart only needs another inventory.
use super::{Host, file_api};
use anyhow::{Context, Result};
use hearth::workspace::{App, Workspace};
use serde_json::json;
use std::{
    collections::HashMap,
    thread,
    time::{Duration, Instant},
};

pub(super) fn start(host: Host) -> Result<()> {
    thread::Builder::new()
        .name("photo-previews".into())
        .spawn(move || {
            #[cfg(target_os = "linux")]
            let _ = rustix::process::nice(12);
            let mut retry = HashMap::new();
            let mut delay = 3;
            let mut last = serde_json::Value::Null;
            loop {
                thread::sleep(Duration::from_secs(delay));
                delay = match pass(&host, &mut retry) {
                    Ok(seconds) => seconds,
                    Err(_) => {
                        if let Ok(mut s) = host.service.lock() {
                            s.photo_coverage = json!({"state":"unavailable"});
                        }
                        30
                    }
                };
                let current = host.service.lock().ok().map(|s| s.photo_coverage.clone()).unwrap_or_default();
                if current != last {
                    if current["total"].is_number() {
                        hearth::diagnostics::write("media", "INFO", format_args!("Photo derivatives: {} of {} thumbnails and {} of {} previews ready ({})", current["ready"][0], current["total"], current["ready"][1], current["total"], current["state"].as_str().unwrap_or("unknown")));
                    } else if current["state"] == "unavailable" {
                        hearth::diagnostics::write("media", "WARN", format_args!("Photo derivative inventory unavailable"));
                    }
                    last = current;
                }
            }
        })?;
    Ok(())
}

fn pass(host: &Host, retry: &mut HashMap<String, Instant>) -> Result<u64> {
    let lock = || host.service.lock().ok().context("service unavailable");
    let (catalog, epoch) = {
        let s = lock()?;
        if s.core.admin().is_empty() || !Workspace::app_enabled(&s.core, App::Photos)? {
            return Ok(5);
        }
        (s.photos_catalog()?, (s.file_epoch, s.photo_policy))
    };
    let start = Instant::now();
    let mut pass = catalog.coverage(retry)?;
    loop {
        let lease = {
            let mut s = lock()?;
            if (s.file_epoch, s.photo_policy) != epoch {
                return Ok(1);
            }
            // A scan/cleanup holds the shared-import lease until publication
            // finishes. Also yield between queued jobs so the next scan has
            // the disk to itself. Foreground previews use their own leases.
            let scanning = s.file_busy.contains("shared-import")
                || (s.photo_pending && s.photo_jobs_allowed(None));
            let paused = s.core.photo_background_paused();
            let refresh = if scanning || paused { 120 } else { 60 };
            if start.elapsed().as_secs() >= refresh {
                return Ok(1);
            }
            if paused || scanning {
                s.photo_coverage = pass.status(if paused { "paused" } else { "scan-priority" });
                None
            } else if !pass.pending() {
                s.photo_coverage = pass.status("idle");
                return Ok(30);
            } else if s.file_streams > 0
                || s.file_busy.iter().any(|k| k.starts_with("photos-preview-"))
            {
                s.photo_coverage = pass.status("browsing");
                None
            } else {
                s.photo_coverage = pass.status("running");
                drop(s);
                file_api::lease(host, Some("photo-background")).ok()
            }
        };
        if let Some(guard) = lease {
            if !pass.room()? {
                lock()?.photo_coverage = pass.status("low-space");
                return Ok(60);
            }
            pass.generate(retry);
            drop(guard);
            thread::sleep(Duration::from_millis(75));
        } else {
            thread::sleep(Duration::from_millis(600));
        }
    }
}
