# Storage, RAID, backups and recovery

See [Family files and identities](family.md) for shared Files and Notes, optional Debian accounts and the limits of disk ownership. The versioned Files and Notes catalog described below applies to Personal.

[Project overview](../README.md) · [Access rules](identity.md) · [Proposed recovery decision](decisions/0002-storage.md)

**Requirements** · R1, R2, R5. Keep originals usable outside Sketos. Explain what is protected, what could be lost and when recovery was last demonstrated.

See [large files and existing-file registration](large-files.md) for the implemented Files transfer/catalog APIs, and [migration from The Vault](migration.md) before bringing over an existing library.

**Implementation status.** The [v0.8 operator guide](preview.md) describes tested inventory behavior and the experimental CLI commands. The sections below distinguish the original requirements from later management targets. The console has no privileged command endpoint.

## Originals and Library

**Admin → Storage** has two rows, each with a volume and a folder within it:

- **Originals** — This is where your originals are stored. Default: `<Core>/Data`.
- **Library** — This is where information about your files is stored. Default:
  `<Core>/Meta`. The internal configuration/API name remains `meta`. The Originals API name is `data`.

Each app selects a relative subfolder under Originals in **Applications → app → Settings**. Defaults are `Files`, `Notes`,
`People`, `Events`, `Tasks` and `Mail`. Nested names such as `Writing/Notes` work.
The app's settings preview its complete Originals path. Storage only edits the two global roots. Labels and descriptions are
centralized in `storageTerms` in `web/admin.js` for later terminology changes.

Below the save controls, **Connected volumes** shows simple capacity graphics for
this computer, mounted network shares and connected local volumes. Each card
shows total and available space. Read-only removable volumes remain visible;
operating-system volumes are hidden. RAID/ZFS planning, share setup, physical
device details and Core maintenance controls are not part of this Storage tab.

Data can be on a mounted network share. The Library must be on a supported local
filesystem; the server rejects remote Library locations even when entered by hand.
The local Library uses SQLite write-ahead logging (WAL) with durable commits. Readers can retain their snapshots while writes are committed. Use Sketos's Library database snapshot for a consistent standalone backup while the service is running. Storage relocation checkpoints and seals the database before moving it.

There is one `hearth.sqlite` database for all app resource metadata, with related
tables for resources, revisions, fields, read grants and installed apps. Original
bodies are stored as files, including Markdown for Notes and unchanged imported
bytes for Files. Small managed bodies are immutable and checksum-named. Large uploaded originals use generated paths; registered files retain their existing paths. Edit managed originals through Sketos.
Authentication, server settings and recovery keys remain private Core state.

Disk suggestions omit macOS system/recovery volumes and Linux virtual/system
mounts. **This computer** always provides the local root volume; for example, choose it and enter `Library/Sketos`. The folder fields still accept writable locations such as
`/Library/Sketos/Meta` or `/var/lib/hearth/meta`; filtering suggestions does not
prohibit folders on the operating-system disk. A new final folder can be created
when its parent already exists and is writable. Network mounting, credentials
and reconnecting shares remain operating-system tasks. Network capacity is queried
as the server user by a bounded filesystem probe; it does not require administrator
privileges.

**Save and move** relocates the managed original files and the SQLite database.
On the same filesystem it uses the OS rename operation; cross-filesystem moves
use the platform's `mv` utility. No custom file-transfer loop is implemented.
Managed source files are removed by those operations. Untracked files are kept;
empty old app directories and storage folders are removed automatically.
Cleanup is recorded separately before the move journal is cleared. Temporary
permission/busy errors leave a persistent cleanup task, retried when the workspace
is opened and by the server’s once-a-minute maintenance. A cleanup failure does
not block writes to the moved library. Storage shows a note while cleanup is
pending. Active storage/app folders, mounted-volume roots, symlinks and folders
containing unrelated files are protected.

`revisions.body_file` contains relative filenames. The shared roots and app
subfolders live in the `settings.plan` row. A move updates that row and an
internal move-identity row; it does not rebuild resource, revision or sharing
rows. The Core pointer is updated when the Library changes. The SQLite file is
closed during the filesystem move and reopened for the location transaction.

