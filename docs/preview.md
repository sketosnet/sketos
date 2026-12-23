# Using the Sketos v0.9 development build

[Mac system package](mac.md) · [Source install and update](updates.md) · [Roadmap](roadmap.md) · [Acceptance tests](verification.md) · [Storage design](storage.md)

**Development build · 12 December 2026.** Use a trusted OS account and disposable data. This branch contains working previews from several milestones, with incomplete hardware and interoperability testing. It is too early to move a household library to Sketos.

The [Mac package](mac.md) runs a machine service and shows capacity for its own storage volume. The source build includes wider discovery. The source paths, recovery commands and host operations below assume a separate developer installation.

## Isolated trial from a review branch

Use a trusted checkout with [the source prerequisites](updates.md). This creates a fresh developer store in the system temporary directory and runs the foreground server on a separate loopback port. No package, boot service or changes to an installed server are needed.

```sh
trial=$(mktemp -d) &&
  printf 'Trial directory %s\n' "$trial" &&
  cargo run --locked --release --bin hearth-server -- --data "$trial/core" --port 8790 --init
```

Read `core/setup-link` inside that directory in a private local editor. Paste the full URL into a private browser window on the host. Keep the link out of shell arguments, logs and synced clipboards. Stop with **Ctrl+C**. To restart, reuse the same directory and port without `--init`. The temporary directory is disposable. The [managed installation](updates.md) instead uses a persistent root and a separate updater.

## Your apps and account


These are Chromium captures of a fictional household on one computer. The small windows demonstrate the layouts. The server still accepts connections only from its own computer.

**Apps** shows the applications your account can open. Select a tile to open it. Use the nine-dot app picker to switch apps. Administrators can choose **Admin** there. Each Admin tab has a bookmarkable address. The server checks the account and app permissions on every request.

Use **My account → Appearance** to choose Green or Purple and Comfy, Normal or Tight. Try the sample, then save or cancel. You can also use the palette button while editing a draft. Your choices follow your Sketos account on this server. The initial settings are Green and Normal. Signing out resets the sign-in screen to those defaults. Preferences live in a separate file in the private Core directory. Neither backup format includes them, so a restored server starts at the defaults.

Each app has its own address, such as `/apps/tasks`. Use **Shortcuts** in the app to copy its link or find bookmark and Home Screen instructions. Bookmarks contain no credentials, item names or search terms. Sign in if prompted. A saved link opens only while you have permission. If the server is unreachable, check the host service before retrying. An iPhone cannot connect to your Mac’s loopback address. The proposed Wi-Fi address is also unavailable in this build.

## First ten minutes

1. [Start Core](updates.md). Confirm the empty picker. Choose **Admin** in the nine-dot app picker and check for zero apps on Overview. Open Performance. After two samples, compare readings with host tools. Open Storage and check the Core volume. On source builds, expand a device.
2. Add a member under Users & groups. In Applications enable Notes, Files and Tasks. All active accounts can open enabled apps until you restrict access. Sign in separately as the member in a private window.
3. Choose **Return to apps** and open Notes. Create a Markdown note. In its sharing section, grant the member read access by username. Save a second revision. Download it from Files. Check that the member can read only the latest revision, then revoke access. An already downloaded copy cannot be recalled.
4. Assign a task to the member. Have them complete and reopen it. The assignee can read the task and update completion. The owner controls the description and other sharing.
5. Return to Apps and enter Admin mode. In Backups choose **Back up household**, **Create local copy**, then **Verify copy**. Test the offline restore below. Disable the last app and confirm that Core administration and upgrades still work.

## Check the household controls

- **Overview → Edit name** saves a display name and a separate lowercase hostname. Copy address gives the current loopback URL. A name such as `kitchen.local` is a preview only. Sketos does not rename the computer, advertise a service, publish a visitor page or open a Wi-Fi port.
- **My account → Security** lets you change your password or sign out other sessions after confirming your current password. Changing the password ends every session and its keys. Resetting another member requires the administrator’s password.
- **Applications → Settings** lets an administrator restrict an app to one group. Keep Files enabled for everyone and restrict Notes. A member outside the group should lose access to the note in both apps, including through existing client keys. The administrator retains app access. Membership alone confers no item grant.
- **Applications → Settings → Install disabled** registers an app without opening it. Enable also works directly. Disable an app before choosing **Remove and keep data**. Both actions keep its records, policy and shares. Existing shares can become effective again on re-enabling. Removal does not erase bundled code.
- **Save** temporarily locks the submitted fields. Closing the editor leaves the save running. You can start another draft without the earlier response closing it. If a save fails while the editor is open, correct the problem and retry. Check the app list for errors from a closed editor.
- **Files** follows the selected filename until you edit the name. Replacing an existing file keeps its stored name. Review any extension warning before saving. A rename does not convert the bytes.
- **Tasks → Task access** shows how someone can use the task. **Unassign** removes completion rights and leaves any direct read grant. **Remove read grant** leaves any assignment in place. If both are present, remove both to end access. Reopen the task to review changes made in another session.
- **Tasks** withdraws the assignment on archive even when history is full. Restoring an earlier revision keeps the current assignment, including an unassigned task. Check the explanation in the history panel before confirming.

