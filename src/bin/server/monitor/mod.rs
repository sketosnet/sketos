//! Read-only host probes run outside the administration lock and refresh one shared cache.
mod history;
mod storage;

use hearth::core::now;
use history::{Point, STEP, Timeline};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, Weak,
        mpsc::{RecvTimeoutError, SyncSender, sync_channel},
    },
    thread,
    time::{Duration, Instant},
};
use storage::Counters;
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System};

#[derive(Default)]
struct Cache {
    latest: Value,
    history: Timeline,
    inventory: Value,
}

pub struct Monitor {
    data: Arc<Mutex<Cache>>,
    scan: SyncSender<()>,
}

impl Monitor {
    pub fn start(root: PathBuf, restricted: bool) -> Self {
        let data = Arc::new(Mutex::new(Cache::default()));
        let stats = Arc::downgrade(&data);
        let disk = Arc::downgrade(&data);
        let dir = root.clone();
        let instance = std::fs::read(root.join("instance")).unwrap_or_default();
        let (scan, requests) = sync_channel(1);
        // Losing a probe must not prevent setup, access management or recovery.
        if thread::Builder::new()
            .name("host-stats".into())
            .spawn(move || collect(stats, &dir, restricted))
            .is_err()
        {
            hearth::diagnostics::write(
                "storage",
                "WARN",
                format_args!("Host statistics unavailable"),
            );
        }
        if thread::Builder::new()
            .name("storage-inventory".into())
            .spawn(move || {
                loop {
                    let next = if restricted {
                        storage::local_capacity(&root)
                    } else {
                        storage::discover(&root, &instance)
                    };
                    let Some(cache) = disk.upgrade() else { return };
                    if let Ok(mut state) = cache.lock() {
                        state.inventory = next;
                    }
                    drop(cache);
                    if matches!(
                        requests.recv_timeout(Duration::from_secs(60)),
                        Err(RecvTimeoutError::Disconnected)
                    ) {
                        break;
                    }
                    // Coalesce repeated clicks and bound the frequency of host enumeration.
                    thread::sleep(Duration::from_secs(2));
                    while requests.try_recv().is_ok() {}
                }
            })
            .is_err()
        {
            hearth::diagnostics::write(
                "storage",
                "WARN",
                format_args!("Storage inventory unavailable"),
            );
        }
        Self { data, scan }
    }

    pub fn inventory(&self, rescan: bool) -> Value {
        let inventory = self
            .data
            .lock()
            .ok()
            .map(|v| v.inventory.clone())
            .unwrap_or_default();
        if rescan {
            let _ = self.scan.try_send(());
        }
        inventory
    }

    pub fn view(&self, period: &str) -> Option<Value> {
        let cache = self.data.lock().ok()?;
        let (step, points) = cache.history.points(period)?;
        let persistent = cache.history.persistent;
        let latest = cache.latest.clone();
        drop(cache);
        Some(
            json!({"sample":latest,"step":step,"points":points,"persistent":persistent,"now":now()}),
        )
    }
}

