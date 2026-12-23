//! Retryable removal of known, empty storage source directories.
//! Never recursively deletes files or follows directory symlinks.
use super::*;
use std::{cmp::Reverse, io::ErrorKind};
const FILE: &str = "storage-cleanup.json";
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Task {
    mount: PathBuf,
    directories: BTreeSet<PathBuf>,
    markers: BTreeMap<PathBuf, String>,
}
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Queue {
    instance: String,
    tasks: BTreeMap<PathBuf, Task>,
}
fn load(root: &Path, instance: &str) -> Result<Queue> {
    let path = root.join(FILE);
    let queue = if path.try_exists()? {
        serde_json::from_slice(&files::read(&path, MAX_SNAPSHOT * 5)?)?
    } else {
        Queue {
            instance: instance.into(),
            tasks: BTreeMap::new(),
        }
    };
    ensure!(
        queue.instance == instance,
        "source cleanup belongs to another server"
    );
    Ok(queue)
}
fn save(root: &Path, queue: &Queue) -> Result<()> {
    if queue.tasks.is_empty() {
        match fs::remove_file(root.join(FILE)) {
            Ok(()) => {}
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e.into()),
        }
    } else {
        let mut stage = NamedTempFile::new_in(root)?;
        stage.write_all(&serde_json::to_vec(queue)?)?;
        stage.as_file().sync_all()?;
        stage.persist(root.join(FILE))?;
    }
    core::sync_published(root)
}
fn data_root(root: &Path, plan: &Plan) -> Result<PathBuf> {
    Ok(plan
        .data
        .as_ref()
        .map(|v| v.path.clone())
        .unwrap_or(fs::canonicalize(root)?.join("Data")))
}
fn meta_root(root: &Path, plan: &Plan) -> Result<PathBuf> {
    Ok(plan
        .meta
        .as_ref()
        .map(|v| v.path.clone())
        .unwrap_or(fs::canonicalize(root)?.join("Meta")))
}
fn mount_root(path: &Path) -> Result<PathBuf> {
    let mut path = path.to_owned();
    while !path.try_exists()? {
        path = path
            .parent()
            .context("missing storage ancestor")?
            .to_owned();
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        while let Some(parent) = path.parent() {
            if fs::metadata(&path)?.dev() != fs::metadata(parent)?.dev() {
                break;
            }
            path = parent.to_owned();
        }
    }
    Ok(path)
}
fn mount_ready(path: &Path) -> Result<bool> {
    let info = match path.symlink_metadata() {
        Ok(v) => v,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e.into()),
    };
    if !info.is_dir() {
        return Ok(false);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if let Some(parent) = path.parent() {
            return Ok(info.dev() != fs::metadata(parent)?.dev());
        }
    }
    Ok(true)
}
fn directory(path: &Path) -> Result<bool> {
    ensure!(path.is_absolute(), "invalid cleanup directory");
    let mut current = PathBuf::new();
    for part in path.components() {
        ensure!(
            matches!(part, Component::RootDir | Component::Normal(_)),
            "invalid cleanup path"
        );
        current.push(part);
        match current.symlink_metadata() {
            Ok(m) if m.is_dir() => {}
            Ok(_) => return Ok(false),
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(e.into()),
        }
    }
    Ok(true)
}
fn add_parents(task: &mut Task, path: &Path, root: &Path) {
    let mut path = path.to_owned();
    while path != root && path.starts_with(root) {
        task.directories.insert(path.clone());
        let Some(parent) = path.parent() else {
            break;
        };
        path = parent.to_owned();
    }
}
pub(super) fn enqueue(root: &Path, instance: &str, from: &Plan, to: &Plan) -> Result<()> {
    let mut queue = load(root, instance)?;
    let old_data = data_root(root, from)?;
    let new_data = data_root(root, to)?;
    let task = queue.tasks.entry(old_data.clone()).or_insert(Task {
        mount: mount_root(&old_data)?,
        directories: BTreeSet::new(),
        markers: BTreeMap::new(),
    });
    for app in APPS {
        let old = subfolder(from, *app);
        let new = subfolder(to, *app);
        ensure!(
            valid_subfolder(&old) && valid_subfolder(&new),
            "invalid app subfolder"
        );
        if old_data.join(&old) != new_data.join(new) {
            add_parents(task, &old_data.join(old), &old_data);
        }
    }
    if old_data != new_data {
        task.directories.insert(old_data.clone());
        if let Some(location) = &from.data {
            task.markers
                .insert(location_marker(&old_data, "data"), location.marker.clone());
        }
    }
    let old_meta = meta_root(root, from)?;
    if old_meta != meta_root(root, to)? {
        let task = queue.tasks.entry(old_meta.clone()).or_insert(Task {
            mount: mount_root(&old_meta)?,
            directories: BTreeSet::new(),
            markers: BTreeMap::new(),
        });
        task.directories.insert(old_meta.clone());
        if let Some(location) = &from.meta {
            task.markers
                .insert(location_marker(&old_meta, "meta"), location.marker.clone());
        }
    }
    queue
        .tasks
        .retain(|_, task| !task.directories.is_empty() || !task.markers.is_empty());
    save(root, &queue)
}
fn active_paths(root: &Path, instance: &str) -> Result<BTreeSet<PathBuf>> {
    let pointer = read_pointer(root)?;
    let db = connection(&meta_path(root, &pointer, false)?.join(DATABASE), false)?;
    let owner: String =
        db.query_row("SELECT value FROM settings WHERE key='instance'", [], |r| {
            r.get(0)
        })?;
    ensure!(
        owner == instance,
        "unexpected Library identity during cleanup"
    );
    let plan: String = db.query_row("SELECT value FROM settings WHERE key='plan'", [], |r| {
        r.get(0)
    })?;
    let plan: Plan = serde_json::from_str(&plan)?;
    ensure!(
        plan.meta == pointer,
        "Library pointer changed during cleanup"
    );
    let data = data_root(root, &plan)?;
    let mut active = BTreeSet::from([data.clone(), meta_root(root, &plan)?]);
    for app in APPS {
        let folder = subfolder(&plan, *app);
        ensure!(valid_subfolder(&folder), "invalid app subfolder");
        active.insert(data.join(folder));
    }
    Ok(active)
}
pub(super) fn pending(root: &Path, instance: &str) -> Result<usize> {
    Ok(load(root, instance)?.tasks.len())
}
pub(super) fn retry(root: &Path, instance: &str) -> Result<()> {
    if !root.join(FILE).try_exists()? || root.join("storage-move.json").try_exists()? {
        return Ok(());
    }
    let queue = load(root, instance)?;
    #[cfg(test)]
    if DEFER_ONCE.with(|flag| flag.replace(false)) {
        return Ok(());
    }
    let active = active_paths(root, instance)?;
    let protected = |path: &Path| {
        active
            .iter()
            .any(|current| current == path || current.starts_with(path))
    };
    let mut remaining = Queue {
        instance: instance.into(),
        tasks: BTreeMap::new(),
    };
    for (source, task) in &queue.tasks {
        ensure!(
            task.mount.is_absolute()
                && source.is_absolute()
                && task.directories.iter().all(|p| p.starts_with(source))
                && task
                    .markers
                    .keys()
                    .all(|p| p.parent() == Some(source.as_path())),
            "invalid cleanup scope"
        );
        if !mount_ready(&task.mount)? {
            remaining.tasks.insert(source.clone(), task.clone());
            continue;
        }
        match directory(source) {
            Ok(false) => continue,
            Err(_) => {
                remaining.tasks.insert(source.clone(), task.clone());
                continue;
            }
            Ok(true) => {}
        }
        let mut todo = Task {
            mount: task.mount.clone(),
            directories: BTreeSet::new(),
            markers: BTreeMap::new(),
        };
        let mut replaced = false;
        for (marker, expected) in &task.markers {
            ensure!(
                matches!(
                    marker.file_name().and_then(|v| v.to_str()),
                    Some(".hearth-data" | ".hearth-meta")
                ) && expected.starts_with(&format!("{instance}:")),
                "invalid cleanup marker"
            );
            if protected(marker.parent().unwrap()) {
                continue;
            }
            match files::read(marker, 256) {
                Ok(value) if value == expected.as_bytes() => {
                    if fs::remove_file(marker).is_err() {
                        todo.markers.insert(marker.clone(), expected.clone());
                    }
                }
                Err(error)
                    if error.chain().any(|e| {
                        e.downcast_ref::<std::io::Error>()
                            .is_some_and(|e| e.kind() == ErrorKind::NotFound)
                    }) => {}
                Err(error)
                    if error.chain().any(|e| {
                        e.downcast_ref::<std::io::Error>().is_some_and(|e| {
                            matches!(
                                e.kind(),
                                ErrorKind::PermissionDenied | ErrorKind::Interrupted
                            )
                        })
                    }) =>
                {
                    todo.markers.insert(marker.clone(), expected.clone());
                }
                _ => {
                    replaced = true;
                    break;
                }
            }
        }
        if replaced {
            continue;
        }
        let mut paths: Vec<_> = task.directories.iter().collect();
        paths.sort_by_key(|p| (Reverse(p.components().count()), *p));
        for path in paths {
            if protected(path) || path == &task.mount {
                continue;
            }
            match directory(path) {
                Ok(false) => continue,
                Err(_) => {
                    todo.directories.insert(path.clone());
                    continue;
                }
                Ok(true) => {}
            }
            #[cfg(test)]
            let removal = if FAIL_REMOVE_ONCE.with(|flag| flag.replace(false)) {
                Err(std::io::Error::from(ErrorKind::PermissionDenied))
            } else {
                fs::remove_dir(path)
            };
            #[cfg(not(test))]
            let removal = fs::remove_dir(path);
            match removal {
                Ok(()) => {
                    if files::sync_storage_directory(path.parent().unwrap()).is_err() {
                        todo.directories.insert(path.clone());
                    }
                }
                Err(e) if e.kind() == ErrorKind::NotFound => {}
                Err(e) if e.kind() == ErrorKind::DirectoryNotEmpty => {
                    let blocked = todo.directories.iter().any(|p| p.starts_with(path))
                        || todo.markers.keys().any(|p| p.starts_with(path));
                    let empty = fs::read_dir(path)
                        .map(|mut entries| entries.next().is_none())
                        .unwrap_or(false);
                    if blocked || empty {
                        todo.directories.insert(path.clone());
                    }
                }
                Err(_) => {
                    todo.directories.insert(path.clone());
                }
            }
        }
        if !todo.directories.is_empty() || !todo.markers.is_empty() {
            remaining.tasks.insert(source.clone(), todo);
        }
    }
    if remaining != queue {
        save(root, &remaining)?;
    }
    if !remaining.tasks.is_empty() {
        crate::diagnostics::write(
            "storage",
            "WARN",
            format_args!("Empty storage source folders are awaiting automatic cleanup"),
        );
    }
    Ok(())
}
#[cfg(test)]
thread_local! {pub(super) static DEFER_ONCE:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};pub(super) static FAIL_REMOVE_ONCE:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};}

pub(super) fn enqueue_catalog(
    root: &Path,
    instance: &str,
    from: &Plan,
    to: &Plan,
    entries: &[large_files::Relocation],
) -> Result<()> {
    let mut queue = load(root, instance)?;
    let old = data_root(root, from)?;
    let new = data_root(root, to)?;
    if entries.is_empty() {
        return Ok(());
    }
    let task = queue.tasks.entry(old.clone()).or_insert(Task {
        mount: mount_root(&old)?,
        directories: BTreeSet::new(),
        markers: BTreeMap::new(),
    });
    for entry in entries {
        let source = old.join(&entry.source);
        if source != new.join(&entry.target)
            && let Some(parent) = source.parent()
        {
            add_parents(task, parent, &old);
        }
    }
    // Uploaded staging is private and removed only when empty.
    add_parents(task, &old.join(".hearth-uploads"), &old);
    save(root, &queue)
}
