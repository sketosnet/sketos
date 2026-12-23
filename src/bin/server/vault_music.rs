// Operator opt-in only. No network route accepts import manifests.
use super::{Host, file_api};
use anyhow::{Context, Result, ensure};
use hearth::workspace::{App, Workspace, large_files::Catalog};
const KEY: &str = "music-import-vault";

pub(super) fn request(key: &str, marker: &str) -> Option<String> {
    if let Ok(value) = std::env::var(key) {
        return Some(value);
    }
    let _ = marker;
    #[cfg(all(debug_assertions, target_os = "linux"))]
    if std::env::var("HEARTH_DEV_ASSET_ROOT").as_deref()
        == Ok("/opt/hearth-development/web-current")
    {
        use std::os::unix::fs::MetadataExt;
        let path = std::path::Path::new("/opt/hearth-development/servers").join(marker);
        let meta = path.symlink_metadata().ok()?;
        if meta.is_file()
            && meta.len() <= 65
            && meta.uid() == path.parent()?.metadata().ok()?.uid()
            && meta.mode() & 0o022 == 0
        {
            return Some(std::fs::read_to_string(path).ok()?.trim().to_owned());
        }
    }
    None
}
pub(super) fn start(host: Host) -> Result<()> {
    if let Some(digest) = request("HEARTH_VAULT_AUDIOBOOKS_SHA256", "vault-audiobooks.sha256") {
        let server = host.clone();
        std::thread::Builder::new()
            .name("vault-audiobooks".into())
            .spawn(move || {
                if let Err(error) = run_audiobooks(&server, &digest) {
                    hearth::diagnostics::write(
                        "media",
                        "WARN",
                        format_args!("Vault Audiobooks import stopped: {error:#}"),
                    );
                }
            })?;
    }
    if let Some(digest) = request("HEARTH_VAULT_MUSIC_SHA256", "vault-music.sha256") {
        std::thread::Builder::new()
            .name(KEY.into())
            .spawn(move || {
                loop {
                    match run(&host, &digest) {
                        Ok(()) => break,
                        Err(err) => {
                            hearth::diagnostics::write(
                                "media",
                                "WARN",
                                format_args!("Vault music import will retry: {err:#}"),
                            );
                            std::thread::sleep(std::time::Duration::from_secs(30));
                        }
                    }
                }
            })?;
    }
    Ok(())
}
fn run(host: &Host, digest: &str) -> Result<()> {
    let _lease = file_api::lease(host, Some(KEY)).map_err(|_| anyhow::anyhow!("Storage busy"))?;
    let lock = || host.service.lock().ok().context("Service unavailable");
    let (catalog, admin, epoch) = {
        let s = lock()?;
        let admin = s.core.admin().to_owned();
        ensure!(s.family_upload_allowed(&admin), "Shared Music unavailable");
        (Catalog::open(&s.core)?, admin, s.file_epoch)
    };
    let result = catalog.import_vault_music(
        &admin,
        digest,
        |done, total| {
            let mut s = lock()?;
            ensure!(
                s.file_epoch == epoch
                    && !s.cancel_work.contains(KEY)
                    && s.family_upload_allowed(&admin),
                "Import stopped"
            );
            if s.vault_progress.is_none() {
                let mut w = Workspace::open_filesystem(&s.core)?;
                let mut changed = false;
                for app in [App::Files, App::Music] {
                    changed |= w.enabled.insert(app);
                    changed |= w.disabled.remove(&app);
                }
                if changed {
                    w.save_app_states(&s.core)?;
                }
                w.family_root(&s.core, &admin)?;
            }
            s.vault_progress = Some((done, total));
            Ok(())
        },
        || lock().is_ok_and(|s| s.cancel_work.contains(KEY)),
    );
    if result.is_err() {
        let cancelled = lock()?.cancel_work.contains(KEY);
        let _ = catalog.record_job(
            "Vault Music import",
            if cancelled { "stopped" } else { "error" },
        );
    }
    result
}

fn run_audiobooks(host: &Host, digest: &str) -> Result<()> {
    let _lease = file_api::lease(host, Some("audiobooks-import-vault"))
        .map_err(|_| anyhow::anyhow!("Storage busy"))?;
    let lock = || host.service.lock().ok().context("Service unavailable");
    let (catalog, admin, epoch) = {
        let s = lock()?;
        let admin = s.core.admin().to_owned();
        ensure!(
            s.core.active(&admin)
                && s.core.space_applies("Family", App::Audiobooks)
                && hearth::workspace::family::allowed(&s.core, &admin),
            "Shared Audiobooks unavailable"
        );
        (Catalog::open(&s.core)?, admin, s.file_epoch)
    };
    let result = catalog.import_vault_audiobooks(&admin, digest, |done, total| {
        let mut s = lock()?;
        ensure!(
            s.file_epoch == epoch
                && s.core.active(&admin)
                && s.core.space_applies("Family", App::Audiobooks)
                && hearth::workspace::family::allowed(&s.core, &admin),
            "Audiobook import stopped"
        );
        if !Workspace::app_enabled(&s.core, App::Audiobooks)? {
            let mut w = Workspace::open(&s.core)?;
            w.enabled.insert(App::Audiobooks);
            w.disabled.remove(&App::Audiobooks);
            w.save(&s.core)?;
        }
        s.audiobook_import = Some((done, total));
        Ok(())
    });
    if result.is_err() {
        let _ = catalog.record_job("Vault Audiobooks import", "error");
    }
    result
}