fn collect(shared: Weak<Mutex<Cache>>, root: &Path, restricted: bool) {
    let Ok(mut host) = System::new() else { return };
    let (history, mut db) = match Timeline::open(root, now()) {
        Ok((h, d)) => (h, Some(d)),
        Err(_) => {
            hearth::diagnostics::write(
                "storage",
                "WARN",
                format_args!("Performance history unavailable. Using memory only."),
            );
            (Timeline::default(), None)
        }
    };
    if let Some(c) = shared.upgrade()
        && let Ok(mut cache) = c.lock()
    {
        cache.history = history;
    }
    let mut prev = None;
    let mut temperature = None;
    let mut ticks = 0u64;

    loop {
        let start = Instant::now();
        host.refresh_cpu_usage();
        host.refresh_memory();
        let own_pid = [sysinfo::Pid::from_u32(std::process::id())];
        host.refresh_processes_specifics(
            if restricted {
                ProcessesToUpdate::Some(&own_pid)
            } else {
                ProcessesToUpdate::All
            },
            true,
            ProcessRefreshKind::nothing()
                .with_cpu()
                .with_memory()
                .without_tasks(),
        );
        let stamp = now();
        let current = Reading {
            at: start,
            wall: stamp,
            net: interfaces(),
            cpu_wait: cpu_wait_counts(),
            disks: if restricted {
                Counters::new()
            } else {
                storage::io()
            },
        };
        let elapsed = current.interval(prev.as_ref());
        let (rx, tx, interfaces) = network(&current, prev.as_ref(), elapsed);
        let disk = elapsed.and_then(|dt| io_rates(&current.disks, &prev.as_ref()?.disks, dt));
        let wait = elapsed.and_then(|_| io_wait(current.cpu_wait?, prev.as_ref()?.cpu_wait?));
        let busy = elapsed.and_then(|dt| Some(disk_busy(&current.disks, &prev.as_ref()?.disks, dt))).unwrap_or_default();
        let busiest = busy.values().copied().max_by(f64::total_cmp);
        if !restricted && ticks.is_multiple_of(12) {
            temperature = cpu_temperature();
        }
        ticks += 1;

        let cpu = elapsed
            .filter(|_| !host.cpus().is_empty())
            .map(|_| host.global_cpu_usage().clamp(0.0, 100.0) as f64);
        let cores: Vec<_> = host
            .cpus()
            .iter()
            .take(256)
            .map(|cpu| elapsed.map(|_| cpu.usage().clamp(0., 100.)))
            .collect();
        let total = host.total_memory();
        let memory =
            (total > 0).then(|| 100.0 * (host.used_memory() as f64 / total as f64).min(1.0));
        let mut tasks: Vec<_> = host.processes().values().collect();
        tasks.sort_unstable_by(|a, b| {
            b.cpu_usage()
                .total_cmp(&a.cpu_usage())
                .then_with(|| b.memory().cmp(&a.memory()))
        });
        let describe = |p: &sysinfo::Process| {
            json!({"name":p.name().to_string_lossy(),
            "cpu":elapsed.map(|_|p.cpu_usage()),"memory":p.memory(),"pid":p.pid().as_u32()})
        };
        let processes: Vec<_> = tasks.iter().take(8).map(|p| describe(p)).collect();
        let own = host
            .process(sysinfo::Pid::from_u32(std::process::id()))
            .map(describe);
        let point = Point(
            stamp,
            [
                cpu,
                memory,
                rx,
                tx,
                disk.map(|d| d.read),
                disk.map(|d| d.write),
                disk.map(|d| d.iops),
                disk.and_then(|d| d.latency),
                wait,
                busiest,
            ],
        );
        let latest = json!({"at":stamp,"values":point.1,"cores":cores,"threads":host.cpus().len(),
            "brand":host.cpus().first().map(|c|c.brand()),"temperature":temperature,
            "total":total,"used":host.used_memory(),"available":host.available_memory(),
            "swap":host.used_swap(),"swapTotal":host.total_swap(),
            "interfaces":interfaces,"diskBusy":busy,"server":own,"processes":processes,"hostUptime":System::uptime().ok()});
        let Some(data) = shared.upgrade() else { return };
        let pending = {
            let Ok(mut cache) = data.lock() else { return };
            cache.latest = latest;
            cache.history.add(point)
        };
        if let (Some(writes), Some(connection)) = (pending, db.as_mut())
            && writes.save(connection).is_err()
        {
            hearth::diagnostics::write(
                "storage",
                "WARN",
                format_args!("Cannot save performance history. Continuing in memory."),
            );
            db = None;
            if let Ok(mut cache) = data.lock() {
                cache.history.persistent = false;
            }
        }
        drop(data);
        prev = Some(current);
        thread::sleep(
            Duration::from_millis(STEP)
                .saturating_sub(start.elapsed())
                .max(Duration::from_millis(500)),
        );
    }
}

