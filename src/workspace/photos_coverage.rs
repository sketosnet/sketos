//! Inventory the private JPEG cache without opening every original on the share.
use super::*;
use std::collections::{HashMap, HashSet, VecDeque};
use std::time::Instant;

#[derive(Clone)]
struct Source {
    id: String,
    owner: String,
    hash: String,
    heif: bool,
    copies: u64,
    paired: bool,
    gps_pending: bool,
    exif_pending: bool,
}

/// One snapshot per background pass. Only aggregate counts cross the API.
pub struct Coverage {
    catalog: Catalog,
    total: u64,
    ready: [u64; 2],
    failed: [u64; 2],
    locations: VecDeque<Source>,
    checked: i64,
    exif_checked: i64,
    indexed_total: i64,
    reader: metadata::ScanReader,
    turn: usize,
    videos: VecDeque<(String,String)>,
    video_total: u64,
    video_checked: u64,
    video_failed: u64,
    pending: VecDeque<(usize, Source)>,
}
const EDGES: [u32; 2] = [320, 1600];
impl Catalog {
    pub fn coverage(&self, retry: &mut HashMap<String, Instant>) -> Result<Coverage> {
        let db = self.0.db()?;
        let mut stmt = db.prepare(
            "SELECT id,space,digest,path FROM photo_shared
          WHERE kind IN ('photo','video') AND (space='Family' OR space GLOB 'private:*')
          UNION ALL SELECT p.id,p.owner,b.sha256,v.name FROM photos_items p
          JOIN file_entries f ON f.id=p.file AND f.owner=p.owner
          JOIN file_versions v ON v.file=p.file AND v.number=p.revision
          JOIN file_blobs b ON b.id=v.blob
          WHERE p.trashed=0 AND f.archived=0 AND p.kind IN ('photo','video')",
        )?;
        let mut groups = HashMap::new();
        let mut total = 0;
        for row in stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
            ))
        })? {
            let (id, owner, hash, path) = row?;
            ensure!(
                hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()),
                "invalid photo digest"
            );
            let heif = path.rsplit_once('.').is_some_and(|(_, ext)| {
                matches!(ext.to_ascii_lowercase().as_str(), "heic" | "heif" | "hif")
            });
            let entry = groups.entry(hash.clone()).or_insert(Source {
                id,
                owner,
                hash,
                heif,
                copies: 0,
                paired: false,
                gps_pending: false,
                exif_pending: false,
            });
            entry.copies += 1;
            entry.heif |= heif;
            total += 1;
        }
        drop(stmt);
        let mut locations = VecDeque::new();
        let indexed_total:i64=db.query_row("SELECT count(DISTINCT digest) FROM photo_shared WHERE kind IN ('photo','video') AND (space='Family' OR space GLOB 'private:*')",[],|r|r.get(0))?;
        let mut checked = indexed_total;
        let mut exif_checked = indexed_total;
        {
            let mut q=db.prepare("SELECT DISTINCT digest,
              NOT EXISTS(SELECT 1 FROM photo_coordinates c JOIN photo_cameras m USING(digest) WHERE c.digest=p.digest),
              NOT EXISTS(SELECT 1 FROM photo_exif_cache e WHERE e.digest=p.digest)
              FROM photo_shared p WHERE kind IN ('photo','video') AND (space='Family' OR space GLOB 'private:*')")?;
            for row in q.query_map([], |r| Ok((r.get::<_,String>(0)?,r.get::<_,bool>(1)?,r.get::<_,bool>(2)?)))? {
                let (hash,gps_pending,exif_pending)=row?;
                checked -= i64::from(gps_pending);
                exif_checked -= i64::from(exif_pending);
                if (gps_pending||exif_pending) && !retry.contains_key(&format!("gps-{hash}"))
                    && let Some(src)=groups.get(&hash)
                {
                    locations.push_back(Source{gps_pending,exif_pending,..src.clone()});
                }
            }
        }
        let mut videos = VecDeque::new();
        let (mut video_total,mut video_checked,mut video_failed)=(0u64,0u64,0u64);
        {
            let mut query=db.prepare("SELECT p.id,p.digest,EXISTS(SELECT 1 FROM shared_video_checks c WHERE c.photo=p.id AND c.digest=p.digest) FROM shared_visual_videos p")?;
            for row in query.query_map([],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,bool>(2)?)))? {
                let (id,hash,checked)=row?;video_total+=1;
                if checked {video_checked+=1;}
                else if retry.contains_key(&format!("video-{id}")) {video_failed+=1;}
                else {videos.push_back((id,hash));}
            }
        }
        drop(db);
        let database = self.database_path();
        let dir = database.parent().context("Library")?.join("photos-cache");
        let mut keys = HashSet::new();
        match dir.symlink_metadata() {
            Ok(m) => {
                ensure!(m.is_dir(), "Invalid cache directory");
                for file in std::fs::read_dir(&dir)? {
                    let file = file?;
                    if file.file_type()?.is_file()
                        && file
                            .metadata()
                            .is_ok_and(|m| m.len() > 0 && m.len() <= 8 * 1024 * 1024)
                    {
                        keys.insert(file.file_name().to_string_lossy().into_owned());
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
        retry.retain(|_, t| t.elapsed().as_secs() < 1800);
        let mut pass = Coverage {
            catalog: self.clone(),
            total,
            ready: [0; 2],
            failed: [0; 2],
            locations,
            checked,
            exif_checked,
            indexed_total,
            reader: metadata::ScanReader::default(),
            turn: 0,
            videos,video_total,video_checked,video_failed,
            pending: VecDeque::new(),
        };
        let mut previews = Vec::new();
        for source in groups.into_values() {
            let mut missing = [false; 2];
            for (i, edge) in EDGES.iter().enumerate() {
                let key = preview::cache_name(&source.hash, *edge, source.heif);
                if keys.contains(&key)
                    || keys.contains(&preview::cache_name(&source.hash, *edge, true))
                {
                    pass.ready[i] += source.copies;
                } else if retry.contains_key(&key) {
                    pass.failed[i] += source.copies;
                } else {
                    missing[i] = true;
                }
            }
            if missing[0] {
                pass.pending.push_back((
                    0,
                    Source {
                        paired: missing[1],
                        ..source
                    },
                ));
            } else if missing[1] {
                previews.push((1, source));
            }
        }
        pass.pending.extend(previews);
        Ok(pass)
    }
}
impl Coverage {
    pub fn pending(&self) -> bool {
        self.next_work().is_some()
    }
    pub fn room(&self) -> Result<bool> {
        preview::room(self.catalog.database_path().parent().context("Library")?)
    }
    // Round-robin so long metadata and video jobs make progress even with
    // a large derivative backlog. The server yields to scans and playback
    // before each unit of work.
    fn next_work(&self) -> Option<usize> {
        let pending=[!self.locations.is_empty(),!self.pending.is_empty(),!self.videos.is_empty()];
        (0..pending.len()).map(|offset|(self.turn+offset)%pending.len()).find(|&kind|pending[kind])
    }
    pub fn status(&self, state: &str) -> Value {
        let working=match self.next_work(){
            Some(0)=>json!(if self.locations.front().unwrap().gps_pending {"gps"}else{"exif"}),
            Some(1)=>json!(self.pending.front().map(|p|p.0)),
            Some(2)=>json!("video"),
            _=>Value::Null,
        };
        json!({"indexed":self.checked,"indexTotal":self.indexed_total,"exifCached":self.exif_checked,"exifTotal":self.indexed_total,"videoChecked":self.video_checked,"videoTotal":self.video_total,"videoFailed":self.video_failed,"total":self.total,"ready":self.ready,"failed":self.failed,"state":state,"working":working})
    }
    pub fn generate(&mut self, retry: &mut HashMap<String, Instant>) {
        let Some(work)=self.next_work() else {return};
        self.turn=(work+1)%3;
        if work==2 {
            let (id,hash)=self.videos.pop_front().unwrap();
            match self.catalog.index_video_similarity(&id,&hash) {
                Ok(())=>self.video_checked+=1,
                Err(error)=>{
                    self.video_failed+=1;
                    retry.insert(format!("video-{id}"),Instant::now());
                    crate::diagnostics::write("media","WARN",format_args!("Video duplicate indexing deferred: {error:#}"));
                }
            }
            return;
        }
        let locate=work==0;
        let (i, source) = if locate {
            (0, self.locations.pop_front().unwrap())
        } else if let Some(job) = self.pending.pop_front() {
            job
        } else {
            return;
        };
        let mut catalog = self.catalog.clone();
        let user = source
            .owner
            .strip_prefix("private:")
            .unwrap_or(&source.owner);
        if source.id.starts_with("shared-") {
            catalog.1 = source.owner == "Family";
            catalog.2 = Some(PhotoAccess {
                owner: source.owner.clone(),
                spaces: vec![],
                upload: String::new(),
            });
        }
        let actor = Actor {
            user: user.into(),
            admin: false,
        };
        if locate {
            let result = (|| -> Result<()> {
                // On-demand EXIF may have filled this item since the pass began.
                let db = catalog.0.db()?;
                if !source.gps_pending && db.query_row("SELECT EXISTS(SELECT 1 FROM photo_exif_cache WHERE digest=?)",[&source.hash],|r|r.get::<_,bool>(0))? {
                    return Ok(());
                }
                drop(db);
                let (original, blob, _, _, root) = catalog.media(&actor, &source.id)?;
                ensure!(blob.sha256 == source.hash, "changed media");
                let fields = self
                    .reader
                    .fields(original.try_clone()?)
                    .or_else(|_| metadata::import_fields(original))?;
                catalog.check_root(&blob.root, &root)?;
                let (_, current, _, _, _) = catalog.media(&actor, &source.id)?;
                ensure!(current.sha256 == source.hash, "changed media");
                let db = catalog.0.db()?;
                if source.gps_pending {
                    places::index(&db, &source.hash, &fields.4)?;
                } else {
                    // Preserve the finished coordinates and camera index.
                    crate::workspace::write_queue::execute(&db,
                        "INSERT OR IGNORE INTO photo_exif_cache VALUES(?,?)",
                        params![source.hash,fields.4.tags.to_string()])?;
                }
                Ok(())
            })();
            if result.is_ok() {
                self.checked += i64::from(source.gps_pending);
                self.exif_checked += i64::from(source.exif_pending);
            } else {
                retry.insert(format!("gps-{}", source.hash), Instant::now());
            }
            return;
        }
        let key = preview::cache_name(&source.hash, EDGES[i], source.heif);
        let generated = (|| -> Result<()> {
            let (original, blob, _, _, root) = catalog.media(&actor, &source.id)?;
            ensure!(blob.sha256 == source.hash, "changed media");
            let database = catalog.database_path();
            if source.paired {
                preview::cached_pair(original, &database, &source.hash)?;
            } else {
                preview::cached(original, &database, &source.hash, EDGES[i])?;
            }
            catalog.check_root(&blob.root, &root)?;
            let dir = database.parent().context("Library")?.join("photos-cache");
            for edge in &EDGES[i..=if source.paired { 1 } else { i }] {
                let key = preview::cache_name(&source.hash, *edge, source.heif);
                ensure!(
                    dir.join(&key).is_file()
                        || dir
                            .join(preview::cache_name(&source.hash, *edge, true))
                            .is_file(),
                    "not cached"
                );
            }
            Ok(())
        })();
        if generated.is_ok() {
            self.ready[i] += source.copies;
            if source.paired {
                self.ready[1] += source.copies;
            }
        } else if source.paired {
            // Retry individually after yielding. A failed large output must
            // never prevent a valid thumbnail, or vice versa.
            let single = Source {
                paired: false,
                ..source
            };
            self.pending.push_front((1, single.clone()));
            self.pending.push_front((0, single));
        } else {
            retry.insert(key, Instant::now());
            self.failed[i] += source.copies;
        }
    }
}
