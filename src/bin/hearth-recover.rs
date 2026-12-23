use anyhow::Result;
use clap::{Parser, Subcommand};
use std::path::PathBuf;

#[derive(Parser)]
#[command(about = "Verify or restore Sketos Core and resource trial archives offline.")]
struct Args {
    #[command(subcommand)]
    command: Command,
}
#[derive(Subcommand)]
enum Command {
    /// Authenticate Core and every workspace resource.
    VerifyBundle {
        archive: PathBuf,
        recovery_key: PathBuf,
    },
    /// Write an authenticated replica to a new file. Never copy the recovery key.
    Replicate {
        archive: PathBuf,
        recovery_key: PathBuf,
        destination: PathBuf,
    },
    /// Restore settings and app content, with apps disabled and grants removed.
    RestoreBundle {
        archive: PathBuf,
        recovery_key: PathBuf,
        directory: PathBuf,
    },
    /// Authenticate the Core settings, users and Spaces in an encrypted backup.
    VerifyCore {
        archive: PathBuf,
        recovery_key: PathBuf,
    },
    /// Restore Core into a fresh directory. Claim a new password at first start.
    RestoreCore {
        archive: PathBuf,
        recovery_key: PathBuf,
        directory: PathBuf,
    },
    /// Authenticate the snapshot and check every retained revision.
    Verify {
        archive: PathBuf,
        recovery_key: PathBuf,
    },
    /// Create a new store and owner key. All readers and grants stay suspended.
    Restore {
        archive: PathBuf,
        recovery_key: PathBuf,
        new_store: PathBuf,
        new_owner_key: PathBuf,
    },
}
fn main() -> Result<()> {
    match Args::parse().command {
        Command::VerifyBundle {
            archive,
            recovery_key,
        } => {
            let count = hearth::core::verify_bundle(&archive, &recovery_key)?;
            println!("Verified household with {count} resources.");
        }
        Command::Replicate {
            archive,
            recovery_key,
            destination,
        } => {
            let count = hearth::core::replicate(&archive, &recovery_key, &destination)?;
            println!("Verified replica with {count} resources. Keep the recovery key separately.");
        }
        Command::RestoreBundle {
            archive,
            recovery_key,
            directory,
        } => {
            let count = hearth::core::restore_bundle(&archive, &recovery_key, &directory)?;
            println!(
                "Restored {count} resources. Re-enroll the administrator, reset member credentials and enable the apps you need."
            );
        }
        Command::VerifyCore {
            archive,
            recovery_key,
        } => {
            hearth::core::verify_backup(&archive, &recovery_key)?;
            println!("Verified Sketos Core settings and identities.");
        }
        Command::RestoreCore {
            archive,
            recovery_key,
            directory,
        } => {
            hearth::core::restore(&archive, &recovery_key, &directory)?;
            println!(
                "Restored Core in a new directory. Start it without --init to re-enroll the administrator and review suspended members."
            );
        }
        Command::Verify {
            archive,
            recovery_key,
        } => {
            let count = hearth::verify(&archive, &recovery_key)?;
            println!("Verified {count} revisions.");
        }
        Command::Restore {
            archive,
            recovery_key,
            new_store,
            new_owner_key,
        } => {
            hearth::restore(&archive, &recovery_key, &new_store, &new_owner_key)?;
            println!("Restored. Review suspended shares and re-enroll each reader separately.");
        }
    }
    Ok(())
}
