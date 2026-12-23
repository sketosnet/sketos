//! Fair application-side admission to the one SQLite writer. Reads continue
//! independently in WAL mode. Hold a permit only for a database write or an
//! atomic transaction, never for decoding, hashing, or directory enumeration.
use rusqlite::{Connection, Params, Transaction, TransactionBehavior};
use std::{
    cell::RefCell,
    collections::{BTreeMap, HashMap, VecDeque},
    marker::PhantomData,
    ops::Deref,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{Arc, Condvar, Mutex, OnceLock, Weak, atomic::{AtomicU64,Ordering}},
    time::{Duration, Instant},
};

#[derive(Default)]
struct Tickets {
    next: u64,
    serving: u64,
    entries: BTreeMap<u64, Entry>,
}
#[derive(Default)]
struct Queue {
    tickets: Mutex<Tickets>,
    changed: Condvar,
}
static QUEUES: OnceLock<Mutex<HashMap<PathBuf, Weak<Queue>>>> = OnceLock::new();
// Activity polls extend this short observer lease. There is no permanent
// server log or disk traffic, and writer completion avoids the history lock
// when the Activity page is not being watched.
struct WriteHistory {
    start: Instant,
    instance: u64,
    until_ms: AtomicU64,
    entries: Mutex<VecDeque<Completed>>,
}
static HISTORY: OnceLock<WriteHistory> = OnceLock::new();
static NEXT_ID: AtomicU64 = AtomicU64::new(1);
thread_local! {
    static HELD: RefCell<HashMap<PathBuf, usize>> = RefCell::new(HashMap::new());
    static OPERATION: RefCell<Option<String>> = const { RefCell::new(None) };
}
struct Entry {
    id: u64,
    operation: String,
    source: String,
    queued: Instant,
    started: Option<Instant>,
    phase: &'static str,
}
#[derive(Clone)]
pub struct WriteStatus {
    pub id: u64,
    pub operation: String,
    pub source: String,
    pub phase: &'static str,
    pub wait_ms: u64,
    pub held_ms: u64,
}
#[derive(Clone)]
pub struct Completed {
    pub id: u64,
    pub at: u64,
    pub operation: String,
    pub source: String,
    pub wait_ms: u64,
    pub held_ms: u64,
}
#[derive(Default)]
pub struct QueueStatus {
    pub instance: u64,
    pub active: Vec<WriteStatus>,
    pub waiting: Vec<WriteStatus>,
    pub waiting_count: usize,
    pub recent: Vec<Completed>,
}
fn millis(duration: Duration) -> u64 {
    duration.as_millis().min(u64::MAX as u128) as u64
}
/// Record the request or job category without storing its private payload.
pub struct OperationContext {
    previous: Option<String>,
    _local: PhantomData<Rc<()>>,
}
pub fn operation(name: impl Into<String>) -> OperationContext {
    let previous = OPERATION.with(|operation| operation.replace(Some(name.into())));
    OperationContext {
        previous,
        _local: PhantomData,
    }
}
impl Drop for OperationContext {
    fn drop(&mut self) {
        OPERATION.with(|operation| operation.replace(self.previous.take()));
    }
}
fn current_operation(file: &str) -> String {
    OPERATION
        .with(|operation| operation.borrow().clone())
        .unwrap_or_else(|| {
            match file {
                "photo_batch.rs" | "photo_import.rs" => "Photos · Scan",
                "photo_jobs.rs" => "Photos · Job checkpoint",
                "photos_places.rs" | "photos_metadata.rs" => "Photos · Metadata",
                "music.rs" => "Music · Library change",
                "music_organizer.rs" => "Music · Organize originals",
                "large_files.rs" => "Files · Transfer or metadata",
                "storage.rs" | "migration.rs" => "Library · Storage settings",
                _ => "Library operation",
            }
            .to_owned()
        })
}

pub struct Permit {
    key: PathBuf,
    queue: Arc<Queue>,
    // Reentrant permits belong to a single worker thread.
    _local: PhantomData<Rc<()>>,
}