fn cpu_temperature() -> Option<f32> {
    let sensors = sysinfo::Components::new_with_refreshed_list().ok()?;
    sensors
        .iter()
        .filter(|c| {
            let label = c.label().to_ascii_lowercase();
            ["cpu", "coretemp", "k10temp", "soc", "package id"]
                .iter()
                .any(|word| label.contains(word))
        })
        .filter_map(|c| c.temperature())
        .filter(|v| v.is_finite() && *v > -50.0 && *v < 150.0)
        .max_by(f32::total_cmp)
}

type Network = BTreeMap<String, [u64; 2]>;
#[cfg(target_os = "linux")]
fn interfaces() -> Network {
    std::fs::read_to_string("/proc/net/dev")
        .unwrap_or_default()
        .lines()
        .filter_map(|line| {
            let (name, fields) = line.split_once(':')?;
            let mut counters = fields.split_whitespace();
            Some((
                name.trim().to_owned(),
                [
                    counters.next()?.parse().ok()?,
                    counters.nth(7)?.parse().ok()?,
                ],
            ))
        })
        .collect()
}
#[cfg(not(target_os = "linux"))]
fn interfaces() -> Network {
    let Ok(links) = sysinfo::Networks::new_with_refreshed_list() else {
        return Network::new();
    };
    links
        .iter()
        .map(|(id, n)| {
            (
                id.to_string_lossy().into_owned(),
                [n.total_received(), n.total_transmitted()],
            )
        })
        .collect()
}

#[cfg(any(target_os = "linux", test))]
fn parse_cpu_wait(line: &str) -> Option<[u64; 2]> {
    let mut fields = line.split_whitespace();
    if fields.next()? != "cpu" { return None; }
    let ticks: Vec<u64> = fields.take(8).map(str::parse).collect::<Result<_, _>>().ok()?;
    if ticks.len() != 8 { return None; }
    Some([ticks.iter().try_fold(0u64, |sum, &n| sum.checked_add(n))?, ticks[4]])
}
fn cpu_wait_counts() -> Option<[u64; 2]> {
    #[cfg(target_os = "linux")]
    { return parse_cpu_wait(std::fs::read_to_string("/proc/stat").ok()?.lines().next()?); }
    #[cfg(not(target_os = "linux"))]
    None
}
fn io_wait(current: [u64; 2], before: [u64; 2]) -> Option<f64> {
    let total = current[0].checked_sub(before[0])?;
    let waiting = current[1].checked_sub(before[1])?;
    (total > 0 && waiting <= total).then(|| 100. * waiting as f64 / total as f64)
}
fn disk_busy(current: &Counters, previous: &Counters, interval: f64) -> BTreeMap<String, f64> {
    current.iter().filter_map(|(id, value)| {
        let active = value.busy_ms?.checked_sub(previous.get(id)?.busy_ms?)?;
        Some((id.clone(), (active as f64 / (10. * interval)).clamp(0., 100.)))
    }).collect()
}

struct Reading {
    at: Instant,
    wall: u64,
    net: Network,
    cpu_wait: Option<[u64; 2]>,
    disks: Counters,
}
impl Reading {
    fn interval(&self, last: Option<&Self>) -> Option<f64> {
        let before = last?;
        let dt = self.at.checked_duration_since(before.at)?.as_secs_f64();
        let wall = self.wall.checked_sub(before.wall)?;
        ((0.5..=15.0).contains(&dt) && (500..=15_000).contains(&wall)).then_some(dt)
    }
}

fn network(
    reading: &Reading,
    last: Option<&Reading>,
    dt: Option<f64>,
) -> (Option<f64>, Option<f64>, Vec<Value>) {
    let mut totals = None;
    let mut rows = vec![];
    for (id, bytes) in &reading.net {
        let rate = dt.and_then(|seconds| {
            let prev = last?.net.get(id)?;
            Some([
                bytes[0].checked_sub(prev[0])? as f64 / seconds,
                bytes[1].checked_sub(prev[1])? as f64 / seconds,
            ])
        });
        let local = matches!(id.as_str(), "lo" | "lo0");
        if !local && let Some([rx, tx]) = rate {
            let sum = totals.get_or_insert([0., 0.]);
            sum[0] += rx;
            sum[1] += tx;
        }
        if rows.len() < 64 {
            rows.push(json!({"name":id,"rates":rate,"local":local}));
        }
    }
    (totals.map(|n| n[0]), totals.map(|n| n[1]), rows)
}

