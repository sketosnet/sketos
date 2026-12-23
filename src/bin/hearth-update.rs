//! Opt-in source updates for a trusted developer account. No network daemon.
use anyhow::{Context, Result, ensure};
use clap::{Parser, ValueEnum};
use serde::{Deserialize, Serialize};
use std::{
    env,
    fs::{self, File},
    path::{Path, PathBuf},
    process::Command,
};
use tempfile::tempdir_in;

const HTTPS: &str = "https://github.com/sketosnet/sketos.git";
const SSH: &str = "git@github.com:sketosnet/sketos.git";
const BINS: [&str; 4] = ["hearth", "hearth-recover", "hearth-update", "hearth-server"];

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, ValueEnum)]
enum Channel {
    #[default]
    Main,
    Preview,
}
impl Channel {
    fn branch(self) -> &'static str {
        match self {
            Self::Main => "main",
            Self::Preview => "feat/recoverable-core",
        }
    }
}

#[derive(Parser)]
#[command(
    about = "Install or update the local Sketos development tools from trusted GitHub source."
)]
struct Args {
    /// Fetch the target and report its commit without building or activating.
    #[arg(long, conflicts_with = "rollback")]
    check: bool,
    /// Re-select the previous verified tools offline. Never modifies a database.
    #[arg(long, conflicts_with_all=["channel","ssh"])]
    rollback: bool,
    /// Defaults to main on first use, then remembers the active channel.
    #[arg(long, value_enum)]
    channel: Option<Channel>,
    /// Use GitHub SSH instead of HTTPS. Remembered after activation.
    #[arg(long)]
    ssh: bool,
}

#[derive(Serialize, Deserialize)]
struct Release {
    #[serde(default)]
    core_format: Option<String>,
    commit: String,
    channel: Channel,
    ssh: bool,
    previous: Option<String>,
    hashes: Vec<Vec<u8>>,
}

fn run(command: &mut Command) -> Result<()> {
    let status = command
        .status()
        .with_context(|| format!("could not start {:?}", command.get_program()))?;
    ensure!(
        status.success(),
        "{:?} failed ({status})",
        command.get_program()
    );
    Ok(())
}

fn inspect(dir: &Path) -> Result<Vec<Vec<u8>>> {
    let mut hashes = Vec::new();
    for name in BINS {
        let path = dir.join(name);
        ensure!(
            path.symlink_metadata()?.is_file(),
            "missing regular binary {name}"
        );
        hashes.push(
            orion::hash::digest_from_reader(File::open(path)?)?
                .as_ref()
                .to_vec(),
        );
    }
    Ok(hashes)
}

fn smoke(dir: &Path, release: &Release) -> Result<()> {
    ensure!(
        inspect(dir)? == release.hashes,
        "release file digest mismatch"
    );
    for bin in BINS {
        run(Command::new(dir.join(bin))
            .arg("--help")
            .stdout(std::process::Stdio::null()))?;
    }
    Ok(())
}

// Only accept release names issued by this installer, never arbitrary paths.
fn release_dir(root: &Path, name: &str) -> Result<PathBuf> {
    ensure!(
        name.starts_with("build-") && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'),
        "invalid release name"
    );
    let path = root.join(name);
    ensure!(
        path.symlink_metadata()?.is_dir(),
        "invalid release directory"
    );
    Ok(path)
}

fn load(root: &Path, name: &str) -> Result<Release> {
    let dir = release_dir(root, name)?;
    Ok(serde_json::from_slice(&fs::read(
        dir.join("release.json"),
    )?)?)
}

#[cfg(unix)]
fn select(root: &Path, name: &str) -> Result<()> {
    let dir = release_dir(root, name)?;
    let candidate = load(root, name)?;
    ensure!(
        candidate.core_format.as_deref() == Some(hearth::core::FORMAT),
        "previous build cannot open this Core format"
    );
    smoke(&dir, &candidate)?;
    // Both paths are on the same filesystem. One rename selects the full set.
    let staged = tempdir_in(root)?;
    let link = staged.path().join("next");
    std::os::unix::fs::symlink(name, &link)?;
    fs::rename(link, root.join("current"))?;
    File::open(root)?.sync_all()?;
    println!(
        "Active {} ({})",
        candidate.commit,
        candidate.channel.branch()
    );
    Ok(())
}

#[cfg(not(unix))]
fn select(_root: &Path, _name: &str) -> Result<()> {
    anyhow::bail!("the source updater currently requires a Unix host")
}

