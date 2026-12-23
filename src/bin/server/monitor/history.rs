//! Bounded, disposable host statistics. No process names, paths or account data.
use anyhow::{Result, ensure};
use rusqlite::{Connection, OpenFlags, params};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, VecDeque},
    path::Path,
};

const MIN: u64 = 60_000;
const HOUR: u64 = 60 * MIN;
const DAY: u64 = 24 * HOUR;
const MONTH: u64 = 30 * DAY;
pub const STEP: u64 = 5000;

// CPU %, memory %, receive/s, send/s, read/s, write/s, operations/s, ms/operation, I/O wait %, busiest disk %.
const METRICS: usize = 10;
#[derive(Clone, Copy, Serialize, Debug)]
pub struct Point(pub u64, pub [Option<f64>; METRICS]);

#[derive(Clone, Default, Serialize, Deserialize)]
struct Bucket {
    #[serde(deserialize_with = "read_metrics")]
    sums: [f64; METRICS],
    #[serde(deserialize_with = "read_metrics")]
    counts: [u32; METRICS],
}
// Older history buckets contain eight metrics. Zero counts leave the new
// metrics absent from historical charts until they have actually been sampled.
fn read_metrics<'de, D, T>(deserializer: D) -> std::result::Result<[T; METRICS], D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de> + Copy + Default,
{
    let old = Vec::<T>::deserialize(deserializer)?;
    if !matches!(old.len(), 8 | METRICS) {
        return Err(serde::de::Error::custom("invalid metric count"));
    }
    let mut values = [T::default(); METRICS];
    values[..old.len()].copy_from_slice(&old);
    Ok(values)
}
impl Bucket {
    fn push(&mut self, point: &Point) {
        for (i, value) in point.1.iter().enumerate() {
            if let Some(v) = value.filter(|x| x.is_finite()) {
                self.sums[i] += v;
                self.counts[i] += 1;
            }
        }
    }
    fn point(&self, t: u64) -> Point {
        Point(
            t,
            std::array::from_fn(|i| {
                (self.counts[i] != 0).then(|| self.sums[i] / self.counts[i] as f64)
            }),
        )
    }
}

#[derive(Default)]
pub struct Timeline {
    live: VecDeque<Point>,
    minutes: BTreeMap<u64, Bucket>,
    hours: BTreeMap<u64, Bucket>,
    last_write: Option<u64>,
    pub persistent: bool,
}

impl Timeline {
    pub fn open(root: &Path, now: u64) -> Result<(Self, Connection)> {
        // macOS exposes its temporary directory via /var -> /private/var.
        // Resolve only the directory. Metrics are the only in-place database.
        let path = root.canonicalize()?.join("metrics.sqlite");
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            match path.symlink_metadata() {
                Ok(m) => ensure!(m.is_file() && m.nlink() == 1, "unsafe metrics file"),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
                Err(e) => return Err(e.into()),
            }
        }
        let db = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_NOFOLLOW
                | OpenFlags::SQLITE_OPEN_READ_WRITE
                | OpenFlags::SQLITE_OPEN_CREATE,
        )?;
        db.execute_batch(
            "PRAGMA trusted_schema=OFF;
            PRAGMA journal_mode=MEMORY;
            PRAGMA cache_size=-256;
            CREATE TABLE IF NOT EXISTS history_v1 (
                step INTEGER NOT NULL, slot INTEGER NOT NULL, stamp INTEGER NOT NULL,
                data TEXT NOT NULL, PRIMARY KEY(step,slot)
            ) WITHOUT ROWID;",
        )?;
        let mut data = Self::default();
        {
            let mut q=db.prepare("SELECT step,stamp,data FROM history_v1 WHERE stamp <= ?1 AND length(data) < 2048 LIMIT 2160")?;
            let mut rows = q.query([i64::try_from(now)?])?;
            while let Some(row) = rows.next()? {
                let step = u64::try_from(row.get::<_, i64>(0)?)?;
                let stamp = u64::try_from(row.get::<_, i64>(1)?)?;
                let bucket: Bucket = serde_json::from_str(row.get_ref(2)?.as_str()?)?;
                ensure!(
                    bucket.counts.iter().all(|&n| n < 1_000_000),
                    "invalid history"
                );
                match step {
                    MIN if now - stamp < DAY => {
                        data.minutes.insert(stamp, bucket);
                    }
                    HOUR if now - stamp < MONTH => {
                        data.hours.insert(stamp, bucket);
                    }
                    _ => {}
                }
            }
        }
        data.persistent = true;
        Ok((data, db))
    }

    pub fn add(&mut self, p: Point) -> Option<Pending> {
        let t = p.0;
        let m = t / MIN * MIN;
        let h = t / HOUR * HOUR;
        if self.live.back().is_some_and(|last| last.0 >= t) {
            self.live.clear();
            self.minutes.retain(|&key, _| key < m);
            self.hours.retain(|&key, _| key < h);
            self.last_write = None;
        }
        self.live.push_back(p);
        while self.live.len() > 180
            || self
                .live
                .front()
                .is_some_and(|first| t - first.0 >= 15 * MIN)
        {
            self.live.pop_front();
        }
        let mut writes = Vec::new();
        if self.last_write != Some(m) {
            // Save the previous completed minute and hour together, outside the reader lock.
            if let Some(prev) = self.last_write {
                if let Some(bucket) = self.minutes.get(&prev) {
                    writes.push((MIN, prev, bucket.clone()));
                }
                let prev_hour = prev / HOUR * HOUR;
                if let Some(bucket) = self.hours.get(&prev_hour) {
                    writes.push((HOUR, prev_hour, bucket.clone()));
                }
            }
            self.minutes.retain(|&key, _| t - key < DAY);
            self.hours.retain(|&key, _| t - key < MONTH);
            self.last_write = Some(m);
        }
        self.minutes.entry(m).or_default().push(&p);
        self.hours.entry(h).or_default().push(&p);
        (!writes.is_empty()).then_some(Pending(writes))
    }

    pub fn points(&self, period: &str) -> Option<(u64, Vec<Point>)> {
        let (source, step, span) = match period {
            "" | "live" => return Some((STEP, self.live.iter().copied().collect())),
            "hour" => (&self.minutes, MIN, HOUR),
            "day" => (&self.minutes, 10 * MIN, DAY),
            "month" => (&self.hours, 4 * HOUR, MONTH),
            _ => return None,
        };
        let now = self.live.back().map(|p| p.0).unwrap_or_default();
        let mut chart = BTreeMap::<u64, Bucket>::new();
        for (&t, bucket) in source.range(now.saturating_sub(span)..=now) {
            let output = chart.entry(t / step * step).or_default();
            for i in 0..METRICS {
                output.counts[i] += bucket.counts[i];
                output.sums[i] += bucket.sums[i];
            }
        }
        Some((step, chart.into_iter().map(|(t, b)| b.point(t)).collect()))
    }
}

