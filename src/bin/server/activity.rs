// Administrator-only view. The API never serializes File jobs, paths,
// credentials or personal media identifiers from other accounts.
use super::*;
use hearth::workspace::large_files::{Actor, Catalog};
use std::collections::VecDeque;
use std::time::Instant;

/// A monotonic, bounded sample window. Scan callbacks update it even when
/// there is no Activity browser open.
#[derive(Default)]
pub(crate) struct RateWindow {
    samples: VecDeque<(Instant,u64)>,
}
impl RateWindow {
    pub(crate) fn observe(&mut self, now: Instant, done: u64) {
        if self.samples.back().is_some_and(|(_,previous)|*previous>done) {
            self.samples.clear();
        }
        if self.samples.back().is_none_or(|(at,_)|now.saturating_duration_since(*at)>=Duration::from_secs(1)) {
            self.samples.push_back((now,done));
        }
        while self.samples.len()>1 && self.samples.front().is_some_and(|(at,_)|now.saturating_duration_since(*at)>Duration::from_secs(60)) {
            self.samples.pop_front();
        }
    }
    fn estimate(&self, now: Instant, done:u64, total:u64) -> Option<u64> {
        if done>=total {
            return None;
        }
        let (at,previous)=self.samples.iter().find(|(at,_)|now.saturating_duration_since(*at)<=Duration::from_secs(60))?;
        let elapsed=now.saturating_duration_since(*at).as_secs_f64();
        let progressed=done.checked_sub(*previous)?;
        if elapsed<5.0 || progressed==0 {
            return None;
        }
        Some(((total-done) as f64*elapsed/progressed as f64).ceil() as u64)
    }
}


fn queue_time(ms:u64)->String {
    if ms<1000 {format!("{ms} ms")}
    else if ms<60_000 {format!("{:.1} s",ms as f64/1000.0)}
    else {format!("{}m {}s",ms/60_000,(ms/1000)%60)}
}

