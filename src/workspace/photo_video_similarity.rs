//! Video duplicate suggestions use multiple orientation-correct frames and
//! similar running times. Their samples never enter the still-image matcher.
use super::*;
use std::{
    process::{Command, Stdio},
    time::{Duration, Instant},
};

const EDGE: usize = 24;
const FRAME_BYTES: usize = EDGE * EDGE * 3;
const FRACTIONS: [f64; 5] = [0.1, 0.3, 0.5, 0.7, 0.9];
const FORMAT_WHITELIST: &str = "mov,mp4,m4a,3gp,3g2,mj2,matroska,webm,avi";

struct VideoSample {
    duration_ms: i64,
    has_audio: bool,
    pixels: Vec<u8>,
}

// Inherit the already-open seekable original. Limit the subprocess, its
// allocations and output, and never construct a command from a media pathname.
fn capture(mut command: Command, mut original: File, limit: u64) -> Result<Vec<u8>> {
    original.rewind()?;
    let mut output = tempfile::tempfile()?;
    let mut child = command
        .stdin(Stdio::from(original))
        .stdout(Stdio::from(output.try_clone()?))
        .stderr(Stdio::null())
        .spawn()?;
    let started = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            ensure!(status.success(), "Video frame could not be decoded");
            break;
        }
        if started.elapsed() >= Duration::from_secs(15) || output.metadata()?.len() > limit {
            let _ = child.kill();
            let _ = child.wait();
            anyhow::bail!("Video sample exceeded its time or output limit");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    ensure!(output.metadata()?.len() <= limit, "Video sample too large");
    output.rewind()?;
    let mut bytes = Vec::new();
    output.read_to_end(&mut bytes)?;
    Ok(bytes)
}

fn video_sample(original: &File) -> Result<VideoSample> {
    let mut probe = crate::workspace::media_command("ffprobe");
    probe.args([
        "-v",
        "error",
        "-protocol_whitelist",
        "file,pipe",
        "-format_whitelist",
        FORMAT_WHITELIST,
        "-max_alloc",
        "67108864",
        "-show_entries",
        "format=duration:stream=codec_type,duration:stream_disposition=attached_pic",
        "-of",
        "json",
        "/dev/fd/0",
    ]);
    let info: Value = serde_json::from_slice(&capture(probe, original.try_clone()?, 64 * 1024)?)?;
    let streams = info["streams"].as_array().context("Video has no streams")?;
    let video = streams
        .iter()
        .find(|stream| {
            stream["codec_type"] == "video"
                && stream["disposition"]["attached_pic"].as_i64().unwrap_or(0) == 0
        })
        .context("No moving image stream")?;
    let duration = |value: &Value| {
        value
            .as_f64()
            .or_else(|| value.as_str()?.parse::<f64>().ok())
            .filter(|value| value.is_finite() && *value > 0.0)
    };
    let seconds = duration(&video["duration"])
        .or_else(|| duration(&info["format"]["duration"]))
        .context("Video running time unavailable")?;
    ensure!(
        seconds <= 7.0 * 24.0 * 3600.0,
        "Video running time exceeds sample limit"
    );
    let mut pixels = Vec::with_capacity(FRACTIONS.len() * FRAME_BYTES);
    for fraction in FRACTIONS {
        let mut command = crate::workspace::media_command("ffmpeg");
        command
            .args([
                "-nostdin",
                "-hide_banner",
                "-loglevel",
                "error",
                "-protocol_whitelist",
                "file,pipe",
                "-format_whitelist",
                FORMAT_WHITELIST,
                "-max_alloc",
                "67108864",
                "-threads",
                "1",
                "-filter_threads",
                "1",
                "-ss",
            ])
            .arg(format!("{:.6}", seconds * fraction))
            .args([
                "-i",
                "/dev/fd/0",
                "-map",
                "0:V:0",
                "-frames:v",
                "1",
                "-an",
                "-sn",
                "-dn",
                "-vf",
            ])
            .arg(format!("scale={EDGE}:{EDGE}:flags=area,format=rgb24"))
            .args(["-threads", "1", "-f", "rawvideo", "pipe:1"]);
        let frame = capture(command, original.try_clone()?, FRAME_BYTES as u64)?;
        ensure!(frame.len() == FRAME_BYTES, "Video sample incomplete");
        pixels.extend(frame);
    }
    Ok(VideoSample {
        duration_ms: (seconds * 1000.0).round().max(1.0) as i64,
        has_audio: streams.iter().any(|stream| stream["codec_type"] == "audio"),
        pixels,
    })
}