pub struct Pending(Vec<(u64, u64, Bucket)>);
impl Pending {
    pub fn save(self, db: &mut Connection) -> Result<()> {
        let tx = db.transaction()?;
        for (step, t, b) in self.0 {
            let max = if step == MIN { DAY } else { MONTH };
            tx.execute(
                "INSERT OR REPLACE INTO history_v1 VALUES (?1,?2,?3,?4)",
                params![
                    step as i64,
                    ((t % max) / step) as i64,
                    i64::try_from(t)?,
                    serde_json::to_string(&b)?
                ],
            )?;
            tx.execute(
                "DELETE FROM history_v1 WHERE step=?1 AND (stamp<=?2 OR stamp>?3)",
                params![step as i64, t.saturating_sub(max) as i64, t as i64],
            )?;
        }
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn previous_history_keeps_missing_io_metrics() -> Result<()> {
        let bucket: Bucket = serde_json::from_str(r#"{"sums":[20,0,0,0,0,0,0,0],"counts":[1,0,0,0,0,0,0,0]}"#)?;
        assert_eq!(bucket.point(0).1[0], Some(20.0));
        assert_eq!(bucket.point(0).1[8..], [None, None]);
        Ok(())
    }

    #[test]
    fn missing_samples_gaps_and_clock_changes_are_not_zeroes() {
        let mut h = Timeline::default();
        let t = 2 * MONTH;
        for i in 0..250 {
            let mut values = [None; METRICS];
            if i % 2 == 0 {
                values[0] = Some(60.0);
            }
            h.add(Point(t + i * STEP, values));
        }
        assert_eq!(h.live.len(), 180);
        let (_, points) = h.points("hour").unwrap();
        assert_eq!(points[0].1[0], Some(60.0));
        assert_eq!(points[0].1[1], None);
        h.add(Point(t + MONTH + HOUR, [None; METRICS]));
        assert_eq!(h.points("month").unwrap().1.len(), 1);
        h.add(Point(t, [Some(10.0); METRICS]));
        assert_eq!(h.live.len(), 1);
        assert_eq!(h.points("hour").unwrap().1.len(), 1);
        assert!(h.points("forever").is_none());
    }

    #[test]
    fn closed_buckets_survive_restarts_and_expire() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let t = 2 * MONTH;
        let (mut h, mut db) = Timeline::open(dir.path(), t)?;
        h.add(Point(t, [Some(10.0); METRICS]));
        h.add(Point(t + STEP, [Some(30.0); METRICS]));
        h.add(Point(t + MIN, [None; METRICS])).unwrap().save(&mut db)?;
        drop(db);
        let (mut h, _db) = Timeline::open(dir.path(), t + MIN)?;
        h.add(Point(t + MIN, [Some(80.0); METRICS]));
        assert_eq!(h.points("hour").unwrap().1[0].1[0], Some(20.0));
        assert_eq!(h.points("month").unwrap().1[0].1[0], Some(40.0));
        let (h, _db) = Timeline::open(dir.path(), t + MONTH + 1)?;
        assert!(h.hours.is_empty() && h.minutes.is_empty());
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn linked_parent_is_supported_but_linked_database_is_rejected() -> Result<()> {
        use std::os::unix::fs::symlink;
        let d = tempfile::tempdir()?;
        let parent = d.path().join("real");
        std::fs::create_dir(&parent)?;
        let alias = d.path().join("alias");
        symlink(&parent, &alias)?;
        drop(Timeline::open(&alias, 0)?);
        let target = parent.join("metrics.sqlite");
        let original = parent.join("original");
        std::fs::rename(&target, &original)?;
        symlink(&original, &target)?;
        assert!(Timeline::open(&alias, 0).is_err());
        std::fs::remove_file(&target)?;
        let outside = d.path().join("empty");
        std::fs::write(&outside, [])?;
        std::fs::hard_link(&outside, &target)?;
        assert!(Timeline::open(&alias, 0).is_err());
        assert_eq!(outside.metadata()?.len(), 0);
        Ok(())
    }
}