fn update(root: &Path, args: Args, https: &str) -> Result<()> {
    ensure!(
        cfg!(unix),
        "the source updater currently requires a Unix host"
    );
    fs::create_dir_all(root)?;
    ensure!(
        root.symlink_metadata()?.is_dir(),
        "use a private local installation directory"
    );
    let lock = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(root.join("update.lock"))?;
    lock.try_lock()
        .context("another update is running or locking is unavailable")?;
    let current = match fs::read_link(root.join("current")) {
        Ok(path) => Some(
            path.into_os_string()
                .into_string()
                .map_err(|_| anyhow::anyhow!("invalid current link"))?,
        ),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => None,
        Err(err) => return Err(err).context("expected current to be a managed link"),
    };
    let active = current
        .as_deref()
        .map(|name| load(root, name))
        .transpose()?;
    if args.rollback {
        let previous = active
            .and_then(|r| r.previous)
            .context("no previous build")?;
        return select(root, &previous);
    }

    let channel = args
        .channel
        .or_else(|| active.as_ref().map(|a| a.channel))
        .unwrap_or_default();
    let ssh = args.ssh || active.as_ref().is_some_and(|a| a.ssh);
    let src = tempdir_in(root)?;
    let repo = if ssh { SSH } else { https };
    run(Command::new("git")
        .args([
            "clone",
            "--quiet",
            "--no-checkout",
            "--single-branch",
            "--branch",
            channel.branch(),
            repo,
        ])
        .arg(src.path()))?;
    let git = || {
        let mut cmd = Command::new("git");
        cmd.current_dir(src.path());
        cmd
    };
    let branch_ref = format!("refs/heads/{}^{{commit}}", channel.branch());
    let target = git()
        .args(["rev-parse", "--verify", &branch_ref])
        .output()?;
    ensure!(target.status.success(), "no commit for selected branch");
    let commit = String::from_utf8(target.stdout)?.trim().to_owned();
    ensure!(
        commit.len() == 40 && commit.bytes().all(|c| c.is_ascii_hexdigit()),
        "invalid GitHub commit"
    );
    println!("Target {commit} ({})", channel.branch());
    if let Some(old) = &active {
        println!("Installed {} ({})", old.commit, old.channel.branch());
        ensure!(
            old.commit.len() == 40 && old.commit.bytes().all(|c| c.is_ascii_hexdigit()),
            "invalid installed commit"
        );
        run(git().args(["merge-base", "--is-ancestor", &old.commit, &commit]))
            .context("refusing non-fast-forward update")?;
        if old.commit == commit
            && old.channel == channel
            && old.ssh == ssh
            && old.core_format.as_deref() == Some(hearth::core::FORMAT)
        {
            smoke(&root.join("current"), old)?;
            println!("Already up to date.");
            return Ok(());
        }
    }
    if args.check {
        return Ok(());
    }
    run(git().args(["checkout", "--quiet", "--detach", &commit]))?;
    let format = fs::read_to_string(src.path().join("src/core-format.txt"))
        .context("selected branch has no Core storage contract")?;
    ensure!(
        format.trim() == hearth::core::FORMAT,
        "Core format changed: review migration before updating"
    );
    let schema = fs::read(src.path().join("src/schema.sql"))
        .context("selected branch has no Sketos trial schema yet")?;
    ensure!(
        schema == include_bytes!("../schema.sql"),
        "schema changed: review migration before updating"
    );
    let target = root.join("target");
    // A removed binary must not be filled in from the previous build cache.
    // Cargo will restore unchanged outputs from its internal build artifacts.
    for name in BINS {
        match fs::remove_file(target.join("release").join(name)) {
            Ok(()) => (),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Err(e) => return Err(e.into()),
        }
    }
    for verb in ["test", "build"] {
        let mut cmd = Command::new("cargo");
        cmd.current_dir(src.path())
            .args([verb, "--release", "--locked", "--target-dir"])
            .arg(&target);
        if verb == "build" {
            cmd.arg("--bins");
        }
        cmd.env_remove("GITHUB_TOKEN").env_remove("GH_TOKEN");
        run(&mut cmd)?;
    }
    let next = tempfile::Builder::new().prefix("build-").tempdir_in(root)?;
    for name in BINS {
        let dest = next.path().join(name);
        fs::copy(target.join("release").join(name), &dest)?;
        File::open(dest)?.sync_all()?;
    }
    let release = Release {
        commit,
        channel,
        ssh,
        core_format: Some(hearth::core::FORMAT.to_owned()),
        // The retired library preview cannot administer a standalone Core store.
        previous: current.filter(|_| {
            active.as_ref().and_then(|a| a.core_format.as_deref()) == Some(hearth::core::FORMAT)
        }),
        hashes: inspect(next.path())?,
    };
    let manifest = next.path().join("release.json");
    fs::write(&manifest, serde_json::to_vec_pretty(&release)?)?;
    File::open(manifest)?.sync_all()?;
    File::open(next.path())?.sync_all()?;
    let path = next.keep();
    let name = path
        .file_name()
        .and_then(|v| v.to_str())
        .context("invalid build directory")?;
    select(root, name)
}

