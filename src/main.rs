use anyhow::Result;
use clap::{Parser, Subcommand};
use hearth::Store;
use std::path::PathBuf;

#[derive(Parser)]
#[command(about = "Sketos local trial for synthetic data. No network service.")]
struct Args {
    /// A local SQLite file. Only init creates it.
    #[arg(long)]
    store: PathBuf,
    /// A local credential file. Init creates a fresh owner credential here.
    #[arg(long)]
    key: PathBuf,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Create a private store and owner key at unused paths.
    Init { owner: String },
    /// Enroll a new reader or reactivate a suspended reader with a fresh key.
    Enroll { reader: String, new_key: PathBuf },
    /// Save a file as a revision. Use --expect 0 for a new resource.
    Save {
        id: String,
        input: PathBuf,
        #[arg(long)]
        expect: u32,
        /// Unique request ID. Reuse it only to retry the identical save.
        #[arg(long)]
        op: String,
    },
    /// List the IDs and current revisions visible to this member.
    List,
    /// Write to a new file. Only the owner may request historical bytes.
    Export {
        id: String,
        output: PathBuf,
        #[arg(long)]
        revision: Option<u32>,
    },
    /// Allow a reader to read the current version and future changes.
    Share { id: String, reader: String },
    /// Remove live or suspended access for one reader and one item.
    Revoke { id: String, reader: String },
    /// List current and suspended grants as the owner.
    Shares,
    /// Write an encrypted snapshot and a new, separate recovery key.
    Backup {
        archive: PathBuf,
        recovery_key: PathBuf,
    },
}

fn main() -> Result<()> {
    let args = Args::parse();
    if let Command::Init { owner } = &args.command {
        hearth::initialize(&args.store, &args.key, owner)?;
        println!("Created a local store for {owner}.");
        return Ok(());
    }
    let mut store = Store::connect(&args.store, &args.key)?;
    match args.command {
        Command::Init { .. } => unreachable!(),
        Command::Enroll { reader, new_key } => {
            store.enroll(&reader, &new_key)?;
            println!("Enrolled {reader}. Existing suspended shares stay inactive.");
        }
        Command::Save {
            id,
            input,
            expect,
            op,
        } => {
            let number = store.save(&id, &input, expect, &op)?;
            println!("{id} revision {number}");
        }
        Command::List => {
            for (id, number) in store.list()? {
                println!("{id}\t{number}");
            }
        }
        Command::Export {
            id,
            output,
            revision,
        } => store.export(&id, revision, &output)?,
        Command::Share { id, reader } => store.access(&id, &reader, true)?,
        Command::Revoke { id, reader } => store.access(&id, &reader, false)?,
        Command::Shares => {
            for (id, reader, active) in store.shares()? {
                let state = if active { "active" } else { "suspended" };
                println!("{id}\t{reader}\t{state}");
            }
        }
        Command::Backup {
            archive,
            recovery_key,
        } => {
            store.backup(&archive, &recovery_key)?;
            println!("Verified the snapshot. Keep its recovery key separate from the archive.");
        }
    }
    Ok(())
}
