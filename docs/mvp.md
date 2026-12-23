# Sketos Core · Standalone server and host monitoring

[Project overview](../README.md) · [Decision](decisions/0007-standalone-core.md) · [Setup and recovery](updates.md) · [Roadmap](roadmap.md)

**Standalone baseline · 11 December 2026.** A household administrator can set up, inspect, maintain, update and recover one local server with zero applications. The previous Files and Notes trial is retired from the server. Keep test data disposable.

## Acceptance checks

| ID | Exercise on a clean host | Current evidence and limits |
| --- | --- | --- |
| C1 | Launch an unclaimed server with no app files or user data. Complete setup once. Restart without the internet. | The local link enrolls one administrator. A used link and stale sessions fail. A second writer cannot lock the same instance. First installation still builds from source. |
| C2 | Add a member and group. Change membership, sign in separately, suspend and reactivate the account. | Members see their own groups. Administrative actions are denied. Old sessions stay revoked. External identity federation, device management and delegated app authorization are future work. |
| C3 | Inspect the data directory, configure the low-space warning, check storage, then simulate a missing or replaced directory. | The console reports space on the configured filesystem. A temporary write, sync and read checks the path. Failed identity checks block operations. No disk repair, RAID, hardware diagnostics or automatic cleanup. |
| C4 | Review uptime, host, activity, version and application status. Confirm administration with nothing installed. | The empty inventory is deliberate. Recent events are bounded to 50. No installable packages, catalog client or app executor ship in this milestone. |
| C5 | Install a compatible build and roll back offline. Keep sign-in, settings, membership and backup verification working. | The source updater stages tested binaries. The UI shows local build metadata and commands. Only Terminal can trigger changes. Signed distribution and unattended upgrades are pending. |
| C6 | Create and verify an encrypted Core backup. Restore into a fresh directory with the old server stopped. | The independent recovery reader restores settings and directory membership, requires administrator re-enrollment and suspends all members. Prior session tokens and passwords are excluded. A second physical host and independent media remain to be tested. |

Acceptance on the first target Mac requires running these checks on that Mac. Linux tests demonstrate behavior in the development environment only.

## v0.2 preview

The v0.1 checks remain the baseline. The [monitoring and discovery design](monitoring.md) adds three checks before declaring the new milestone complete.

| ID | Exercise | Current evidence and limits |
| --- | --- | --- |
| C7 | Compare live host metrics to OS tools, close the dashboard, restart and switch ranges. | Host and Core readings, live history and sampled summaries run on Linux. Unit tests exercise gaps and expiry. A real 30-day trial and native Mac comparison remain open. |
| C8 | Attach and eject a disposable volume. Rescan while editing server settings. | Separate device and filesystem views, optional metadata and rescan work in the Linux test environment. Physical hot-plug, APFS mapping, stable identities and health reporting need hardware tests. |
| C9 | Attempt access as a member and when signed out. Deny access to the history database. | API tests reject unauthorized calls. Live sampling survives an unavailable cache. Recovery archives omit telemetry. |

## Try it

1. Follow the [Mac guide](updates.md). Choose a server name, local administrator username and a unique test password. Check **Overview** for zero installed apps.
2. Open **Users & groups**. Create a member and a group. Add the member to the group. Open the normal local address in a private window to sign in as the member. Suspend access as the administrator, then refresh the member window. The prior session should fail.
3. Open **Performance** and inspect live and historical activity. In **Storage**, compare volumes with devices, rescan, run the check and save a new warning threshold. Review **Activity**. The capacity figure covers the whole mounted filesystem.
4. In **Backups**, create and verify a copy. Follow the offline restore instructions before treating the test as complete. Establish separate custody for archive and key.
5. Stop Core. Exercise the [update and rollback commands](updates.md) between two compatible builds. Verify the previous backup and directory after each restart.

## Engineering evidence

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo test --locked --release
```

The [server tests](../tests/web.rs) launch real processes and exercise setup, authentication, authorization, retired routes, restart, storage identity and recovery. The [updater tests](../src/bin/hearth-update.rs) create a disposable Git history and exercise incompatible schemas, failed activation, rewritten history and offline rollback.

The [resource tests](../tests/household.rs) and [recovery drill](../scripts/household-drill.sh) exercise independent SQLite fixtures. Run `sh scripts/household-drill.sh` when changing that experiment. It uses temporary user keys, one small note and one image, and leaves the live Core directory alone. The experiment limits each item to 4 MiB and all retained revisions to 16 MiB. These limits describe the fixture store only.

## v0.8 development preview

Follow the [current guide](preview.md) to test app enablement, owner and member isolation, conditional writes, a full household restore and returning to zero apps. The build includes early first-party clients before the full storage and Solid acceptance gates have been completed. These previews leave the [H1–H7 household scenarios](roadmap.md) as release requirements. The original C1–C9 checks remain regression tests.