fn main() -> Result<()> {
    let args = Args::parse();
    let root = env::var_os("HEARTH_UPDATE_ROOT")
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share/hearth-test")))
        .context("set HOME or HEARTH_UPDATE_ROOT")?;
    ensure!(root.is_absolute(), "use an absolute installation path");
    update(&root, args, HTTPS)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn release_switch_is_reversible_and_failures_keep_the_current_build() -> Result<()> {
        // Use a private, disposable Git history with tiny Rust programs.
        // Never contact GitHub or recursively run Sketos's own test suite.
        let fixture = tempdir()?;
        let repo = fixture.path().join("source");
        let root = fixture.path().join("installation");
        fs::create_dir_all(repo.join("src/bin"))?;
        let git = |args: &[&str]| {
            run(Command::new("git")
                .current_dir(&repo)
                .args([
                    "-c",
                    "user.name=Test",
                    "-c",
                    "user.email=test@example.invalid",
                    "-c",
                    "commit.gpgsign=false",
                ])
                .args(args))
        };
        let commit = || -> Result<()> {
            git(&["add", "."])?;
            git(&["commit", "-q", "-m", "test build"])
        };
        git(&["init", "-q"])?;
        git(&["symbolic-ref", "HEAD", "refs/heads/main"])?;
        fs::write(
            repo.join("Cargo.toml"),
            "[package]\nname='fixture'\nversion='0.1.0'\nedition='2024'\n",
        )?;
        let format = repo.join("src/core-format.txt");
        fs::write(&format, hearth::core::FORMAT)?;
        let schema = repo.join("src/schema.sql");
        fs::write(&schema, include_bytes!("../schema.sql"))?;
        for bin in BINS {
            fs::write(repo.join(format!("src/bin/{bin}.rs")), "fn main() {}")?;
        }
        run(Command::new("cargo")
            .current_dir(&repo)
            .args(["generate-lockfile", "--offline"]))?;
        commit()?;
        let run_update = |args: &[&str]| {
            update(
                &root,
                Args::parse_from(std::iter::once("hearth-update").chain(args.iter().copied())),
                repo.to_str().unwrap(),
            )
        };
        let active = || fs::read_link(root.join("current"));
        run_update(&["--check"])?;
        assert!(active().is_err());
        run_update(&[])?;
        let first = active()?;
        run_update(&[])?;
        assert_eq!(active()?, first);

        let bin = repo.join("src/bin/hearth.rs");
        fs::write(&bin, "fn main() { println!(\"second\"); }")?;
        commit()?;
        run_update(&["--check"])?;
        assert_eq!(active()?, first);
        run_update(&[])?;
        let second = active()?;
        assert_ne!(first, second);
        let actual = Command::new(root.join("current/hearth")).output()?;
        assert_eq!(actual.stdout, b"second\n");

        fs::write(&bin, "fn main() { std::process::exit(8); }")?;
        commit()?;
        assert!(run_update(&[]).is_err());
        assert_eq!(active()?, second);
        fs::write(&schema, "different schema")?;
        commit()?;
        let err = run_update(&[]).unwrap_err();
        assert!(err.to_string().contains("schema changed"));
        assert_eq!(active()?, second);
        fs::write(&format, "future-core")?;
        commit()?;
        let err = run_update(&[]).unwrap_err();
        assert!(err.to_string().contains("Core format changed"));
        assert_eq!(active()?, second);
        git(&["branch", "old", "HEAD~4"])?;
        git(&["branch", "-m", "main", "future"])?;
        git(&["branch", "-m", "old", "main"])?;
        assert!(
            run_update(&["--check"])
                .unwrap_err()
                .to_string()
                .contains("non-fast-forward")
        );
        assert_eq!(active()?, second);
        fs::rename(&repo, fixture.path().join("offline"))?;
        run_update(&["--rollback"])?;
        assert_eq!(active()?, first);
        Ok(())
    }
}
