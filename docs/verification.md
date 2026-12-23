# Evidence required before release

[Roadmap](roadmap.md) · [Language decision](decisions/0003-core-language.md) · [Write contract](resource-contract.md) · [Security](security.md)

**Proposed engineering plan** · Run the [zero-app Core checks](mvp.md) first. The larger workload below remains a future benchmark. Passing a documentation review does not establish runtime safety or hardware support. Keep a dated result for each combination of release, host and storage profile.

## Independent startup and recovery

Start with no application installation, no existing library, no package registry at runtime and an unused private directory. Record the Core format, host and selected program version. Exercise C1–C6. Try the retired library routes, a second process, a suspended account and a damaged backup. Check that every refusal leaves the existing store usable. Test the prior preview upgrade with a digest of every file in the old directory before and after. Repeat these checks on the M2 before claiming Mac support.

### Development evidence · 11 December 2026

For the v0.1 baseline on Linux x86-64 with Rust 1.100.1, all 14 Rust tests passed in debug and release. Chromium exercised the live administration UI at desktop and phone widths, including first setup, password login, account and group changes, suspension, storage checks, encrypted backup, verification and re-enrollment from the documented offline restore commands. The app inventory remained empty.

Separate local Git fixtures exercised fresh install and transition from the previous library preview. Both preserved Core sign-in, membership and backup verification through restart, update and offline rollback to the first Core build. File digests in the old household directory remained unchanged. These tests used local Git and cached dependencies. They did not exercise private GitHub access from the Mac, native macOS launch, real removable media, sudden power loss or a replacement computer.

### v0.2 development evidence · 11 December 2026

All 22 Rust tests passed on Linux x86-64 in debug and release. The additional checks cover counter changes and sleep, disk filtering, macOS property list fixtures, probe time and size limits, history retention and restart, and failure to open the cache. Formatting and Clippy passed. Chromium exercised a real server with a new administrator, four chart ranges, automatic refresh, pointer inspection, inventory, rescan during a form edit, sign-out and layouts from 320 to 1,366 pixels wide. Only loopback networking was visible in this environment. External traffic needs a host comparison.

A local Git upgrade from v0.1 to v0.2 started both probes. Sign-in, group membership and verification of an existing encrypted backup survived upgrade and offline rollback. In a 60-second spot check with no dashboard requests, the release server process used about 5.7 MiB resident memory and 0.13% of one logical CPU, from Linux process counters. This is an early Linux observation. It excludes the browser, build tools and macOS helpers. It does not satisfy the longer small-host trial.

Rust type checks succeeded for `aarch64-apple-darwin` and `x86_64-apple-darwin`. The Linux cross-check bypassed compilation of bundled SQLite. It did not link Apple binaries or test native sensors, storage commands, browser compatibility, installation or recovery. Run [C7–C9](mvp.md) and the [native acceptance checks](monitoring.md) before a support claim.

### v0.8 preview · 12 December 2026

The former native CI workflow targeted Ubuntu 24.04 x86-64 and macOS 15 on Apple silicon and Intel. GitHub Actions was disabled and the workflow removed on December 19, 2026. Use local formatting, Clippy, locked release tests and browser tests; the former workflow is not an active verification or package delivery mechanism.

On Linux, 32 tests passed locally in debug and release. Coverage includes duplicate serial numbers, unconfirmed identity, persistence across reconnection, APFS and RAID parsing, a linked cache path, protected USB targets, ZFS identity mismatch, share configuration restrictions, item grants, scope invalidation, revision conflicts, a separate HTTP client, damaged or missing workspaces and authenticated replicas. A disposable upgrade from v0.2 to v0.8, offline rollback and re-upgrade preserved a Markdown note and backup verification. The earlier Apple silicon run caught a SQLite failure caused by a linked temporary directory. Resolving just its parent kept the final no-follow check intact.

[The browser test](../scripts/test-console.py) creates a disposable server and exercises setup, chart ranges, a RAIDZ estimate, six apps, revision recovery, individual exports, a verified backup and disabling the last app. To repeat locally, install Python Playwright in a test environment, build the release binaries and run `python3 scripts/test-console.py target/release/hearth-server --browser /path/to/chrome`. Omit the browser flag when Playwright’s Chromium is installed.

Physical removable media, SMART passthrough, live Samba access, ZFS operations, Time Machine, cloud mail accounts, a full Solid client and disaster recovery on a second device remain unverified. The [preview limits](preview.md) apply even when the matrix passes.

## Small-host trial

### Debian package validation

The Linux packaging branch adds explicit first-install initialization, a private
systemd service, PID-bound readiness, SIGTERM shutdown, signed release selection,
and a static signed APT repository generator. Local macOS validation passed the
locked release suite, formatting, Clippy and nine real-signature/package-boundary
tests. These checks do not establish that the Debian service works on Linux.

The retained package test scripts cover disposable Linux install, signed upgrade, changed-package
and storage-contract rejection, explicit downgrade, disabled service preservation,
missing household refusal, purge/reinstall and APT metadata-signature tests.
No Linux package test ran: the attempted GitHub runners did not start. On
December 19, 2026, the owner requested removal of GitHub Actions. The repository
setting is disabled and its workflow removed. The retained destructive test
scripts are still guarded for disposable GitHub-hosted VMs; adapt that guard
explicitly for another disposable VM before running them there. Complete Linux
validation before signing a release or installing on the Mini. No production
signing key or package publication was created here.