A private Core move journal lets Sketos resume a partial operation after an
interruption; its file list comes from tracked resources, never an unrestricted
directory traversal. Pending moves block stale workspace writes. Reconnect any
missing source/destination volume to finish recovery. Conflicting unrelated
files and databases are rejected before starting. Copies left by the earlier
prototype are not automatically discovered or deleted from historical locations.
Backups retain their independent copies and restore to default storage roots.

**Save and reset** clears tracked resources, sharing and revision history in the
active Library after confirmation. Original files remain on disk; app installation
and server accounts are kept. Earlier inactive Library copies and backups are not
securely erased by this action.

On macOS source deployments, Save automatically requests native system
administrator authorization if the selected local Library folder needs setup.
The authorized helper only creates or prepares that one directory, uses directory
file descriptors to reject symlinks, and never recursively changes ownership or
claims another account's folder or an administrator-owned nonempty folder.
Credentials are handled by macOS, not the web form, HTTP API or Sketos database.
The helper exits after setup; the normal server stays unprivileged. The save is
retried only after authorization, without holding the server-wide operation lock.
SMB originals use exclusive file creation and ordinary file/directory fsync, so
neither hard links nor macOS F_FULLFSYNC support is required on the share. SQLite
metadata and Core continue to use their local-disk durability path.

This development schema replaces the earlier JSON prototype; no legacy content
migration is included. The current packaged Mac service remains restricted to
its provisioned data directory, with external folder settings read-only until its
installation/sandbox integration is extended.

## Current Core volume

The [Core trial](mvp.md) operates inside a private directory on one existing local filesystem. Setup takes its path from the launcher. The console shows volume capacity, available space and a configurable warning threshold. A manual check compares the live instance marker, lock file identity and settings before syncing and rereading a temporary file. This does not assess physical disk health or establish removable-volume identity across cold starts. The operator must check the original path and disk before startup.

The [recovery drill](updates.md) covers Core settings and identity records. Application data, imported originals, the earlier library and the separate resource experiment remain outside the Core archive. The following sections describe the longer-term storage design.

## From discovery to storage management

**Current build.** The [discovery view](monitoring.md) separates mounted local filesystems from whole devices. It never totals the volume rows. APFS volumes can share container capacity and several devices can back one filesystem. Device names can change after a reboot. The Core badge indicates the best matching visible mount path. It is a hint, never evidence that a particular drive is safe to change. Rescan refreshes metadata without reading the contents of user files. The existing **Run check** action separately writes a temporary probe inside Core’s own directory.

**v0.3 target.** Build a graph of device identities, partitions, containers or pools, filesystems and mount points. Represent unknown relationships explicitly. Surface SMART or pool health only when a provider can report it. A successful capacity probe gives no evidence about impending drive failure. Track last-seen time and an offline state for known media. Recheck identity on use to catch swapped disks and reused paths.

Start with observation. Add mounting and safe ejection behind host capabilities. A separately authorized helper may perform a narrow, typed operation after rechecking the plan, device identity, access policy, busy handles and affected shares. Keep general shell execution and elevated privileges out of the web server. On failure, stop and show what actually changed.

## SMB sharing · v0.4 target

Share a selected directory on a mounted volume or dataset. Keep the administrative listener private. Use a host adapter for native macOS sharing where feasible and Samba on Linux. Validate each adapter independently. Basic SMB should work on existing supported filesystems without requiring a ZFS pool.

- Start disabled. Require an explicit LAN scope, named share, mapped OS identities and per-user or group permissions. Begin with read-only access. No guest access or automatic WAN exposure. Never export a raw device, Core state, keys, backups or an internal object store.
- A Core account needs a deliberate mapping to an SMB principal. Evaluate effective filesystem permissions alongside share rules. Keep credentials separate. Verify denial across path aliases, links and nested mounts. Revocation must address existing sessions and open handles as well as future logins.
- Start with ordinary user-managed folders. Writable exports introduce edits outside Sketos’s resource API. Reconcile renames, deletes, concurrent writers and interrupted transfers before allowing a managed library to be modified through SMB. Disable a share when its backing volume disappears.
- Validate Time Machine as a separate capability with its own destination, quota, reconnect and restore tests. Ordinary SMB file transfer does not establish Time Machine compatibility.

