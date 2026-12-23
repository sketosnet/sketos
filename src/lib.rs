//! Sketos Core and the independent resource-store experiment.
pub mod appearance;
pub mod core;
pub mod diagnostics;
mod files;
mod recovery;
mod store;
pub mod system_accounts;
pub mod workspace;

pub use recovery::{restore, verify};
pub use store::{Store, initialize};

use anyhow::{Result, ensure};

pub const MAX_ITEM: usize = 4 * 1024 * 1024;
pub const MAX_BYTES: usize = 16 * 1024 * 1024;
const MAX_REVISIONS: usize = 256;
const MAX_READERS: usize = 16;

fn check_id(id: &str) -> Result<()> {
    ensure!(
        (1..=64).contains(&id.len())
            && id.as_bytes()[0].is_ascii_alphanumeric()
            && id
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b" ._-".contains(&c)),
        "use a 1–64 character ID starting with a letter or digit and containing only ASCII letters, digits, spaces, ., _ or -"
    );
    Ok(())
}

fn digest(value: &[u8]) -> Result<Vec<u8>> {
    Ok(orion::hash::digest(value)?.as_ref().to_vec())
}
