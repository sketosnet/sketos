//! Background reconciliation works independently of a browser session.
use super::{Host, file_api};
use hearth::workspace::{App, Workspace, large_files::Catalog};
use std::time::Duration;

pub(super) fn start(host: Host) -> anyhow::Result<()> {
    std::thread::Builder::new()
        .name("music-organizer".into())
        .spawn(move || {
            #[cfg(target_os = "linux")]
            let _ = rustix::process::nice(8);
            loop {
                let result = step(&host);
                let delay = match result {
                    Ok(true) => Duration::from_millis(150),
                    Ok(false) => Duration::from_secs(5),
                    Err(error) => {
                        hearth::diagnostics::write(
                            "media",
                            "WARN",
                            format_args!("Music originals maintenance deferred: {error:#}"),
                        );
                        Duration::from_secs(15)
                    }
                };
                std::thread::sleep(delay);
            }
        })?;
    Ok(())
}
fn step(host: &Host) -> anyhow::Result<bool> {
    let (catalog, admin) = {
        let Ok(s) = host.service.lock() else {
            return Ok(false);
        };
        if s.core.admin().is_empty()
            || s.file_busy
                .iter()
                .any(|key| key.starts_with("music-import") || key.starts_with("music-scan"))
        {
            return Ok(false);
        };
        if !Workspace::app_enabled(&s.core, App::Music).unwrap_or(false)
            || !Catalog::music_organizer_pending(&s.core)?
        {
            return Ok(false);
        };
        (Catalog::open(&s.core)?, s.core.admin().to_owned())
    };
    let state = catalog.music_organizer_status()?;
    if state["settings"]["daily"] != true
        && !matches!(state["job"]["state"].as_str(), Some("queued" | "running"))
        && state["recovering"] != true
    {
        return Ok(false);
    };
    let Ok(_lease) = file_api::lease(host, Some("music-organizer")) else {
        return Ok(false);
    };
    catalog.music_organizer_tick(&admin, || {
        host.service.lock().is_ok_and(|s| {
            s.core.admin() == admin
                && s.family_upload_allowed(&admin)
                && Workspace::app_enabled(&s.core, App::Music).unwrap_or(false)
        })
    })
}
