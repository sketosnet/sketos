//! Measure storage and Library without reading media content or holding the service lock.
use super::*;
use rustix::fs::{AtFlags, Dir, FileType, Mode, OFlags, openat, statat};
use std::{
    collections::HashSet,
    ffi::OsStr,
    fs::File,
    os::unix::ffi::OsStrExt,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

const LABELS: [&str; 8] = [
    "Photos",
    "Videos",
    "Movies",
    "Audiobooks",
    "Music",
    "Documents",
    "Files",
    "Misc",
];

fn category(path: &Path, plan: &Plan) -> usize {
    let ext = path
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    let folder = path
        .components()
        .next()
        .map(|v| v.as_os_str().to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let under = |app| path.starts_with(subfolder(plan, app));
    if under(App::People) || under(App::Events) || under(App::Tasks) || under(App::Mail) {
        return 7;
    }
    if folder == "movies" {
        return 2;
    }
    if matches!(folder.as_str(), "audiobooks" | "audio books") || ext == "m4b" {
        return 3;
    }
    if folder == "music" || path.starts_with("Shared/Family/Music") {
        return 4;
    }
    match ext.as_str() {
        "jpg" | "jpeg" | "heic" | "heif" | "png" | "webp" | "tif" | "tiff" | "gif" | "avif"
        | "dng" | "cr2" | "cr3" | "nef" | "arw" | "raw" | "bmp" => 0,
        "mp4" | "mov" | "m4v" | "avi" | "mkv" | "wmv" | "mpg" | "mpeg" | "3gp" | "webm" | "mts"
        | "m2ts" => 1,
        "mp3" | "flac" | "aac" | "m4a" | "ogg" | "opus" | "wav" | "aiff" | "alac" | "wma" => 4,
        "pdf" | "doc" | "docx" | "odt" | "rtf" | "txt" | "md" | "xls" | "xlsx" | "ppt" | "pptx"
        | "csv" | "pages" | "numbers" | "key" | "epub" => 5,
        "vcf" | "ics" | "eml" => 7,
        "xmp" | "aae" if under(App::Photos) => 0,
        _ if under(App::Notes) || folder == "documents" => 5,
        _ => 6,
    }
}

#[derive(Default)]
struct Counts {
    sizes: [u64; 8],
    library: [u64; 4],
    originals_disk: Value,
    library_disk: Value,
    shared: bool,
    files: u64,
    skipped: u64,
}
const LIBRARY: [&str; 4] = ["Database", "Thumbnails", "Previews", "Other library files"];

fn library_type(path: &Path) -> usize {
    if path.starts_with("photos-cache") {
        if path.to_string_lossy().ends_with("-320-v1.jpg") {
            return 1;
        }
        if path.to_string_lossy().ends_with("-1600-v1.jpg") {
            return 2;
        }
    }
    if matches!(
        path.to_str(),
        Some("hearth.sqlite" | "hearth.sqlite-wal" | "hearth.sqlite-shm" | "hearth.sqlite-journal")
    ) {
        0
    } else {
        3
    }
}

#[allow(clippy::unnecessary_cast)]
fn capacity(root: &File) -> Value {
    let Ok(stat) = rustix::fs::fstatvfs(root) else {
        return Value::Null;
    };
    let unit = stat.f_frsize as u64;
    json!({"capacity":(stat.f_blocks as u64).checked_mul(unit),
           "available":(stat.f_bavail as u64).checked_mul(unit)})
}

impl Counts {
    fn report(&self, state: &str) -> Value {
        let groups = |names: &[&str], sizes: &[u64]| {
            names
                .iter()
                .zip(sizes)
                .map(|(name, bytes)| json!({"name":name,"bytes":bytes}))
                .collect::<Vec<_>>()
        };
        json!({"state":state,"categories":groups(&LABELS,&self.sizes),
            "library":groups(&LIBRARY,&self.library),"originalsDisk":self.originals_disk,
            "libraryDisk":self.library_disk,"shared":self.shared,
            "files":self.files,"skipped":self.skipped,"at":core::now()})
    }
}

#[derive(Default, Clone)]
pub struct StorageUsage {
    report: Arc<Mutex<Value>>,
    stop: Arc<AtomicBool>,
    id: String,
}
impl StorageUsage {
    pub fn status(&self) -> Value {
        self.report.lock().unwrap().clone()
    }
    pub fn running(&self) -> bool {
        self.report.lock().unwrap()["state"] == "running"
    }
    pub fn operation(&self) -> Option<Value> {
        let report = self.report.lock().unwrap();
        let stopping = self.stop.load(Ordering::Relaxed);
        (report["state"]=="running").then(||json!({"id":self.id,"title":"Measure storage","done":report["files"],"state":if stopping{"stopping"}else{"running"},"cancel":!stopping}))
    }
    pub fn cancel(&self, id: &str) -> bool {
        if !self.running() || self.id != id {
            return false;
        }
        self.stop.store(true, Ordering::Relaxed);
        true
    }
    pub fn start(&mut self, core: &Core) -> Result<Value> {
        if self.running() {
            return Ok(self.status());
        }
        core.check_identity()?;
        let plan = Workspace::open_sql(core.root(), core.instance(), false)?.storage_plan;
        let path = projected_data(core.root(), &plan);
        let empty = plan.data.is_none() && !path.try_exists()?;
        let root = if empty {
            None
        } else {
            Some(large_files::dir(&data_path(core.root(), &plan, false)?)?)
        };
        let meta = if plan.meta.is_none() && !core.root().join("Meta").try_exists()? {
            None
        } else {
            Some(large_files::dir(&meta_path(
                core.root(),
                &plan.meta,
                false,
            )?)?)
        };
        let base = large_files::dir(core.root())?;
        let job = Self {
            id: format!("usage:{}", core::token()?),
            ..Default::default()
        };
        *job.report.lock().unwrap() = Counts::default().report("running");
        crate::diagnostics::write(
            "storage",
            "INFO",
            format_args!("Storage measurement started"),
        );
        let worker = job.clone();
        let history = large_files::Catalog::open(core).ok();
        std::thread::Builder::new()
            .name("storage-usage".into())
            .spawn(move || {
                use std::os::unix::fs::MetadataExt;
                #[cfg(target_os="linux")]
                let _=rustix::process::nice(8);
                let original_folder=root.as_ref().unwrap_or(&base);
                let library_folder=meta.as_ref().unwrap_or(&base);
                let shared=matches!((original_folder.metadata(),library_folder.metadata()),(Ok(a),Ok(b)) if a.dev()==b.dev());
                let mut counts=Counts{shared,..Default::default()};
                let update_capacity=|counts:&mut Counts|{
                    counts.originals_disk=capacity(original_folder);
                    counts.library_disk=if shared {counts.originals_disk.clone()} else {capacity(library_folder)};
                };
                update_capacity(&mut counts);
                let mut links=HashSet::new();
                let mut failed=false;
                for (folder,classification) in [(meta.as_ref(),None),(root.as_ref(),Some(&plan))] {
                    if let Some(folder)=folder {
                        failed |= worker.walk(folder,Path::new(""),classification,&mut counts,&mut links,0).is_err();
                    }
                }
                update_capacity(&mut counts);
                let state = if worker.stop.load(Ordering::Relaxed) {
                    "stopped"
                } else if failed {
                    "error"
                } else {
                    "complete"
                };
                *worker.report.lock().unwrap() = counts.report(state);
                if let Some(history) = history {
                    let _ = history.record_job("Measure storage", state);
                } else {
                    crate::diagnostics::write("storage", "INFO", format_args!("Storage measurement: {state}"));
                }
            })?;
        *self = job;
        Ok(self.status())
    }
    fn walk(
        &self,
        root: &File,
        base: &Path,
        plan: Option<&Plan>,
        counts: &mut Counts,
        links: &mut HashSet<(u64, u64)>,
        depth: usize,
    ) -> Result<()> {
        ensure!(depth < 64, "folder depth");
        for entry in Dir::read_from(root)? {
            if self.stop.load(Ordering::Relaxed) {
                break;
            }
            let entry = entry?;
            let name = entry.file_name();
            if name.to_bytes().starts_with(b".") {
                continue;
            }
            let Ok(stat) = statat(root, name, AtFlags::SYMLINK_NOFOLLOW) else {
                counts.skipped += 1;
                continue;
            };
            let path = base.join(OsStr::from_bytes(name.to_bytes()));
            match FileType::from_raw_mode(stat.st_mode) {
                FileType::Directory => {
                    let child = openat(
                        root,
                        name,
                        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC | OFlags::NOFOLLOW,
                        Mode::empty(),
                    );
                    if let Ok(child) = child {
                        if self
                            .walk(&child.into(), &path, plan, counts, links, depth + 1)
                            .is_err()
                        {
                            counts.skipped += 1;
                        }
                    } else {
                        counts.skipped += 1;
                    }
                }
                FileType::RegularFile => {
                    if stat.st_nlink > 1 && !links.insert((stat.st_dev as u64, stat.st_ino)) {
                        continue;
                    }
                    let bytes = match plan {
                        Some(plan) => &mut counts.sizes[category(&path, plan)],
                        None => &mut counts.library[library_type(&path)],
                    };
                    *bytes = bytes.saturating_add(stat.st_size.max(0) as u64);
                    counts.files += 1;
                    if counts.files.is_multiple_of(256) {
                        *self.report.lock().unwrap() = counts.report("running");
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }
}
