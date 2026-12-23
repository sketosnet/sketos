# Core architecture

[Project overview](../README.md) · [Design decisions](decisions/README.md)

**Requirements** · R1–R9. The core must protect household data across first-party apps, extensions, Solid clients, restores and changes of hosting provider.

**Selected for this design** · Use [Rust for the core and recovery reader](decisions/0003-core-language.md). [Node.js stays optional](decisions/0005-nodejs.md). A new installation should need neither a language toolchain nor an online package registry.

## Runtime boundary

[ADR 0007](decisions/0007-standalone-core.md) requires a useful server with every application absent. The service owns setup, sessions, administration and the shared platform interfaces. Applications depend on Core. Boot, update and recovery must never import an app, invoke its parser or depend on its database being available.

```mermaid
flowchart TD
    Console["Local administrative UI"] --> API["Core administration API"]
    API --> Policy["Identity and authorization"]
    Policy --> State["Settings and directory"]
    Policy --> Storage["Core volume checks"]
    Policy --> Cache["Cached admin readings"]
    Monitor["Host sampler"] --> Cache
    Inventory["Storage inventory"] --> Cache
    Monitor --> History["Disposable local history"]
    State --> Archive["Encrypted Core backup"]
    Archive --> Restore["Offline recovery reader"]
    Restore --> Destination["Fresh Core directory"]
    Updater["Local source updater"] --> Builds["Tested program versions"]
    Builds --> Server["Running Core service"]
    Server --> API
```

**Current implementation.** The [listener](../src/bin/hearth-server.rs) binds only to loopback. The [service](../src/bin/server/service.rs) verifies setup authority, authenticates sessions and restricts administrative operations. The [Core module](../src/core.rs) holds one instance lock, validates a bounded directory and publishes settings through a synced temporary file on the same volume. Login sessions stay in memory and expire at restart. A restore creates a different instance and requires new credentials. The updater and recovery reader run separately.

Core retains the v0.1 settings format, a small serialized configuration document for one writer and at most 64 accounts and 64 groups. Each durable change rewrites it. A private OS account and trusted local filesystem are assumed. This representation is unsuitable for large collections or multiple writers. The [SQLite resource experiment](../src/store.rs) is exercised by the CLI tests only. It has no HTTP handlers in Core and performs no Markdown processing. Its experimental users have no Core authority.

**v0.2 monitoring boundary.** The [host workers](monitoring.md) publish cached observations. A single local service owns sampling even when no applications or dashboards are running. Administrator reads and rescan requests use the same policy as account administration. Only numeric summaries go to a separate, disposable SQLite database. No app, mount operation or privileged helper participates. [ADR 0008](decisions/0008-host-observation.md) records the trade-offs.

**v0.8 implementation.** [Bundled views](../web/apps.js) obtain per-app credentials from the [session service](../src/bin/server/service.rs). The [optional resource store](../src/workspace.rs) preserves owner, item ID, revision order and read grants. It keeps one shared local SQLite catalog for app metadata and immutable original bodies under a server Data folder with per-app subfolders. The SQLite folder is shown as Library in Storage settings. The earlier SQLite trial remains an engineering fixture. A per-server marker and instance binding help detect loss or substitution. This design trades throughput and write amplification for a simple consistency boundary during early testing. The host integration CLI is separate from HTTP dispatch.

**Target after Core validation.** Retain [one authoritative host](decisions/0006-single-host.md). Introduce a shared resource contract before attaching clients. Keep control state available when application data is unavailable. Give each application a scoped identity. Never provide browser administration credentials to an app.

```mermaid
flowchart TD
    A["Optional first-party app"] --> C["Scoped resource request"]
    B["Independent Solid client"] --> D["Solid adapter"]
    D --> C
    E["Approved extension"] --> C
    C --> F["Account and app authorization"]
    F --> G["Resource operations"]
    G --> H["Content and revision history"]
    G --> I["Durable work queue"]
    I --> J["Restricted workers"]
    H --> K["Consistent backup of data and policy"]
```

## Target boundaries and data ownership