fn tolerance(duration_ms: i64) -> i64 {
    (duration_ms / 100).clamp(125, 750)
}

// Every sampled frame must be close: a matching intro or poster is not enough.
fn distance(lhs: &[u8], rhs: &[u8]) -> Option<u32> {
    if lhs.len() != FRAME_BYTES * FRACTIONS.len() || lhs.len() != rhs.len() {
        return None;
    }
    let mut total = 0;
    for (a, b) in lhs
        .chunks_exact(FRAME_BYTES)
        .zip(rhs.chunks_exact(FRAME_BYTES))
    {
        let delta: u32 = a
            .iter()
            .zip(b)
            .map(|(a, b)| u32::from(a.abs_diff(*b)))
            .sum();
        if delta > FRAME_BYTES as u32 * 8 {
            return None;
        }
        total += delta;
    }
    Some(total)
}

fn find_video_group(db: &Connection, id: &str, sample: &VideoSample) -> Result<Option<String>> {
    let mut query = db.prepare("SELECT v.grp,v.pixels FROM shared_video_checks c
        JOIN shared_visual v ON v.photo=c.photo JOIN shared_visual_videos p ON p.id=c.photo AND p.digest=c.digest
        WHERE c.duration_ms BETWEEN ?1 AND ?2 AND v.reviewed=0 AND c.photo<>?3")?;
    let delta = tolerance(sample.duration_ms);
    let mut rows = query.query(params![
        sample.duration_ms - delta,
        sample.duration_ms + delta,
        id
    ])?;
    let mut best = None;
    let mut best_distance = u32::MAX;
    let mut members = db.prepare("SELECT c.duration_ms,v.pixels FROM shared_visual v
        JOIN shared_video_checks c ON c.photo=v.photo JOIN shared_visual_videos p ON p.id=c.photo AND p.digest=c.digest
        WHERE v.grp=? AND v.reviewed=0")?;
    let mut evaluated = std::collections::HashSet::new();
    while let Some(row) = rows.next()? {
        let Some(d) = distance(&sample.pixels, row.get_ref(1)?.as_blob()?) else {
            continue;
        };
        if d >= best_distance {
            continue;
        }
        let group = row.get::<_, String>(0)?;
        if !evaluated.insert(group.clone()) {
            continue;
        }
        // All eligible members must agree with the new clip, preventing a
        // chain of weak pairwise matches from growing into a mixed group.
        let mut others = members.query([&group])?;
        let mut compatible = true;
        let mut worst = d;
        while let Some(other) = others.next()? {
            let duration = other.get::<_, i64>(0)?;
            if duration.abs_diff(sample.duration_ms) > delta.min(tolerance(duration)) as u64 {
                compatible = false;
                break;
            }
            let Some(d) = distance(&sample.pixels, other.get_ref(1)?.as_blob()?) else {
                compatible = false;
                break;
            };
            worst = worst.max(d);
        }
        if compatible && worst < best_distance {
            best_distance = worst;
            best = Some(group);
        }
    }
    Ok(best)
}

impl Catalog {
    pub(in crate::workspace::photos) fn index_video_similarity(
        &self,
        id: &str,
        hash: &str,
    ) -> Result<()> {
        let db = self.0.db()?;
        if db.query_row(
            "SELECT EXISTS(SELECT 1 FROM shared_video_checks WHERE photo=? AND digest=?)",
            params![id, hash],
            |r| r.get::<_, bool>(0),
        )? {
            return Ok(());
        }
        let catalog = self.clone().with_shared_albums(true);
        let (file, blob, _, _, root) = catalog.shared_media(id)?;
        ensure!(blob.sha256 == hash, "Changed video");
        let before = stamp(&file)?;
        let sample = video_sample(&file)?;
        ensure!(stamp(&file)? == before, "Changed video");
        catalog.check_root(&blob.root, &root)?;
        let group = find_video_group(&db, id, &sample)?;
        let _operation =
            crate::workspace::write_queue::operation("Photos · Save video duplicate suggestion");
        let tx = crate::workspace::write_queue::transaction(&db)?;
        ensure!(tx.query_row("SELECT EXISTS(SELECT 1 FROM shared_visual_videos p JOIN photo_shared s USING(id) WHERE p.id=? AND p.digest=? AND s.stamp=?)",params![id,hash,before],|r|r.get::<_,bool>(0))?, "Video changed before indexing");
        if tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM shared_video_checks WHERE photo=? AND digest=?)",
            params![id, hash],
            |r| r.get::<_, bool>(0),
        )? {
            return Ok(());
        }
        let mean =
            sample.pixels.iter().map(|&v| i64::from(v)).sum::<i64>() / sample.pixels.len() as i64;
        // A concurrent review can dissolve the chosen group while decoding.
        // Fall back to a new singleton if eligible members no longer exist.
        tx.execute("INSERT OR REPLACE INTO shared_visual(photo,mean,pixels,grp,reviewed)
            VALUES(?1,?2,?3,coalesce((SELECT v.grp FROM shared_visual v JOIN shared_visual_videos p ON p.id=v.photo WHERE v.grp=?4 AND v.reviewed=0 LIMIT 1),?1),0)",params![id,mean,sample.pixels,group])?;
        tx.execute(
            "INSERT OR REPLACE INTO shared_video_checks VALUES(?,?,?,?)",
            params![id, hash, sample.duration_ms, sample.has_audio],
        )?;
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reencoded_movies_are_reviewable_but_different_endings_are_not() -> Result<()> {
        for tool in ["ffmpeg", "ffprobe"] {
            if Command::new(tool).arg("-version").output().is_err() {
                return Ok(());
            }
        }
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("core");
        Core::initialize(&path)?;
        let mut core = Core::open(&path)?;
        core.claim("Fixture", "alex", &core::token()?)?;
        let mut ws = Workspace::open(&core)?;
        ws.enabled.insert(App::Photos);
        ws.save(&core)?;
        let catalog = Catalog::open(&core)?.with_shared_albums(true);
        let (_, folder) = catalog.photo_root()?;
        let media = path.join("Data/Photos");
        let make = |args: &[&str], name: &str| -> Result<()> {
            let status = Command::new("ffmpeg")
                .args(["-nostdin", "-v", "error", "-y"])
                .args(args)
                .args(["-c:v", "mpeg4", "-q:v", "3", "-threads", "1"])
                .arg(media.join(name))
                .status()?;
            ensure!(status.success(), "Video fixture could not be created");
            Ok(())
        };
        make(
            &[
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=160x120:rate=10:duration=2",
            ],
            "a.mp4",
        )?;
        let input = media.join("a.mp4");
        let input = input.to_str().unwrap();
        make(&["-i", input, "-vf", "scale=320:240"], "b.mp4")?;
        make(
            &[
                "-i",
                input,
                "-vf",
                "drawbox=x=0:y=0:w=iw:h=ih:color=red:t=fill:enable='gte(t,0.6)'",
            ],
            "c.mp4",
        )?;
        make(
            &[
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=160x120:rate=10:duration=4",
            ],
            "d.mp4",
        )?;
        let db = catalog.0.db()?;
        for (id, name) in [
            ("shared-a", "a.mp4"),
            ("shared-b", "b.mp4"),
            ("shared-c", "c.mp4"),
            ("shared-d", "d.mp4"),
        ] {
            let mut file = open_file(&folder, name, false, false)?;
            let hash = digest(&mut file)?;
            crate::workspace::write_queue::execute(
                &db,
                "INSERT INTO photo_shared(id,path,source,captured,stamp,digest,kind,space) VALUES(?1,?2,?2,'2026-01-01',?3,?4,'video','Family')",
                params![id, name, stamp(&file)?, hash],
            )?;
            catalog.index_video_similarity(id, &hash)?;
        }
        assert_eq!(catalog.shared_page("", "similar", "")?["total"], 2);
        let group = catalog.similar("shared-a")?;
        assert_eq!(group["items"].as_array().unwrap().len(), 2);
        assert_eq!(group["items"][1]["kind"], "video");
        let expected = vec!["shared-a".to_owned(), "shared-b".to_owned()];
        let receipt = catalog.review_similar("shared-a", &expected, &expected[..1])?;
        assert_eq!(catalog.shared_page("", "similar", "")?["total"], 0);
        catalog.undo_similar_review(receipt["undo"].as_str().unwrap())?;
        assert_eq!(catalog.shared_page("", "similar", "")?["total"], 2);
        let result = catalog
            .coverage(&mut std::collections::HashMap::new())?
            .status("idle");
        assert_eq!(result["videoTotal"], 4);
        assert_eq!(result["videoChecked"], 4);
        Ok(())
    }
    #[test]
    fn video_distance_requires_each_frame_and_excludes_still_samples() {
        let sample = vec![90; FRAME_BYTES * FRACTIONS.len()];
        assert!(distance(&sample, &vec![94; sample.len()]).is_some());
        let mut edited = sample.clone();
        edited[FRAME_BYTES * 3..FRAME_BYTES * 4].fill(140);
        assert!(distance(&sample, &edited).is_none());
        assert!(distance(&sample, &[90; SAMPLE_BYTES]).is_none());
    }
}