## ZFS and RAID · v0.5 target

Prioritize a maintained Linux host with OpenZFS and direct visibility of the member disks. Keep ZFS optional on macOS pending installation, update and recovery tests. Owners using an existing APFS, HFS+ or Linux volume can continue using the portable features.

Model a ZFS pool as one or more top-level storage groups (vdevs) with datasets above them. A mirror duplicates data across members. RAIDZ distributes data and parity across the members of a vdev. Show usable capacity estimates, fault tolerance **per vdev**, replacement constraints and the consequences of losing a whole data vdev. Treat host software RAID and hardware RAID as separate providers. A controller exposing a single logical drive can hide physical failure information.

Creating a pool can destroy existing partitions and files. Never offer in-place conversion of a populated external drive as a shortcut. Start with existing-pool inspection, degradation reporting and scrub progress. Before enabling creation, require independently verified recovery media, a plan listing every target and affected mount, exclusion of boot and Core devices, explicit owner confirmation and a fresh identity check immediately before execution. Exercise cancellation, lost power, replacement, resilvering and a second fault on disposable disks. Snapshots, redundancy, replication and verified offline backups must remain separate indicators.

## Start with a storage location

**Proposed default.** Let the owner choose a directory on an existing volume. Show free space, volume identity, access mode, expected growth and backup destination before copying anything. Default to a non-destructive preview. Never initialize or repartition a disk during onboarding.

| Choice | What Sketos can do | What recovery must cover |
| --- | --- | --- |
| Reference existing files read-only | Catalog items where they are. Keep captions and edits separate. | Label originals as externally managed. Include them only when explicitly selected and readable. |
| Import a copy | Preserve source bytes, verify the destination, record provenance and keep the source intact. | Include managed originals, sidecars, relationships and revisions. |
| Manage a storage pool | Use a separately authorized, host-specific facility when supported. | Record layout and dependencies. Keep independent backups readable on another machine. |

On disconnect, mark a volume offline. A missing mount must never look like an empty library. Block writes to the vacant mount point and suspend deletion propagation. Revalidate volume identity on return. A different disk with the same label needs owner confirmation.

An interrupted import resumes from verified items. Keep same-name files with different content distinct. When a photo, motion clip and edit sidecar form a set, retain the originals and the relationship. A byte match can save storage but must never merge owners or grants.

## What a protection indicator means

| Mechanism | Helps with | Remaining exposure |
| --- | --- | --- |
| Mirror or parity array | Some drive failures, within the layout's tolerance | Deletions, host loss and corruption may affect the array as a whole. |
| Local version or snapshot | Reverting edits and accidental removal while history survives | Loss of the same storage pool or privileged deletion of history |
| Independent versioned backup | Recovery after primary loss if the backup is intact and accessible | Shared credentials, lost keys, missed files and untested restore procedures |
| Offline or off-site copy | A disconnected copy limits online damage. A separate site limits site loss. | A stale or incomplete copy still loses recent changes. |

Start with pool detection and health reporting where host APIs are trustworthy. Defer creating or rebuilding arrays until simulations cover wrong-disk selection, interrupted rebuilds, degraded reads and replacement. No RAID controls on unsupported hosts. Always present backup status independently.

## Proposed recovery set

- **Required data.** Content and retained revisions, stable resource IDs, member and group IDs, permissions, sharing policies, application data and configuration, Solid mappings, and schema versions. Include metadata that cannot be reconstructed, such as captions and album order.
- **Integrity and access.** Record a consistent recovery point, per-object digests, an authenticated manifest, required reader versions, omissions and any wrapped keys. Keep the recovery secret separately from the backup. Provide an independently usable reader and instructions.
- **Regenerated or invalidated.** Rebuild thumbnails, search indexes and caches. Discard live sessions, invitation tokens and queued outbound actions. Require fresh authorization for connectors and remote exposure.

Coordinate a consistent point across stores using a snapshot or a brief write barrier followed by retained versions. A backup cannot claim complete coverage when an included volume was missing. Keep earlier verified backups until replacement coverage and retention rules are satisfied. Limit the primary server's ability to destroy historical copies.

