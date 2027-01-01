# Roadmap and acceptance tests

[Project overview](../README.md) · [Requirements](vision.md) · [Decisions](decisions/README.md)

**Direction agreed on 11 December 2026.** Keep Core useful on its own. Bring performance monitoring and read-only storage discovery into the same release so an administrator can diagnose a slow server before changing its storage. These versions express the intended order of work. Each needs its own verification before release.

**Proposed application.** The [Finances roadmap](finances/README.md) has its own design review, accounting and recovery checks. It has no assigned release yet.

## Next milestones · 12 December 2026

The Mac service is on main. Its system account and loopback-only console are the starting point. These milestones are development targets. A later feature can be tested on loopback before an earlier release is ready. A version number alone never enables network access or disk changes.

| Milestone | First usable increment | Evidence still needed to ship |
| --- | --- | --- |
| v0.9 · Security and recovery | Protect enrollment, change passwords, revoke sessions and app keys, isolate throttles, preserve task revocation and verify archives without a live workspace. Track assignment withdrawal, enrollment, sessions, throttling, save failures, task restoration and offline verification. | Exercise faults before and after publication, session expiry, offline recovery, full revision histories, a cold boot, clean removal and a supported replacement for the deprecated Mac policy. |
| v0.10 · Local networking | Name the server, validate a separate host label, distinguish the reachable address from a proposed one and keep all listening local by default. | Opt-in LAN access, HTTPS trust on a second device, Bonjour conflict handling, origin checks, and immediate shutdown of LAN access. Visitor content needs separate, explicit publication rules. |
| v0.11 · Household identity | Restrict each app by group. Apply the same checks to navigation, launch, existing credentials, linked notes and the Files view. | Prove authorization across independent clients, including removal, restoration and group changes. Never imply that app membership grants read access to every item. |
| v0.12 · Storage and recovery | Add opt-in scheduled household snapshots and show their coverage, limits and failures. Keep original disks outside the write boundary. | Verify a separate destination, retention, loss of the primary disk, external drive identity and opt-in SMB revocation on real hosts. RAID work retains the v0.5 requirements. |
| v0.13 · Application platform | Give the six bundled apps a catalog with permissions, installation state, reversible disablement and removal that preserves records. | Verify package provenance, an isolated third-party runtime, interrupted upgrades, data export and a return to zero apps. Keep third-party code execution disabled until then. |
| v0.14 · Photos | Start with a read-only folder and an exportable journal entry linked to a photo. | Validate originals, Live Photos, phone backup and separate private and family libraries. |
| v1.0 · Distribution | Repeatable setup and verified offline recovery on supported hosts. | Signed releases, notarization, safe automatic updates with rollback, accessibility, independent review and the household drill below. |

**[First household trial](preview.md).** On a disposable server, enroll a household, grant one member an app and share one item. Verify a second member cannot read it. Withdraw access, restart and restore to a fresh store. After the network checks pass, repeat from a phone on Wi-Fi with an authenticated local address. A local backup cannot protect against loss of the disk holding both archive and key.

## Interface work across milestones

Follow the [minimalist design brief](appearance.md) across Core and the six bundled apps. Build shared theme support into the new layout from the start. Ship per-account Green and Purple accents first, then Comfy, Normal and Tight spacing and text presets. Verify each combination on desktop and phone.

## Baseline through v0.8

The v0.8 development preview advanced the application work alongside host validation. Version numbers below identify the planned capabilities. A working preview does not establish that a release gate has passed.

| Milestone | Running in the development branch | Outstanding evidence or features |
| --- | --- | --- |
| v0.3 | Device inventory, Linux partition and APFS relationships, history and alerts, optional SMART, Linux USB operations with dry-run default | Physical unplug and replacement drills, bridge coverage, durable identifiers on more hardware, native Mac mounting |
| v0.4 | Restricted read-only Samba configuration generator for one OS account and client | Live LAN qualification, native Mac sharing, coordinated permissions and revocation, writes, Time Machine |
| v0.5 | Pool and dataset inspection, Linux RAID state, layout estimates, explicit snapshot and scrub requests | Physical ZFS trial, verified failure handling, creation and replacement controls |
| v0.6 | Authenticated household snapshots, replica verification, offline restore with shares withdrawn | Scheduling, pruning, second-host and independent-media trials |
| v0.7 | Optional shared resources, revocable scopes, item grants, conditional Markdown and linked Turtle metadata | Full Solid authentication and client testing, durable jobs, isolated third-party packages |
| v0.8 | All six apps can be enabled separately, store local content, export and return the server to zero apps | External mailbox sync and submission, recurring calendars, directory-scale imports, accessibility and full household drill |

## Earlier milestones