## The six optional apps

| App | What works | Current limit |
| --- | --- | --- |
| Files | Import a copy, download original bytes, replace, share, archive and restore a version. Read enabled Notes items through the same IDs. | 4 MiB per file. No background indexing, directory sync or mass import. |
| Notes | Edit plain Markdown, download `.md`, inspect revisions and grant a local client access. | 1 MiB body. Text only. Attachments have no inherited access. |
| People | Names, address book labels, email, phone, notes and individual `.vcf` export. | Individual grants. No CardDAV sync. |
| Events | Month grid, dated list, time zone label, location, sharing and `.ics` export. | Single events. No recurring series, invitation delivery or zone conversion. |
| Tasks | Assign by username, set a due date, complete, reopen, archive and export VTODO. | Single tasks. No reminders or recurring rules. |
| Mail | Write private drafts. Import a single `.eml`, inspect plain source and export its original bytes. | 4 MiB per imported message. No server connection, delivery, HTML rendering or attachment execution. |

Archive withdraws readers. Restoring an earlier content version creates a new revision.

**Storage limits.** All versions and archived items count towards a 24 MiB serialized household workspace. A bounded allowance beyond the content budget is reserved for withdrawal and lifecycle metadata. Binary data uses base64. Limits are 2,048 resources and 256 versions per resource. These limits keep the current single-writer implementation bounded. Keep originals outside Sketos. Export test data before approaching the limits. The preview has no pruning or permanent deletion.

## Household backup and recovery

The `.hearth` option protects Core settings, accounts and groups. Use a `.bundle` for a consistent encrypted copy of Core settings, identities and every app’s stored revisions, including archived items and disabled apps. This is a full snapshot each time. Neither format backs up attached drives, exported SMB folders, the old trial database, performance history or installed programs.

**Backups → Set up daily copies** is opt-in. While Core runs it checks about once a minute. A first copy may start immediately. Later copies are due 24 hours after the latest household copy, including a manual one. The scheduler pauses when seven household copies exist, space is low or unknown, or a future timestamp needs attention. After a failure it waits an hour to retry. Nothing is pruned automatically. A restore leaves the schedule off.

If the app workspace goes offline, use **Backups** to verify existing copies when the archive and key folders are intact. Creating a new household copy requires the workspace. Overview distinguishes a Core-only copy from a household copy. The initial copy and its key share a disk. **Separate them before relying on the backup.** Anyone with both can read the entire archive. Before running the commands, set `id` to the numeric ID in Backups and `replica` to a new filename on an independently mounted destination. Check the device identity yourself before writing. The replicate command accepts any new local filename and cannot establish that two paths have different failure domains.

```sh
root="${HEARTH_UPDATE_ROOT:-$HOME/.local/share/hearth-test}"
reader="$root/current/hearth-recover"
archive="$root/core/backups/$id.bundle"
key="$root/core/recovery-keys/$id.bundle.key"
"$reader" verify-bundle "$archive" "$key"
"$reader" replicate "$archive" "$key" "$replica"
```

The reader authenticates the source and the staged replica, refuses to overwrite an existing file and leaves the key behind. Secure a separate copy of the key. Keep multiple dated versions. To test recovery, stop Core and use a fresh destination. Set `replica` and `key` to the independent files.

```sh
fresh="$HOME/hearth-restore-trial"
"$reader" restore-bundle "$replica" "$key" "$fresh" &&
  "$root/current/hearth-server" --data "$fresh" --open
```

Use `setup-link` in the fresh directory to re-enroll the administrator. Members stay suspended until their credentials are reset. Apps start disabled. Resource IDs and owners survive, while passwords, live sessions, share grants, task assignments and client keys do not. Compare downloaded bytes and permissions before retiring the source. A failed restore can leave a partial directory. Use another fresh path after investigating.

## Storage Manager and operator commands

The browser requests observations and rescans. Host operations live in a separate executable that the server cannot invoke through the console. It is omitted from the Mac package and the source updater. Build it explicitly in a trusted checkout and use your own test directory. Set `root` as above. Skip unsupported features.