impl Service {
    pub(crate) fn operations(&self) -> Result<Value> {
        let mut items = Vec::new();
        items.extend(self.usage.operation());
        let writes = hearth::workspace::write_queue::status();
        {
            let mut files=Vec::new();
            for entry in &writes.recent {
                files.push(json!({"id":format!("write-{}-{}",writes.instance,entry.id),"result":"finished","at":entry.at,
                    "path":entry.operation,"source":entry.source,"detail":format!("Held {} · waited {}",queue_time(entry.held_ms),queue_time(entry.wait_ms))}));
            }
            for entry in &writes.active {
                files.push(json!({"id":format!("write-{}-{}",writes.instance,entry.id),"result":"writer",
                    "path":format!("{} · {}",entry.operation,entry.phase),"source":entry.source,"detail":format!("Held {}",queue_time(entry.held_ms))}));
            }
            for entry in &writes.waiting {
                files.push(json!({"id":format!("write-{}-{}",writes.instance,entry.id),"result":"waiting",
                    "path":entry.operation,"source":entry.source,"detail":format!("Waiting {}",queue_time(entry.wait_ms))}));
            }
            let stage=writes.active.first().map(|entry|format!("{} · {} · Held {}",entry.operation,entry.phase,queue_time(entry.held_ms)))
                .unwrap_or_else(||"Watching database writes".into());
            items.push(json!({"id":"library-writes","title":"Library database writes",
                "state":if writes.active.is_empty()&&writes.waiting_count==0 {"idle"}else{"running"},
                "label":format!("{} waiting",writes.waiting_count),"stage":stage,"fileWindow":files}));
        }
        let mut alerts = Vec::new();
        let mut scheduled = Vec::new();
        let mut running_photos = false;
        let mut history = Value::Null;
        let mut past = Vec::new();
        let can_photos = self.photo_jobs_allowed(None);
        let admin = self.core.admin();
        if let Ok(catalog) = Catalog::open(&self.core) {
            if let Ok(imports)=catalog.drive_import_status(){items.extend(imports);}
            match catalog.recent_jobs() {
                Ok(jobs) => past = jobs,
                Err(_) => alerts.push("Past jobs are unavailable."),
            }
            if let Ok(organizer) = catalog.music_organizer_status() {
                for job in organizer["activeJobs"].as_array().into_iter().flatten() {
                    let id = job["id"].as_str().unwrap_or_default();
                    let mut item=json!({"id":format!("music-organizer:{id}"),"title":"Organize Music originals","state":job["state"],"done":job["done"],"total":job["total"],"label":format!("{} moved · {} metadata updated · {} skipped · {} failed",job["moved"],job["tagged"],job["skipped"],job["failed"]),"cancel":true});
                    if job["state"]=="running" && self.core.app_allowed(admin,App::Music)
                        && self.core.space_applies("Family",App::Music)
                        && hearth::workspace::family::allowed(&self.core,admin)
                        && let Ok(files)=catalog.music_organizer_file_window(id) {
                        item["fileWindow"]=json!(files);
                    }
                    items.push(item);
                }
                if organizer["settings"]["daily"] == true {
                    scheduled.push("Organize Music originals · daily".into());
                }
            }
            match catalog.operation_jobs() {
                Ok(jobs) => {
                    for job in jobs {
                        let key = &job.id;
                        let busy = self.file_busy.contains(key);
                        let verifying = job.state == "verifying";
                        let stopping = self.cancel_work.contains(key);
                        let live = busy
                            || job.state == "uploading"
                                && self
                                    .file_touch
                                    .get(key)
                                    .is_some_and(|at| at.elapsed() < Duration::from_secs(6));
                        let state = if stopping {
                            "stopping"
                        } else if job.state == "error" {
                            "error"
                        } else if live {
                            "running"
                        } else {
                            "paused"
                        };
                        let title = if job.kind == "register" {
                            "File registration"
                        } else if Catalog::family_upload(key) {
                            "Music upload"
                        } else {
                            "File upload"
                        };
                        let label = if job.owner == admin {
                            format!("{} · {}", job.owner, job.name)
                        } else {
                            job.owner.clone()
                        };
                        let stage = if verifying {
                            "Verifying"
                        } else if job.state == "error" {
                            "Retry in Files → Transfers"
                        } else if job.offset == job.total {
                            "Awaiting verification"
                        } else {
                            "Uploading"
                        };
                        items.push(json!({"id":format!("file:{key}"),"title":title,"label":label,"state":state,"stage":stage,"done":if verifying{job.progress}else{job.offset},"total":job.total,"unit":"bytes","cancel":!stopping,"resume":job.owner==admin && matches!(state,"paused"|"error")}));
                    }
                }
                Err(_) => alerts.push("File transfers are unavailable."),
            }
            if let Ok(photos) = self.photos_catalog() {
                if can_photos {
                    let active = if self.photo_scan["active"] == true {
                        self.photo_scan["id"].as_str().unwrap_or("")
                    } else {
                        ""
                    };
                    match photos
                        .clone()
                        .for_user(&self.core, admin)
                        .import_history(active, "", "")
                    {
                        Ok(page) => history = page,
                        Err(_) => alerts.push("Photo import history is unavailable."),
                    }
                }
                match photos.operation_jobs() {
                    Ok(jobs) => {
                        for (kind, mut job) in jobs {
                            let current = if kind == "scan" {
                                &self.photo_scan
                            } else if kind=="purge" {
                                &self.photo_purge
                            } else {
                                &self.photo_cleanup
                            };
                            if current["id"] == job["id"] {
                                job = current.clone();
                            }
                            let live = job["active"] == true;
                            let id = job["id"].as_str().unwrap_or_default().to_owned();
                            if !can_photos && !live {
                                continue;
                            }
                            if !can_photos {
                                job["state"] = json!("paused");
                            }
                            running_photos |= live && job["state"] != "queued";
                            let mut item = json!({"id":format!("{kind}:{id}"),"title":if kind=="scan"{"Photo scan"}else if kind=="purge"{"Empty photo trash"}else{"Exact duplicate cleanup"},"state":job["state"],"cancel":live&&job["state"]!="stopping","job":job});
                            if kind=="purge" {
                                item["done"]=job["done"].clone();item["total"]=job["total"].clone();
                            }
                            if can_photos && live && job["state"]!="queued" {
                                if kind=="scan" {
                                    if let Ok(files)=photos.scan_file_window(&id,job["current_path"].as_str().unwrap_or("")) {
                                        item["fileWindow"]=json!(files);
                                    }
                                    if job["state"]=="running" && current["id"]==job["id"]
                                        && let (Some(done),Some(total))=(job["processed"].as_u64(),job["total"].as_u64()) {
                                        item["etaSeconds"]=json!(self.photo_scan_rate.estimate(Instant::now(),done,total));
                                    }
                                } else if let Some(recent)=job["recent"].as_array() {
                                    item["fileWindow"]=json!(recent);
                                }
                            }
                            if let Some(fields)=item["job"].as_object_mut() {
                                fields.remove("recent");
                            }
                            if !can_photos {
                                item["job"] = Value::Null;
                                item["label"] = json!("Check Photos access and sharing.");
                            }
                            items.push(item);
                        }
                    }
                    Err(_) => alerts.push("Photo jobs are unavailable."),
                }
            } else {
                alerts.push("Photo jobs are unavailable.");
            }
        } else {
            alerts.push("Library storage is unavailable. Check Storage before retrying.");
        }
        let schedule = self.schedule.status(&self.core);
        if schedule["enabled"] == true {
            scheduled.push("Household backup · daily");
        }
        if let Some(error) = schedule["error"].as_str() {
            alerts.push(error);
        }
        if let Ok(count) = Workspace::pending_storage_cleanup(&self.core)
            && count > 0
        {
            items.push(json!({"id":"storage","title":"Storage cleanup","label":format!("{} folders pending · retries automatically",count),"state":"queued"}));
        }
        for key in &self.file_busy {
            if key == "audiobooks-import-vault" {
                let (done, total) = self.audiobook_import.unwrap_or_default();
                items.push(json!({"id":"audiobooks:import","title":"Vault Audiobooks import","state":"running","done":done,"total":total,"label":if done==0{format!("Waiting for {total} files")}else{format!("{done} of {total} files verified")}}));
            }

            if key == "music-organizer" {
                continue;
            }
            if key.starts_with("music-") {
                let stopping = self.cancel_work.contains(key);
                if key == "music-import-vault" {
                    let (done, total) = self.vault_progress.unwrap_or_default();
                    items.push(json!({"id":format!("music:{key}"),"title":"Vault Music import","state":if stopping{"stopping"}else{"running"},"done":done,"total":total,"label":if done==0{format!("Waiting for the copy of {total} files")}else{format!("{done} of {total} files verified")},"cancel":!stopping && done<total}));
                    continue;
                }
                let title = if key.starts_with("music-scan-") {
                    "Music analysis"
                } else if key.starts_with("music-import-") {
                    "Music import"
                } else {
                    "Music artwork"
                };
                items.push(json!({"id":format!("music:{key}"),"title":title,"state":if stopping{"stopping"}else{"running"},"cancel":title!="Music artwork"&&!stopping}));
            }
        }
        let coverage = if Workspace::app_enabled(&self.core, App::Photos).unwrap_or(false) {
            Some(&self.photo_coverage)
        } else {
            None
        };
        let n = self
            .file_busy
            .iter()
            .filter(|key| key.starts_with("photos-index-"))
            .count();
        if n > 0 {
            items.push(json!({"id":"photos-index-","title":"Photo metadata","label":format!("{n} active"),"state":"running"}));
        }
        items.extend(self.photo_transfers.values().cloned());
        if self.file_busy.contains("shared-import")
            && !running_photos
            && !self
                .photo_transfers
                .values()
                .any(|job| job["stage"] == "Verifying")
        {
            items.push(json!({"id":"shared","title":"Photo library work","state":"running"}));
        }
        if self.file_streams > 0 {
            items.push(json!({"id":"streams","title":"Open media and file requests","label":format!("{} active",self.file_streams),"state":"running"}));
        }
        Ok(
            json!({"items":items,"events":self.core.recent_events(),"past":past,"history":history,"scheduled":scheduled,"alerts":alerts,"coverage":coverage,"photosEnabled":coverage.is_some(),"photoBackgroundPaused":self.core.photo_background_paused()}),
        )
    }