## Recovery authority and the limits of old backups

**Proposed first model.** The installation owner designates a recovery custodian during setup. Possession of the encrypted backup and separate recovery material may allow that person to recover every included household member's data. Disclose this before anyone stores private content. An application administrator does not gain a browse permission by virtue of that role. A household demanding secrecy even from its recovery custodian needs a different, per-user key model. Resolve that choice before real deployment.

Keep a recovery kit with a compatible offline reader, a way to verify it independently, human-readable instructions, format versions, backup location and an inventory of included volumes. Store the unlocking material separately. Test that a second supported machine can open a sample. Loss of the only unlocking material can make a backup permanently unreadable. Avoid a circular dependency on email, keys or instructions stored only inside Sketos.

A backup made Monday cannot tell us that someone lost access Tuesday. Even a perfectly authenticated manifest establishes only the state at its capture. A full restore therefore uses this sequence.

1. Verify the backup in isolation and show its time, coverage and known gaps. Reject unsafe paths, duplicate identities, missing required objects and incompatible reader versions. Allow explicit partial salvage only into a separate location with a visible loss report.
2. Establish a new store generation and fresh local administrative credentials. Keep previous sessions, external identity links, device credentials, delegated jobs, invitations, share links and remote routes inactive. Preserve stable person IDs and ownership. Keep member sign-in and group membership suspended until verified.
3. Re-enroll each person against the preserved identity through a local recovery process. Confirm current group membership. The resource owner or an explicitly authorized delegate reviews historical grants before enabling any. If identity or ownership is disputed, leave the item sealed for resolution.
4. Switch clients to the restored host only after verifying the prior host is retired or isolated. If it reappears, keep its changes separate and reconcile explicitly. Never merge two active writers by timestamp.

Restoring a single older file on a healthy server is different. Apply the [current authorization rules](resource-contract.md) and create a new revision without changing live policy.

## What a complete recovery point contains

Give each backup a unique ID and capture sequence. Pin immutable revisions and policy records for that sequence while copying. Include the recovery format version, app schema versions, store identity, object lengths and digests, references, exclusions and key descriptors in the authenticated manifest. Encrypt sensitive metadata as well as content. The choice of format, cryptographic suite, custody and rotation procedure needs a separate review.

Publish a completion marker only after independently reading back the destination and verifying the sealed manifest and its required objects. Until then retain the last complete point. Mark an unreachable required volume as incomplete. A verified copy and a successful full restore get separate dates. Retain a record of unprotected changes since the last complete point.

For the first trial, propose daily independent backups with seven daily and four weekly recovery points if capacity allows. Add an offline or off-site copy before relying on protection against destruction of the whole household site. Surface capacity shortfalls and an overdue warning after 24 hours without a complete point. Never delete the last verified point to create room for a new attempt. Measure actual elapsed recovery time before promising a recovery deadline.

## Replacement-host drill

| Step | Acceptance check |
| --- | --- |
| 1. Prepare | Use synthetic data with a private photo, shared note, edited revision and a temporary grant for a third person. Record expected bytes and access. |
| 2. Back up | Capture a recovery point on independent storage. Withdraw the temporary grant after the backup to test stale access. |
| 3. Lose the host | Disconnect the source and WAN. Start with a clean, supported replacement and locally available recovery tooling. |
| 4. Verify before publishing | Unlock with offline material. Validate manifest, capacity, versions and content. Stage into an empty destination. Stop on tampering or mismatched keys. |
| 5. Review access | Preserve owners and policy history. Quarantine restored grants until checked against known revocations and explicitly reconfirmed. Keep remote access off. |
| 6. Prove usability | Reconfirm only still-valid shares. Compare bytes and relationships, open the note independently and verify allowed and denied reads. Run again with one damaged object and check that loss is reported. |

Report the newest recoverable change, actual restore duration, missing items and tested date. Set recovery point and recovery time targets from household needs and measured results. Avoid assuming a successful copy equals a tested restore.

Further guidance on backup separation and restoration testing is available from the [Australian Cyber Security Centre](https://www.cyber.gov.au/publication/strategies-to-mitigate-cyber-security-incidents-mitigation-details).