#[track_caller]
pub fn reserve(path: &Path) -> Permit {
    let key = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let queue = {
        let mut queues = QUEUES
            .get_or_init(Default::default)
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        queues.retain(|_, q| q.strong_count() != 0);
        if let Some(queue) = queues.get(&key).and_then(Weak::upgrade) {
            queue
        } else {
            let queue = Arc::new(Queue::default());
            queues.insert(key.clone(), Arc::downgrade(&queue));
            queue
        }
    };
    let nested = HELD.with(|held| {
        let mut held = held.borrow_mut();
        let count = held.entry(key.clone()).or_default();
        *count += 1;
        *count > 1
    });
    if !nested {
        let mut tickets = queue.tickets.lock().unwrap_or_else(|e| e.into_inner());
        let ticket = tickets.next;
        tickets.next = tickets.next.wrapping_add(1);
        let location = std::panic::Location::caller();
        let file = Path::new(location.file())
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("library");
        tickets.entries.insert(
            ticket,
            Entry {
                id: NEXT_ID.fetch_add(1,Ordering::Relaxed),
                operation: current_operation(file),
                source: format!("{file}:{}", location.line()),
                queued: Instant::now(),
                started: None,
                phase: "Waiting",
            },
        );
        while tickets.serving != ticket {
            tickets = queue
                .changed
                .wait(tickets)
                .unwrap_or_else(|e| e.into_inner());
        }
        if let Some(entry) = tickets.entries.get_mut(&ticket) {
            entry.started = Some(Instant::now());
            entry.phase = "Reserved";
        }
    }
    Permit {
        key,
        queue,
        _local: PhantomData,
    }
}
/// Number of writers waiting behind an admitted transaction.
pub fn pending() -> u64 {
    let queues: Vec<_> = QUEUES
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .values()
        .filter_map(Weak::upgrade)
        .collect();
    queues
        .iter()
        .map(|queue| {
            let tickets = queue.tickets.lock().unwrap_or_else(|e| e.into_inner());
            tickets.next.wrapping_sub(tickets.serving).saturating_sub(1)
        })
        .sum()
}
impl Permit {
    fn phase(&self, phase: &'static str) {
        let mut tickets = self.queue.tickets.lock().unwrap_or_else(|e| e.into_inner());
        let serving = tickets.serving;
        if let Some(entry) = tickets.entries.get_mut(&serving) {
            entry.phase = phase;
        }
    }
}
/// A snapshot of the in-memory admission queue: no SQLite calls or disk writes.
pub fn status() -> QueueStatus {
    let queues: Vec<_> = QUEUES
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .values()
        .filter_map(Weak::upgrade)
        .collect();
    let now = Instant::now();
    let mut result = QueueStatus::default();
    for queue in queues {
        let tickets = queue.tickets.lock().unwrap_or_else(|e| e.into_inner());
        for entry in tickets.entries.values() {
            let value = WriteStatus {
                id: entry.id,
                operation: entry.operation.clone(),
                source: entry.source.clone(),
                phase: entry.phase,
                wait_ms: millis(
                    entry
                        .started
                        .unwrap_or(now)
                        .saturating_duration_since(entry.queued),
                ),
                held_ms: entry
                    .started
                    .map_or(0, |at| millis(now.saturating_duration_since(at))),
            };
            if entry.started.is_some() {
                result.active.push(value);
            } else {
                result.waiting_count += 1;
                result.waiting.push(value);
            }
        }
    }
    result
        .waiting
        .sort_by_key(|entry| std::cmp::Reverse(entry.wait_ms));
    result.waiting.truncate(50);
    let history = HISTORY.get_or_init(||WriteHistory {start:Instant::now(),instance:crate::core::now(),until_ms:AtomicU64::new(0),entries:Mutex::new(VecDeque::new())});
    let elapsed=millis(history.start.elapsed());
    let mut recent=history.entries.lock().unwrap_or_else(|e|e.into_inner());
    if history.until_ms.load(Ordering::Relaxed)<elapsed {recent.clear();}
    history.until_ms.store(elapsed.saturating_add(8000),Ordering::Relaxed);
    result.instance=history.instance;
    result.recent=recent.iter().cloned().collect();
    result
}

impl Drop for Permit {
    fn drop(&mut self) {
        let last = HELD.with(|held| {
            let mut held = held.borrow_mut();
            let count = held.get_mut(&self.key).expect("write permit");
            *count -= 1;
            if *count == 0 {
                held.remove(&self.key);
                true
            } else {
                false
            }
        });
        if last {
            let entry = {
                let mut tickets = self.queue.tickets.lock().unwrap_or_else(|e| e.into_inner());
                let serving = tickets.serving;
                let entry = tickets.entries.remove(&serving);
                tickets.serving = tickets.serving.wrapping_add(1);
                self.queue.changed.notify_all();
                entry
            };
            if let Some(entry) = entry
                && let Some(started) = entry.started
            {
                let now = Instant::now();
                let held_ms = millis(now.saturating_duration_since(started));
                let wait_ms = millis(started.saturating_duration_since(entry.queued));
                if let Some(history)=HISTORY.get() && millis(history.start.elapsed())<history.until_ms.load(Ordering::Relaxed) {
                    let mut recent=history.entries.lock().unwrap_or_else(|e|e.into_inner());
                    recent.push_back(Completed {id:entry.id,at:crate::core::now(),operation:entry.operation,source:entry.source,held_ms,wait_ms});
                    if recent.len()>512 {recent.pop_front();}
                }
            }
        }
    }
}

#[track_caller]
fn reserve_connection(db: &Connection) -> Permit {
    reserve(Path::new(db.path().unwrap_or_default()))
}

