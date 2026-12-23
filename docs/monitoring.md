# Performance and storage discovery

[Overview](../README.md) · [Core checks](mvp.md) · [Storage Manager](storage.md) · [Roadmap](roadmap.md)

**Monitoring introduced in v0.2.** See [Storage Manager](preview.md) for newer health observations and local alerts. An administrator investigating a slow transfer can compare host load, memory, disk traffic and network activity, then inspect mounted volumes without installing a household application. A quiet disk or a low CPU reading alone cannot identify a bottleneck. Per-volume throughput and historical process attribution remain open.

The [Mac service](mac.md) restricts the process view to Core and reports capacity only for its own volume. Device, share, pool, SMART and sensor discovery below applies to the source build. Missing data is not evidence that attached disks are healthy.

## Reading the dashboard

Open **Performance** and allow two samples for rates. The large numbers and process list describe the latest sample. The selected range changes the charts. The peak is the highest plotted value across the displayed series. Point to the line to inspect a time and its values in legend order. A gap means Sketos has no comparable observations. A measured zero means the counter was available and idle.

| Chart | Observation | Interpretation |
| --- | --- | --- |
| Processor | Aggregate utilization, per-logical-CPU values and an optional temperature | Host utilization ranges from 0 to 100%. In the process list, 100% represents one logical CPU. A process using several cores can exceed 100%. |
| Memory | Host used, available and total bytes, swap, Core resident memory | OS accounting varies. Low free space in RAM alone does not establish memory pressure. |
| Disk activity | Host read and write bytes per second, operations per second and mean device time per completed operation | This covers supported devices across the host. Cached reads, overlapping requests and virtual devices can obscure application latency. The mean is unavailable when no operations complete. |
| Network | Receive and transmit bytes per second plus individual interfaces | Totals omit loopback. Virtual interfaces and tunnels can count traffic more than once. A rate is different from link speed or a WAN speed test. |

The process list shows the eight busiest visible processes, breaking ties by resident memory. The host panel shows Core separately. Process names, device descriptions and mount paths can reveal private information even when file contents stay private. Treat console screenshots accordingly.

## Sampler and failure boundaries

The [sampler](../src/bin/server/monitor/mod.rs) starts with Core. One worker samples the host about every five seconds, regardless of open tabs. Another discovers storage about once per minute. Opening another dashboard reads the same cache. The browser pauses polling while hidden. Host queries and history writes run outside the administration lock. A slow inventory must leave sign-in and the last performance snapshot available.

- The first observation establishes baselines. Rates use differences divided by monotonic elapsed time. A long sleep, reversed clock, counter decrease or changed disk set invalidates the affected interval. A new interface waits for a second observation.
- [Storage discovery](../src/bin/server/monitor/storage.rs) reads OS metadata. On Linux it filters local mounts, reports recognized whole devices and reads kernel counters. On macOS it uses local volume information, a physical disk listing from `diskutil` and block statistics from `ioreg`. Those two command probes have a three-second deadline and an 8 MiB output limit. OS permissions, drivers, containers and virtual machines can limit coverage.
- Sensor and counter failures appear as unavailable values. An empty device list and a failed enumeration have different messages. Stale sample times stay visible. A failed scan grants no authority to change a disk.
- All three endpoints use authenticated, administrator-only POST requests with the existing loopback, origin and no-store controls. `/api/performance` accepts `period`. `/api/storage` reads the latest scan. `/api/rescan` queues a refresh and returns the previous snapshot. The console waits for the scan timestamp to advance. Requests coalesce into one pending scan.

## Retention and privacy

| Selection | Plotted interval | Maximum window | Where it comes from |
| --- | --- | --- | --- |
| Live · `live` | 5 seconds | 15 minutes | Up to 180 in-memory samples |
| 1h · `hour` | 1 minute | 1 hour | Minute summaries |
| 24h · `day` | 10 minutes | 24 hours | Minute summaries grouped by time |
| 30d · `month` | 4 hours | 30 days | Hourly summaries grouped by time |

Only observations actually available are drawn. Interval timestamps mark the beginning of the bucket. The current interval can be partial. [History](../src/bin/server/monitor/history.rs) keeps separate sums and sample counts for each measure. Averages exclude missing values. Closing a minute checkpoints it and the corresponding hour in the private `core/metrics.sqlite` cache. It uses 1,440 minute slots and 720 hourly slots. An interruption can lose the current minute. Live samples restart empty.

The cache contains timestamps and ten numeric measures, including processor I/O wait, disk utilization, operation rate and mean device time. It contains no command lines, account records, process names, addresses, filenames or device inventory. Activity patterns can still be sensitive. The cache is local, unencrypted and excluded from Core backups. If it cannot be opened or written, sampling continues in memory. The server settings, account directory and recovery reader have no dependency on this database.

## Native acceptance checks

1. Run the [Core checks](mvp.md) with no apps. Compare the counters with host tools during idle, a local copy and a separate LAN transfer. Record the storage path, interface and sampling interval. Check units before comparing values.
2. Repeat with the console closed and with multiple tabs. Measure CPU time and resident memory for the server and helper processes. Include a long sleep and wake. Verify a gap, then a fresh baseline without a traffic spike.
3. Attach a disposable external drive. Check the filesystem, capacity, access mode and device count, then eject it through the OS. Rescan and confirm the drive disappears. Try several volumes sharing one APFS container. No total should add their capacities.
4. Restart after two full minutes. Confirm that the live chart starts over and historical summaries survive. Make the cache unavailable in a separate test directory. Verify sign-in, backups, updates and live readings still work.
5. Attempt all three endpoints as a member and with an expired session. Confirm that neither can enumerate devices, inspect processes or trigger a scan. Check that recovery to an empty directory carries over no host history.

See [engineering evidence](verification.md) for the difference between fixture results and host qualification.