| Stage | Deliverable | Evidence to proceed | Requirements |
| --- | --- | --- | --- |
| v0.1 · Standalone Core | Setup, accounts and groups, local console, zero applications, update, rollback and recovery | Pass [C1–C6](mvp.md) on the chosen host. Keep these checks as regressions in every later build. | R1, R2, R4, R5, R9 |
| v0.2 · Performance and discovery | [Host metrics and history](monitoring.md), mounted volumes and whole devices, read-only refresh | Compare samples with host tools. Exercise gaps, hot-plug, insufficient access and restart. Measure idle cost on the M2 and a low-memory Linux host. | R1, R2, R3, R4, R5 |
| v0.3 · Storage Manager | Identify devices, partitions, containers, pools and filesystems. Surface health, capacity alerts and mount state. Introduce safe mounting on validated hosts. | Correctly distinguish moved, missing and replacement drives. Demonstrate that failed mounts and unavailable health data cannot trigger writes to the wrong target. | R2, R3, R5 |
| v0.4 · SMB file sharing | Opt-in LAN shares for selected directories, account mapping, read-only access first. Qualify writes and Time Machine separately. | Demonstrate denied paths, revocation on existing connections, external edits and offline recovery. Keep Core secrets and administration private. | R2, R4, R5 |
| v0.5 · ZFS and RAID | Inspect existing pools first. On supported hosts, plan mirrors or RAIDZ layouts, datasets, snapshots, scrubs and disk replacement. | Use disposable devices to demonstrate wrong-disk refusal, degraded operation, interrupted replacement and restore before enabling changes. | R1, R2, R5 |
| v0.6 · Backup and disaster recovery | Independent, versioned backups, replication, recovery reports and a replacement-host guide | Recover from loss of the entire primary pool. Verify data and ownership. Prevent older permissions from reopening shares. | R2, R4, R5 |
| v0.7 · Shared platform | Scoped application identities, resources, background jobs, package lifecycle and the [Solid profile](solid.md) | Use an independent client. Prove revocation, removal of an inert package and recovery offline. | R1, R2, R4, R5, R7, R9 |
| v0.8 · First-party applications | Files and Notes first. Follow with People, Events, Tasks and Mail. | Pass H1–H7 below, portable export, accessibility and removal of the last app. | R2, R3, R4, R6, R7 |

**Dependencies.** The v0.1 backup protects Core settings and identities. Independent, tested copies of test data are required before exercising disk changes. The v0.6 milestone makes broader recovery a product feature. Hosts without a supported pool manager keep the rest of Core. [Storage design](storage.md) explains why SMB can work on existing filesystems independently of ZFS.

**Later, separately gated.** Owner-managed remote access requires revocation, renewal and WAN-outage tests. A hosted address or relay stays optional and must demonstrate provider exit, disclosed operator visibility and sustainable costs (R8). A curated catalog starts with a restricted media extension and needs isolation, upgrade interruption, removal and export tests (R9). Resolve licensing before external distribution.

## Test server updates

The [source updater](updates.md) lets a developer exercise the same household before and after an upgrade. For Core, verify accounts, groups, settings, backup readability, revoked sessions and offline rollback. Include content and grants once applications exist. A passing test of binary replacement leaves signed distribution, migrations and recovery from power loss open.

## Later household release drill · H1–H7

Run this after the shared platform and first applications exist. Keep these scenarios separate from the standalone Core gate. Use disposable fixtures. Preparing a release from live family data would create unnecessary risk. Retain the build ID, host profile, test inputs, expected digests, observed results and elapsed times.

| ID | Exercise | Pass condition |
| --- | --- | --- |
| H1 | Disconnect the WAN. Enroll Alex and Bea. Save a note and a separate photo. | A restart preserves content and ownership. Sign-in and export still work. |
| H2 | Grant Bea read access to the note. Link the private photo from it. | Bea can read the note but cannot edit it, retrieve the photo, see a private thumbnail or list adjacent items. |
| H3 | Edit as Alex via an authorized independent Solid client while another editor holds an earlier revision. | One current revision emerges. A stale write cannot silently replace it. The conflicting draft is recoverable. |
| H4 | Interrupt a save, fill the test volume and disconnect the import disk. | The last acknowledged revision survives. The UI reports incomplete work. Reconnection creates no duplicates or mass deletions. |
| H5 | Take an independent backup. Revoke Bea's grant. Retire the disposable test host. | [Recover offline](storage.md) from the older backup without reviving the withdrawn grant. Owner access and file digests match. |
| H6 | Re-enroll a member and grant access afresh after explicit review. Repeat with damaged backup data and an incorrect recovery key. | Verified access works. Failed recovery never replaces healthy data or reports false success. |
| H7 | Export the notebook and attachments without Sketos. | A separate Markdown editor opens the content. An owner can identify missing dependencies from the export report. |

If migrating an earlier installation, add the [read-only migration drill](migration.md). H3 may use a controlled test network with its own issuer. Repeat H1 and H5 without it. The external client must not become a dependency of local access.

## Decisions to take first

1. Validate the standalone server on Apple silicon. Review the proposed [small-host budgets and release checks](verification.md). Record the exact host, OS, storage profile and fixture before accepting a baseline.
2. Validate device identity and agree on a privilege boundary before exposing controls. Identify the minimum recovery kit and how to demonstrate that a household can actually use it.
3. Choose which Solid client, authorization model and resource operations will be tested first.
4. Decide how a built-in mailbox should behave when a provider is offline, and what data the owner expects to recover.

Review [architecture decisions](decisions/README.md) as evidence arrives. A failing gate narrows a feature claim or triggers a redesign. Record the result either way.