#[derive(Clone, Copy)]
struct Rates {
    read: f64,
    write: f64,
    iops: f64,
    latency: Option<f64>,
}
fn io_rates(now: &Counters, prev: &Counters, dt: f64) -> Option<Rates> {
    // Compare like-for-like devices. A disconnect, reset or wrap starts a new baseline.
    if now.is_empty() || !now.keys().eq(prev.keys()) {
        return None;
    }
    let mut delta = [0u64; 4];
    for (key, values) in now {
        for i in 0..4 {
            delta[i] = delta[i].checked_add(values.traffic[i].checked_sub(prev[key].traffic[i])?)?;
        }
    }
    let [r, w, ops, ms] = delta;
    Some(Rates {
        read: r as f64 / dt,
        write: w as f64 / dt,
        iops: ops as f64 / dt,
        latency: (ops > 0).then(|| ms as f64 / ops as f64),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn io_resets_and_detached_devices_dont_become_traffic() {
        use storage::DiskCounters;
        let mut a = Counters::from([("vda".into(), DiskCounters { traffic: [0, 4, 0, 2], busy_ms: Some(100) })]);
        let b = Counters::from([("vda".into(), DiskCounters { traffic: [160, 324, 8, 42], busy_ms: Some(1600) })]);
        assert_eq!(disk_busy(&b, &a, 2.)["vda"],75.0);
        assert!(disk_busy(&a, &b, 2.).is_empty());
        let actual = io_rates(&b, &a, 2.).unwrap();
        assert_eq!(
            (actual.read, actual.write, actual.iops, actual.latency),
            (80., 160., 4., Some(5.))
        );
        assert!(io_rates(&a, &b, 2.).is_none());
        assert_eq!(io_rates(&a, &a, 2.).unwrap().latency, None);
        a.insert("new".into(), DiskCounters { traffic: [9; 4], busy_ms: None });
        assert!(io_rates(&a, &b, 2.).is_none());
    }
    #[test]
    fn io_wait_is_distinct_from_cpu_and_handles_counter_reset() {
        let first = parse_cpu_wait("cpu 10 0 10 40 30 0 10 0 0 0").unwrap();
        let next = parse_cpu_wait("cpu 20 0 20 60 90 0 10 0 0 0").unwrap();
        assert_eq!(io_wait(next,first),Some(60.0));
        assert_eq!(io_wait(first,next),None);
        assert_eq!(io_wait(next,next),None);
    }
    #[test]
    fn rates_skip_loopback_new_links_and_sleep() {
        let mut first = Reading {
            at: Instant::now(),
            wall: 1000,
            net: Network::new(),
            cpu_wait: None,
            disks: Counters::new(),
        };
        first.net.insert("en0".into(), [100, 100]);
        first.net.insert("lo0".into(), [1, 1]);
        let mut second = Reading {
            at: first.at + Duration::from_secs(5),
            wall: 6000,
            net: Network::new(),
            cpu_wait: None,
            disks: Counters::new(),
        };
        second.net.insert("lo0".into(), [9000, 9000]);
        second.net.insert("en0".into(), [200, 300]);
        second.net.insert("en1".into(), [2000, 3000]);
        assert_eq!(first.interval(None), None);
        let dt = second.interval(Some(&first));
        let (rx, tx, _) = network(&second, Some(&first), dt);
        assert_eq!((rx, tx), (Some(20.), Some(40.)));
        second.wall += 60_000;
        assert!(second.interval(Some(&first)).is_none());
    }
}