### Reference workload

Use a maintained x86-64 Linux installation with two CPU cores available, 4 GiB of RAM and a local SSD. Repeat the functional suite on a maintained Apple silicon Mac, including sleep, wake and removable storage. A 2 GiB Linux run is an experiment to find the lower limit. Validate on physical hardware before promising support. Run legacy Intel macOS tests offline, with synthetic data only.

1. Start with an empty household. Install a signed candidate and recovery reader on a clean host without a compiler, Node, npm, package registry or WAN. Reboot without an interactive desktop login. Verify local access.
2. Create 10,000 synthetic 4 KiB notes split between two owners. Import 1,000 distinct 4 MiB synthetic binary files from a second volume. Add a separate set of paired photo, motion clip and sidecar fixtures for identity checks. Publish the seed, expected manifest and file hashes. Disable optional media processing for the core test.
3. After five idle minutes, measure five minutes of steady state. During import run four local clients, each requesting five authorized note reads per second. Include a separately logged write with expected revision every second and a revoked read every ten seconds. Keep the import running for ten minutes by supplying fresh batches with unique IDs if necessary. Size the disks and verify free space first. Record offered and completed load.
4. Repeat on three fresh volumes or reset images. Run with identical durability, authentication, TLS, index and worker settings. Separate client network time from server time. Record p50, p95, p99 and worst result per run, errors, CPU, memory, bytes per second and queue depth. Include all mandatory helper processes. Repeat with a constrained removable drive as a separate storage profile.
5. Force an incomplete write and a worker exit in separate fault runs. Perform the [replacement-host drill](storage.md). Check identities and access outcomes independently of the server's own success indicators.

### Starting budgets for review

These figures reserve most of a modest computer for the OS and household applications. They are design targets for the Linux reference test. They can change after a recorded review of household needs and observed costs.

| Signal | Initial target | If missed |
| --- | --- | --- |
| Memory, total resident set of mandatory processes sampled once a second | Median idle at most 128 MiB and peak under import at most 512 MiB | Profile per-process memory and shared pages, bound batches and repeat. Count memory outside the process heap. |
| Local authorized 4 KiB reads during import | p95 at most 150 ms measured by the local client in each run | Inspect contention, queueing and storage waits. A stalled importer cannot earn a pass. |
| Contention | Every scheduled request accounted for, no unexpected errors and positive import progress in each one-minute interval | Identify overload, reserve service capacity and recheck cancellation. |
| Recovery and integrity | All acknowledged changes survive restart on intact storage. Restored state matches the backup cut. Zero unauthorized responses. | Block release. Never trade correct recovery or permissions for throughput. |

Track clean build time, dependency count, install size, cold start, patch turnaround, recovery time and review effort. Keep swap settings and cache state in the report. Resident memory can double count shared pages. Record proportional memory as a diagnostic where available. Compare alternative languages only on equivalent packaged workloads, including the same native tools. A faster demonstration with weaker durability earns no advantage.

## Test layers

| When | Checks | Blocking evidence |
| --- | --- | --- |
| Each documentation change | Relative links and anchors, decision register, terminology, stale statements and intended scope | No broken internal references or contradictory decisions |
| Each implementation change | Formatting, lint, unit and contract tests, permission matrix, migration fixtures, dependency and license changes | A failing invariant or unexplained authority change stops the change |
| Scheduled and before release | Randomized concurrent edits, cancellation, corrupt inputs, restart at each publication boundary, continuous import and repeated mount loss | Reproducible seeds, consistent heads, no inaccessible content leaked, bounded queue and staging growth |
| Each supported release profile | Clean install, prior-version upgrade, failed upgrade recovery, WAN-disconnected restore, export and independent Solid client | [H1 through H7](roadmap.md) for the recoverable core, plus applicable app and platform checks |
| Before routing traffic from outside home | Independent review of trust boundaries, revocation, certificate renewal and loss of the provider | Document exposure, incident procedure and rollback. Withhold remote mode on failure. |

Use Rust formatting, lint and locked builds when implementation starts. Test pure policy logic as a table of decisions. Generate operation sequences and compare observed state against a small independent model. Include malformed and oversized manifests, clock jumps, ownership transfers, path collisions and expired grants. Exercise parser boundaries with generated inputs and preserve failures as regression cases.

A killed process tests application restart. Proving the durability of directory changes, writes and device caches also requires a controlled storage fault test on disposable hardware or a suitable simulated block device. Mark untested claims explicitly.

## Upgrade and rollback rehearsal

Authenticate the package, preflight disk space and backup readability, pause new writes and isolate the migration. Test the previous supported schema, unknown newer versions and an interruption at each step. Validate digests, permissions and representative reads before admitting writes. Preserve the previous generation until the new one passes.

If validation fails before accepting writes, retain or restore the untouched previous state. After new writes have been accepted, freeze changes and preserve both generations. Use a tested forward repair or a demonstrated lossless conversion. A binary downgrade against an incompatible schema or a silent return to an earlier snapshot risks losing acknowledged edits.

## Review record

Record the commit and artifact digests, reviewer, host and filesystem details, dependencies, test seed, parameter changes, pass and fail counts, performance distribution, recovery duration, omitted features and open defects. For changes to trust, storage or compatibility, link the relevant decision record and describe the smallest counterexample that would invalidate the design. Mark unsupported profiles visibly in release notes.

A maintainer should be able to reproduce a failure from the record without personal data, credentials or access to a developer's machine.