    pub(super) fn cancel_operation(&mut self, operation: &str) -> Result<Value> {
        let (kind, key) = operation.split_once(':').ok_or(Failure::Missing)?;
        match kind {
            "usage" if self.usage.cancel(operation) => {}
            "scan" | "cleanup" | "purge" => {
                let catalog = self.photos_catalog()?;
                let current = if kind == "scan" {
                    &mut self.photo_scan
                } else if kind=="purge" {
                    &mut self.photo_purge
                } else {
                    &mut self.photo_cleanup
                };
                if current["state"] == "idle" {
                    *current = catalog.photo_status(kind)?;
                }
                super::super::photos_api::cancel_job(&catalog, current, kind, key)
                    .map_err(|_| Failure::Conflict)?;
            }
            "file" => {
                let catalog = Catalog::open(&self.core)?;
                let job = catalog
                    .operation_jobs()?
                    .into_iter()
                    .find(|j| j.id == key)
                    .ok_or(Failure::Conflict)?;
                if self.file_busy.contains(key) {
                    self.cancel_work.insert(key.to_owned());
                } else {
                    catalog.cancel(
                        &Actor {
                            user: job.owner,
                            admin: false,
                        },
                        key,
                    )?;
                }
            }
            "music-organizer" => {
                Catalog::open(&self.core)?.music_organizer_cancel(key)?;
            }
            "drive-import"=>{Catalog::open(&self.core)?.drive_import_state(key,"cancelled","Cancelled by administrator")?;}
            "music"
                if (key.starts_with("music-scan-") || key.starts_with("music-import-"))
                    && self.file_busy.contains(key) =>
            {
                self.cancel_work.insert(key.to_owned());
            }
            "photo" => {
                let job = self
                    .photo_transfers
                    .get_mut(operation)
                    .ok_or(Failure::Conflict)?;
                if job["id"] != operation || job["cancel"] != true {
                    return Err(Failure::Conflict);
                }
                job["state"] = json!("stopping");
                job["cancel"] = json!(false);
            }
            _ => return Err(Failure::Conflict),
        }
        Ok(json!({}))
    }