```sh
cargo build --locked --release --bin hearth-storage
operator=target/release/hearth-storage
core="$root/core"
```

**Device identity.** The inventory correlates a reported WWN or a serial and model, stores a fingerprint and remembers up to 128 devices and 24 recent health observations per device. The private `drives-v1.json` file also includes last-seen names, sizes and times. An ambiguous, missing or reused identifier is insufficient proof of identity. When metadata is incomplete, some offline reports remain uncertain. Device identity is advisory. A fingerprint cannot authorize a storage operation.

**Health.** macOS reports SMART where available. Set `HEARTH_SMART=1` before startup to request additional read-only `smartctl` data from existing system tools. Host permissions, sleep, driver support or a USB bridge can prevent a reading. Never run the whole server as root to get a sensor reading. The console flags low space, failing SMART, stale scans, missing media and unhealthy pools when the underlying observations are available. Alerts are local and have no outbound delivery service.

**Linux USB preview.** Review the UUID and hardware serial independently. The CLI checks both against the current OS inventory. Only single-partition, removable USB media with a recognized filesystem are candidates. Mounting requests read-only access with `nosuid,nodev,noexec`. Unmount refuses protected mounts and ejection requires an unmounted device. UDisks retains the authorization decision. A swap between the last check and the host call remains possible.

```sh
"$operator" --data "$core" media mount --uuid "$uuid" --serial "$serial"
```

Choose `mount`, `unmount` or `eject`. The default is a dry run. Only `--apply` invokes the operation. Use expendable fixtures. On macOS manage mounts in Disk Utility and rescan.

**Read-only Samba configuration.** Use a dedicated, existing folder outside Core and a separate nonprivileged Samba account. Choose one private client address. Review generated configuration and the effective host policy with `testparm` before manually activating a share. The example prints a stanza to standard output.

```sh
"$operator" --data "$core" smb-config --folder "$folder" --name photos --account alex --client 192.168.1.20
```

Core never edits Samba settings, opens a LAN listener or maps a Sketos login to an OS account. Samba manages sessions and credentials. A static stanza cannot monitor media replacement, prevent every nested mount exposure or revoke a live connection on Sketos suspension. Use a fixed dedicated folder with no sensitive descendants. Native macOS sharing, managed revocation, writes and Time Machine require further work.

**OpenZFS and Linux RAID.** Storage lists visible pools, datasets and Linux software arrays. The planner estimates single-vdev capacity for equal-size drives. It does not allocate disks. The CLI can request one nonrecursive snapshot of an existing dataset or a scrub of an existing pool. Check the target’s numeric GUID against `zfs list` or `zpool list` respectively.

```sh
"$operator" --data "$core" zfs snapshot "$dataset" --guid "$dataset_guid"
"$operator" --data "$core" zfs scrub "$pool" --guid "$pool_guid"
```

These commands default to a dry run. `--apply` rechecks the identifier and asks the installed utility to act with existing privileges. Snapshots retain blocks and scrubs generate substantial I/O. Verify completion using host tools. No disk formatting, array creation, disk replacement or automatic repair is available.

## Resource and trust boundaries

The [workspace](../src/workspace.rs) is a private, versioned JSON document published atomically under the Core lock. A separate marker detects a missing workspace. A damaged workspace leaves Core-only administration and backup available. The store rewrites the entire document on each change and does not target large libraries. A 24 MiB serialized limit is distinct from the resident memory consumed while handling a change.

Sessions launch a scope for one enabled app. Every operation checks its parent session, current account, enabled state, resource ownership and applicable grants. First-party code shares the console origin and is trusted. There is no third-party code sandbox. The OS owner and recovery custodian can read private content. A Sketos administrator can reset member passwords. Data on the running host is unencrypted by Sketos.

A Notes owner may issue one local key for a single note, read-only or read/write, valid for at most 30 minutes and bounded by the parent session. Issuing a new key replaces the old one. Sign-out, suspension, archive, explicit revocation, disabling Notes and server restart remove access. Use a disposable client and keep the key out of logs.

- `GET /resources/{id}` returns the same Markdown bytes as Notes, a strong ETag and a `describedby` link. The metadata URL returns a Turtle description under the same authorization.
- `PUT` requires a write key, `Content-Type: text/markdown` and the exact ETag in `If-Match`. Missing and stale conditions return 428 and 412. Preserve the losing edit locally.
- These are [Solid interoperability experiments](solid.md). The private bearer key, HTTP loopback address and single-resource endpoint do not implement Solid-OIDC, HTTPS, Pod discovery, WAC or ACP. No full Solid client compatibility is claimed.

Use [the review plan](verification.md) before enabling real household workloads.
