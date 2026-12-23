# ADR 0007 · Run Sketos Core with zero applications

**Status** · Accepted product direction, 11 December 2026. The project owner approved a standalone Core milestone before application development. R1–R7 and R9 apply. The delivery sequence in the [roadmap](../roadmap.md) changes accordingly.

## Context

The first prototype started by enrolling two example users and saving six example items. Its HTTP server knew about Markdown, its store produced note previews and its home screen was a library. Requiring those choices at boot would couple sign-in, upgrades and disaster recovery to an application. A broken application could make the server impossible to administer.

## Decision

A new installation starts with an administrator setup screen and an empty application inventory. Core must remain useful with all applications absent, disabled, incompatible or offline. It owns the administrative interface. First-party applications can eventually ship in a default bundle and remain independently disableable.

| Capability | Core owns | An application owns |
| --- | --- | --- |
| Identity | Account IDs, sign-in, sessions, group membership, app identities and access decisions | People owns contacts, relationships and address books. A contact may have no account. |
| Storage | Volume health, capacity, write safety, stable resource IDs, revisions, grants and recovery | Files owns browsing, naming workflows and import UX. Notes owns Markdown editing, previews and attachment semantics. |
| Time and work | Job leases, retries, deadlines, cancellation and delivery infrastructure | Events owns calendars, invitations, recurrence and time zones. Tasks owns due dates and assignments. |
| Maintenance | Server lifecycle, diagnostics, backups, update policy and compatibility checks | Each app declares its data, capabilities, health, export and migration requirements. |
| Interoperability | A common authority for native and Solid access, including revocation | Each app specifies its domain formats and how shared objects are represented. |

This table sets responsibility. See the [MVP evidence](../mvp.md) for what actually runs today.

Administrative access grants authority over the service. A future private resource still needs an independent permission check. Each built-in app must use the same scoped operations as an extension. Disabling an app withdraws its routes and job authority, preserves its data and leaves the server manageable. Package deletion and household data deletion require separate decisions.

Keep [one modular Rust service](0006-single-host.md) initially. An app boundary does not require a microservice per app. Isolate privileged host operations and less trusted packages when their authority differs. Keep the updater and recovery reader usable while the service is stopped.

## Alternatives

| Choice | Zero-app operation | Recovery and upgrade cost |
| --- | --- | --- |
| Keep the library as the server | Fails on a clean host without the library | Server maintenance depends on app setup and parsing |
| Give every app its own identity and storage rules | Server can start alone | Conflicting grants, duplicate data, independent recovery formats and multiple sign-ins |
| Share platform services and keep domain code optional | Passes with an empty inventory | Requires a stable permission, version and backup contract before the first app |

## Consequences

The legacy library remains separate. Core setup never imports it, enrolls its users or scans its data. The command-line resource experiment remains available for durability and interoperability work. Its trial credentials grant no administrative authority. Integrate that experiment through Core's identity and resource boundaries before enabling an application. Avoid a second live identity system or a second writable copy of an object.

The change preserves [Solid as a foundation](0001-solid.md). Exercise a neutral resource against the common access rules before introducing an editor. Continue the full household exercise after the first apps arrive.

## Validation and review

Run the [Core acceptance checks](../mvp.md) from a clean directory, without a package registry or user content at runtime. Repeat after restart, upgrade, rollback and offline recovery. Fail the boundary if an application, its data, or a remote provider is required for administration. Reconsider process placement when a failing app can exhaust control-plane resources, block sign-in or bypass a grant.