/// Drop order matters: commit or roll back SQLite before releasing admission.
pub(crate) struct WriteTransaction<'a> {
    transaction: Transaction<'a>,
    _permit: Permit,
}
impl<'a> Deref for WriteTransaction<'a> {
    type Target = Transaction<'a>;
    fn deref(&self) -> &Self::Target {
        &self.transaction
    }
}
impl WriteTransaction<'_> {
    pub(crate) fn phase(&self, phase: &'static str) {
        self._permit.phase(phase);
    }
    #[cfg(test)]
    pub fn rollback(self) -> rusqlite::Result<()> {
        let Self {
            transaction,
            _permit,
        } = self;
        transaction.rollback()?;
        drop(_permit);
        Ok(())
    }
    pub fn commit(self) -> rusqlite::Result<()> {
        let Self {
            transaction,
            _permit,
        } = self;
        _permit.phase("Committing");
        transaction.commit()?;
        _permit.phase("Finishing request");
        drop(_permit);
        Ok(())
    }
}
#[track_caller]
pub(crate) fn transaction(db: &Connection) -> rusqlite::Result<WriteTransaction<'_>> {
    let permit = reserve_connection(db);
    permit.phase("Opening transaction");
    let transaction = Transaction::new_unchecked(db, TransactionBehavior::Immediate)?;
    permit.phase("Applying changes");
    Ok(WriteTransaction {
        transaction,
        _permit: permit,
    })
}
#[track_caller]
pub(crate) fn execute(db: &Connection, sql: &str, params: impl Params) -> rusqlite::Result<usize> {
    // Helpers are also called from inside already-queued transactions.
    if !db.is_autocommit() {
        return db.execute(sql, params);
    }
    let permit = reserve_connection(db);
    permit.phase("Executing statement");
    db.execute(sql, params)
}
#[track_caller]
pub(crate) fn execute_batch(db: &Connection, sql: &str) -> rusqlite::Result<()> {
    if !db.is_autocommit() {
        return db.execute_batch(sql);
    }
    let permit = reserve_connection(db);
    permit.phase("Executing statements");
    db.execute_batch(sql)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn writers_enter_in_ticket_order_and_reads_keep_their_snapshot() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("queue.sqlite");
        let db = Connection::open(&path)?;
        db.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE events(value INTEGER)")?;
        let mut reader = Connection::open(&path)?;
        let snapshot = reader.transaction()?;
        assert_eq!(
            snapshot.query_row("SELECT count(*) FROM events", [], |r| r.get::<_, i64>(0))?,
            0
        );
        let _scan = operation("Fixture scan");
        let first = transaction(&db)?;
        let mut threads = Vec::new();
        for n in 1..=3u64 {
            let path = path.clone();
            threads.push(std::thread::spawn(move || -> anyhow::Result<()> {
                let _edit = operation(format!("Fixture track edit {n}"));
                let db = Connection::open(path)?;
                let tx = transaction(&db)?;
                tx.execute("INSERT INTO events VALUES(?)", [n as i64])?;
                tx.commit()?;
                Ok(())
            }));
            // Observe admission rather than depend on thread scheduling.
            let start = std::time::Instant::now();
            loop {
                assert!(
                    start.elapsed() < std::time::Duration::from_secs(5),
                    "writer did not join queue"
                );
                if first._permit.queue.tickets.lock().unwrap().next == n + 1 {
                    break;
                }
                std::thread::yield_now();
            }
        }
        let queue = status();
        assert!(queue.active.iter().any(|entry|entry.operation=="Fixture scan" && entry.phase=="Applying changes"));
        let edits = queue
            .waiting
            .iter()
            .filter(|entry| entry.operation.starts_with("Fixture track edit"))
            .collect::<Vec<_>>();
        assert_eq!(edits.len(), 3);
        assert_eq!(edits[0].operation, "Fixture track edit 1");
        std::thread::sleep(Duration::from_millis(1050));
        first.commit()?;
        assert!(
            status()
                .recent
                .iter()
                .any(|entry| entry.operation == "Fixture scan" && entry.held_ms >= 1000)
        );
        for t in threads {
            t.join().unwrap()?;
        }
        let logged=status();
        assert_eq!(logged.recent.iter().filter(|entry|entry.operation.starts_with("Fixture track edit")).count(),3);
        assert!(logged.recent.iter().filter(|entry|entry.operation.starts_with("Fixture track edit")).all(|entry|entry.at>0));
        assert_eq!(
            snapshot.query_row("SELECT count(*) FROM events", [], |r| r.get::<_, i64>(0))?,
            0
        );
        snapshot.commit()?;
        let values = db
            .prepare("SELECT value FROM events ORDER BY rowid")?
            .query_map([], |r| r.get::<_, i64>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        assert_eq!(values, vec![1, 2, 3]);
        Ok(())
    }
}
