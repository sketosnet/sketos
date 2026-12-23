//! A single local job. No catch-up storms, unbounded copies or automatic deletion.
use hearth::core::Core;
use serde_json::{Value, json};

const DAY: u64 = 86_400_000;
const RETRY: u64 = 3_600_000;
const MAX_COPIES: usize = 7;

#[derive(Default)]
pub(super) struct Scheduler {
    retry_at: u64,
    error: Option<&'static str>,
}

impl Scheduler {
    pub fn status(&self, core: &Core) -> Value {
        json!({"error":self.error,"retryAt":self.retry_at,"limit":MAX_COPIES,"enabled":core.daily()})
    }
    pub fn tick(&mut self, core: &mut Core, now: u64) {
        if !core.daily() {
            *self = Self::default();
            return;
        }
        if now < self.retry_at {
            return;
        }
        self.retry_at = now.saturating_add(RETRY);
        self.error = match Self::run(core, now) {
            Ok(()) => {
                self.retry_at = 0;
                None
            }
            Err(msg) => Some(msg),
        };
    }
    fn run(core: &mut Core, now: u64) -> Result<(), &'static str> {
        let existing = core
            .bundles()
            .map_err(|_| "Check the household backup and key folders.")?;
        if existing.first().is_some_and(|&last| last > now) {
            return Err("Check the server clock and backup dates.");
        }
        if existing.first().is_some_and(|&last| now - last < DAY) {
            return Ok(());
        }
        if existing.len() >= MAX_COPIES {
            return Err(
                "Seven or more household copies are present. Verify independent copies and review local storage. Nothing was deleted.",
            );
        }
        if !core.backup_space_available() {
            return Err("Free space is low or unavailable. No scheduled copy was attempted.");
        }
        hearth::diagnostics::write(
            "storage",
            "INFO",
            format_args!("Scheduled household backup started"),
        );
        core.bundle().map_err(|_| {
            hearth::diagnostics::write(
                "storage",
                "WARN",
                format_args!("Scheduled household backup failed"),
            );
            "Could not confirm a new household copy. Check storage, workspace and existing copies."
        })?;
        hearth::diagnostics::write(
            "storage",
            "INFO",
            format_args!("Scheduled household backup complete"),
        );
        Ok(())
    }
}

#[test]
fn failures_back_off_and_never_prune() -> anyhow::Result<()> {
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path().join("store");
    Core::initialize(&dir)?;
    let mut c = Core::open(&dir)?;
    c.claim("Trial", "alex", &hearth::core::token()?)?;
    let mut job = Scheduler::default();
    job.tick(&mut c, DAY);
    assert!(c.bundles()?.is_empty());
    c.set_daily(true)?;
    let folder = dir.join("backups");
    let offline = tmp.path().join("offline");
    std::fs::rename(&folder, &offline)?;
    job.tick(&mut c, DAY);
    assert!(job.error.is_some());
    std::fs::rename(&offline, &folder)?;
    for id in 1..=MAX_COPIES {
        std::fs::write(folder.join(format!("{id}.bundle")), b"fixture")?;
    }
    let original_error = job.error;
    job.tick(&mut c, DAY + 1);
    assert_eq!(job.error, original_error);
    job.tick(&mut c, DAY + RETRY);
    assert!(job.error.is_some_and(|s| s.contains("Seven")));
    assert_eq!(c.bundles()?.len(), MAX_COPIES);
    c.set_daily(false)?;
    job.tick(&mut c, DAY + RETRY + 1);
    assert!(job.error.is_none() && job.retry_at == 0);
    Ok(())
}