    pub(crate) fn release_transfer(&mut self, key: &str) {
        if self.cancel_work.remove(key) && !key.starts_with("music-") {
            let cancel = || -> anyhow::Result<()> {
                let catalog = Catalog::open(&self.core)?;
                if let Some(job) = catalog.operation_jobs()?.into_iter().find(|j| j.id == key) {
                    catalog.cancel(
                        &Actor {
                            user: job.owner,
                            admin: false,
                        },
                        key,
                    )?;
                }
                Ok(())
            };
            if cancel().is_err() {
                hearth::diagnostics::write(
                    "media",
                    "WARN",
                    format_args!("Could not discard interrupted transfer."),
                );
            }
        }
        self.photo_transfers.remove(key);
    }
}


#[cfg(test)]
mod rate_tests {
    use super::*;
    #[test]
    fn estimate_uses_recent_progress_and_stops_after_a_stall() {
        let t=Instant::now();
        let mut rate=RateWindow::default();
        rate.observe(t,100);
        rate.observe(t+Duration::from_secs(30),130);
        assert_eq!(rate.estimate(t+Duration::from_secs(30),130,1000),Some(870));
        rate.observe(t+Duration::from_secs(70),170);
        assert_eq!(rate.estimate(t+Duration::from_secs(70),170,1000),Some(830));
        assert_eq!(rate.estimate(t+Duration::from_secs(140),170,1000),None);
        assert_eq!(rate.estimate(t+Duration::from_secs(70),1000,1000),None);
    }
}