| Responsibility | Owns | Constraint |
| --- | --- | --- |
| Identity and policy | Principals, memberships, grants, sessions and revocations | Resolve the person and the calling app independently. Recheck each operation. |
| Resources | Stable IDs, owners, revisions, relationships and deletion state | One authoritative representation per resource. Every write path uses the same conflict rules. |
| Host integration | Performance instrumentation, device and volume identity, lifecycle, file durability and optional storage controls | Discover capabilities. Isolate privileged disk management from normal requests. |
| Background work | Pending operations, retry limits, checkpoints and cancellation | Recheck authority before reading or publishing. Rebuild derived output after loss. |
| Recovery | Consistent backup points, integrity proofs, schema versions and restore plans | Capture content, identity and policy together. Keep recovery usable independently of the running service. |
| Protocol adapters | Mappings to public identifiers, formats and external identities | Refuse operations that would broaden access or silently discard data. |

A [household snapshot](preview.md) captures identities and content under the same lock. The Core archive remains available separately for server state alone. The offline recovery reader requires fresh credentials.

## Deployment boundaries

| Unit | Access it needs | What happens if it stops |
| --- | --- | --- |
| Local service | Write its own metadata, managed content and private staging. Open authorized reference roots read-only. | Clients keep drafts. Restart recovers durable state before serving requests. |
| Restricted worker | A single input and temporary output, a deadline and a job lease. No direct policy or database access. | Derived data can lag. A retry requires a fresh access check. |
| Privileged host helper, if needed | A small set of separately approved, typed host operations | Disable the affected storage controls. Normal reads and writes use existing mounts. |
| Remote connector, if enabled | Scoped routes to expressly published services | External access drops. Local service and recovery continue. |
| Recovery reader | A backup, separate unlocking material and an empty destination | Source and existing installations remain untouched. A partial restore stays isolated. |

On startup, verify store identity and exclusive writer ownership before migration or cleanup. A missing store enters a visible unavailable state. Only an explicit initial setup may create one. On shutdown, stop accepting writes, finish or abort pending publications, release leases and leave interrupted jobs recoverable. Treat abrupt power loss as a regular test case.

Use a durable local queue with retries, deadlines and a per-job budget. Prioritize sign-in and interactive saves over scans. Limit concurrent jobs and total queued bytes. Checkpoints make imports resumable. After repeated failure, show the failing item and allow the owner to retry or skip it. A queue restart never implies permission to send email or publish a share.

## Future application example · One write from editor to search

1. The editor submits the note ID, expected revision, operation ID and changed Markdown. Authenticate the session, resolve the acting app and check write permission.
2. Check the current revision and available space. If another editor saved first, preserve both edits for review. Retrying an identical operation returns the prior outcome after checking access. Reusing its ID with different content fails.
3. Stage bytes on the intended volume. After durable storage succeeds, publish the revision reference, digest, ownership and pending indexing work together. Serialize the final permission and revision checks with publication.
4. Acknowledge the save only when the revision is recoverable after restart. An interrupted staging step leaves the old revision readable. Reconcile unreferenced staged content before reclaiming it.
5. Index asynchronously. Search checks current access before returning titles or snippets. An index failure delays discovery while the note remains readable by ID.

A database transaction alone cannot guarantee a separate file write survived power loss. Each storage adapter must demonstrate the ordering, restart and cleanup behavior above. A storage engine that keeps both together is another candidate.

## Host support and packaging

| Environment | Proposed test | Evidence needed before a support claim |
| --- | --- | --- |
| Older 64-bit PC or Intel Mac running maintained Linux | Baseline installation on a low-memory host | Idle memory, import load, disk removal, service restart, backup and restore |
| Current macOS on Apple silicon | Native install beside ordinary desktop use | Permissions, sleep and wake, volume remount, local discovery, update and rollback |
| Legacy Intel macOS | Isolated compatibility experiment with synthetic data | Actual dependency and UI compatibility, security maintenance status and explicit limits |
| Other hosts and NAS devices | Evaluate individually | Architecture, OS lifecycle, filesystems, package format, testing capacity and isolation support |

Record CPU architecture, OS build, enabled features and storage type with each result. Test the portable feature set separately from optional host tools. A missing RAID or sandbox facility should disable the associated feature with an explanation.

Use the [resource contract](resource-contract.md) for conflict, authorization and replay rules. The [verification plan](verification.md) defines the initial host trials. Database, web framework, process supervisor and package format remain open.
