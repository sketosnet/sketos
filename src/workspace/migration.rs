//! Storage relocation bookkeeping. File movement is delegated to the OS.
use super::*;
use std::{io::ErrorKind, process::Command};

const PENDING: &str = "storage-move.json";
pub(super) fn ensure_idle(root: &Path) -> Result<()> {
    ensure!(
        !root.join(PENDING).try_exists()?,
        "a storage move is pending; reopen the workspace to resume it"
    );
    Ok(())
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Move {
    instance: String,
    id: String,
    from: Plan,
    to: Plan,
    files: BTreeSet<(App, String)>,
    #[serde(default)]
    catalog: Vec<large_files::Relocation>,
}
fn database(root: &Path, plan: &Plan) -> Result<PathBuf> {
    Ok(meta_path(root, &plan.meta, true)?.join(DATABASE))
}
fn check_database(path: &Path, instance: &str) -> Result<()> {
    let db = connection(path, false)?;
    let owner: String =
        db.query_row("SELECT value FROM settings WHERE key='instance'", [], |r| {
            r.get(0)
        })?;
    ensure!(owner == instance, "Library belongs to another server");
    Ok(())
}
fn jobs(root: &Path, movement: &Move) -> Result<BTreeMap<PathBuf, BTreeSet<PathBuf>>> {
    let mut jobs: BTreeMap<PathBuf, BTreeSet<PathBuf>> = BTreeMap::new();
    for (app, name) in &movement.files {
        ensure!(
            name.len() <= 80 && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.'),
            "invalid body filename"
        );
        let source = fs::canonicalize(app_folder(root, &movement.from, *app, false)?)?.join(name);
        let target = fs::canonicalize(app_folder(root, &movement.to, *app, true)?)?.join(name);
        jobs.entry(source).or_default().insert(target);
    }
    Ok(jobs)
}
fn check_original(path: &Path) -> Result<()> {
    let name = path
        .file_name()
        .and_then(|v| v.to_str())
        .context("invalid original filename")?;
    let expected = name.split_once('.').context("invalid original filename")?.0;
    let actual: String = crate::digest(&files::read(path, crate::MAX_ITEM)?)?
        .iter()
        .map(|v| format!("{v:02x}"))
        .collect();
    ensure!(
        actual == expected,
        "original file was changed outside Sketos"
    );
    Ok(())
}
// rename is the OS same-filesystem operation. The platform's mv utility handles
// cross-filesystem transfers, including its native attribute/copy semantics.
fn os_move(source: &Path, target: &Path) -> Result<()> {
    if source == target {
        return Ok(());
    }
    match fs::rename(source, target) {
        Ok(()) => {}
        Err(error) if error.kind() == ErrorKind::CrossesDevices => {
            let output = Command::new("/bin/mv")
                .args(["-f", "--"])
                .arg(source)
                .arg(target)
                .output()?;
            ensure!(
                output.status.success(),
                "OS move failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            );
        }
        Err(error) => return Err(error.into()),
    }
    ensure!(
        !source.try_exists()? && target.try_exists()?,
        "OS move did not finish"
    );
    files::sync_storage(&fs::File::open(target)?)?;
    files::sync_storage_directory(target.parent().context("missing destination parent")?)?;
    files::sync_storage_directory(source.parent().context("missing source parent")?)?;
    Ok(())
}
fn preflight(root: &Path, movement: &Move) -> Result<()> {
    let source = database(root, &movement.from)?;
    check_database(&source, &movement.instance)?;
    let target = database(root, &movement.to)?;
    if target.try_exists()? {
        check_database(&target, &movement.instance)?;
    }
    for entry in &movement.catalog {
        let source = projected_data(root, &movement.from).join(&entry.source);
        let target = projected_data(root, &movement.to).join(&entry.target);
        large_files::check_moving(&source, entry, false)?;
        if target.try_exists()? && source != target {
            large_files::check_moving(&target, entry, true)?;
        }
    }
    for (source, targets) in jobs(root, movement)? {
        check_original(&source)?;
        for target in targets {
            if target.try_exists()? {
                check_original(&target)?;
            }
        }
    }
    Ok(())
}
pub(super) fn start(
    root: &Path,
    instance: &str,
    from: &Plan,
    to: &Plan,
    items: &BTreeMap<String, Item>,
) -> Result<()> {
    ensure!(
        !root.join(PENDING).try_exists()?,
        "a storage move is already pending"
    );
    let mut originals = BTreeSet::new();
    for item in items.values() {
        for revision in &item.versions {
            let bytes = body_bytes(item.app, &revision.content)?;
            originals.insert((item.app, body_name(item.app, &revision.content, &bytes)?));
        }
    }
    let movement = Move {
        instance: instance.into(),
        id: core::token()?,
        from: from.clone(),
        to: to.clone(),
        files: originals,
        catalog: large_files::relocations(&connection(&database(root, from)?, false)?, from, to)?,
    };
    preflight(root, &movement)?;
    #[cfg(test)]
    files::fault(false)?;
    files::write(&root.join(PENDING), &serde_json::to_vec(&movement)?)?;
    recover(root, instance)
}
fn publish_pointer(root: &Path, location: &Option<Location>) -> Result<()> {
    if let Some(location) = location {
        let mut stage = NamedTempFile::new_in(root)?;
        stage.write_all(&serde_json::to_vec(location)?)?;
        stage.as_file().sync_all()?;
        stage.persist(root.join(POINTER))?;
    } else if root.join(POINTER).try_exists()? {
        fs::remove_file(root.join(POINTER))?;
    }
    core::sync_published(root)
}
pub(super) fn recover(root: &Path, instance: &str) -> Result<()> {
    let path = root.join(PENDING);
    if !path.try_exists()? {
        return cleanup::retry(root, instance);
    }
    let movement: Move = serde_json::from_slice(&files::read(&path, MAX_SNAPSHOT * 5)?)?;
    ensure!(
        movement.instance == instance && valid_token(&movement.id),
        "invalid storage move identity"
    );
    for entry in &movement.catalog {
        large_files::validate_relocation(entry)?;
    }
    let source_db = database(root, &movement.from)?;
    let target_db = database(root, &movement.to)?;
    if source_db.try_exists()? {
        check_database(&source_db, instance)?;
        let db = connection(&source_db, true)?;
        let plan: String =
            db.query_row("SELECT value FROM settings WHERE key='plan'", [], |r| {
                r.get(0)
            })?;
        let plan: Plan = serde_json::from_str(&plan)?;
        ensure!(
            plan == movement.from || plan == movement.to,
            "storage plan changed during a move"
        );
        let tx = crate::workspace::write_queue::transaction(&db)?;
        tx.execute(
            "INSERT OR REPLACE INTO settings VALUES('last_move',?1)",
            [&movement.id],
        )?;
        tx.commit()?;
    } else {
        check_database(&target_db, instance)?;
        let db = connection(&target_db, false)?;
        let tag: Option<String> = db
            .query_row(
                "SELECT value FROM settings WHERE key='last_move'",
                [],
                |r| r.get(0),
            )
            .optional()?;
        ensure!(
            tag.as_deref() == Some(&movement.id),
            "the moved Library could not be identified"
        );
    }
    let jobs = jobs(root, &movement)?;
    let live: BTreeSet<_> = jobs
        .values()
        .flat_map(|paths| paths.iter().cloned())
        .collect();
    for (source, targets) in &jobs {
        let available = if source.try_exists()? {
            source.clone()
        } else {
            targets
                .iter()
                .find(|target| check_original(target).is_ok())
                .context("moved original is missing")?
                .clone()
        };
        check_original(&available)?;
        let mut missing = Vec::new();
        for target in targets {
            if target.try_exists()? {
                ensure!(
                    target.symlink_metadata()?.is_file(),
                    "move destination was replaced"
                );
            }
            if check_original(target).is_err() {
                missing.push(target);
            }
        }
        let can_move = available == *source && !live.contains(source);
        for (index, target) in missing.iter().enumerate() {
            if can_move && index + 1 == missing.len() {
                os_move(source, target)?;
            } else {
                fs::copy(&available, target)?;
                files::sync_storage(&fs::File::open(target)?)?;
                files::sync_storage_directory(target.parent().unwrap())?;
            }
        }
        if can_move && source.try_exists()? {
            // All target copies already existed (e.g. from the earlier prototype).
            let target = targets.iter().next().context("missing move destination")?;
            os_move(source, target)?;
        }
        for target in targets {
            check_original(target)?;
        }
        #[cfg(test)]
        if FAIL_MOVE_FILE.with(|flag| flag.replace(false)) {
            anyhow::bail!("simulated interrupted storage move");
        }
    }
    for entry in &movement.catalog {
        let source = projected_data(root, &movement.from).join(&entry.source);
        let target = projected_data(root, &movement.to).join(&entry.target);
        if source == target {
            continue;
        }
        if source.try_exists()? {
            large_files::check_moving(&source, entry, false)?;
            if target.try_exists()? {
                large_files::check_moving(&target, entry, true)?;
            }
            let parent = target.parent().context("Missing destination parent")?;
            fs::create_dir_all(parent)?;
            // Refuse symlink traversal before delegating movement to the OS.
            large_files::check_directory(parent)?;
            os_move(&source, &target)?;
        } else {
            large_files::check_moving(&target, entry, true)?;
        }
    }
    if source_db != target_db && source_db.try_exists()? {
        if target_db.try_exists()? {
            ensure!(
                target_db.symlink_metadata()?.is_file(),
                "Library move destination was replaced"
            );
        }
        // Move only a self-contained database. Failure to acquire the
        // checkpoint/rollback journal leaves the source and recovery record intact.
        seal_database(&connection(&source_db, true)?)?;
        if target_db.try_exists()? {
            seal_database(&connection(&target_db, true)?)?;
        }
        os_move(&source_db, &target_db)?;
        #[cfg(test)]
        if FAIL_MOVE_DATABASE.with(|flag| flag.replace(false)) {
            anyhow::bail!("simulated interrupted Library move");
        }
    }
    let db = connection(&target_db, true)?;
    let tx = crate::workspace::write_queue::transaction(&db)?;
    ensure!(
        tx.execute(
            "UPDATE settings SET value=?1 WHERE key='plan'",
            [serde_json::to_string(&movement.to)?]
        )? == 1,
        "storage plan is missing"
    );
    for entry in &movement.catalog {
        tx.execute(
            "UPDATE file_blobs SET path=?1,modified=?3 WHERE id=?2",
            params![
                entry.target,
                entry.id,
                large_files::moved_stamp(&projected_data(root, &movement.to).join(&entry.target))?
            ],
        )?;
    }
    tx.commit()?;
    drop(db);
    files::sync_storage(&fs::File::open(&target_db)?)?;
    publish_pointer(root, &movement.to.meta)?;
    cleanup::enqueue(root, instance, &movement.from, &movement.to)?;
    cleanup::enqueue_catalog(
        root,
        instance,
        &movement.from,
        &movement.to,
        &movement.catalog,
    )?;
    fs::remove_file(path)?;
    core::sync_published(root)?;
    if let Err(error) = cleanup::retry(root, instance) {
        crate::diagnostics::write(
            "storage",
            "WARN",
            format_args!("Source folder cleanup deferred: {error:#}"),
        );
    }
    Ok(())
}
#[cfg(test)]
thread_local! {pub(super) static FAIL_MOVE_FILE:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};pub(super) static FAIL_MOVE_DATABASE:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};}
