# ADR 0008 · Observe the host before managing storage

**Status** · Accepted product direction, 11 December 2026. The owner approved bringing performance monitoring and storage discovery into Core together. The collection intervals, retention policy and providers are engineering choices under evaluation. R1–R5 apply.

## Context

A slow file copy can reflect CPU load, memory pressure, a network bottleneck or disk contention. A volume’s capacity alone cannot distinguish these. The administrator needs evidence even when every app is stopped. At the same time a drive name can be reused, and several mount points can draw space from one pool.

## Decision

Keep one [sampler and inventory](../monitoring.md) inside the unprivileged service. Let administrators read shared snapshots and request a rescan. Store bounded numeric aggregates locally and keep them disposable. Never use inventory rows as authorization to operate on disks. Introduce management in later [storage milestones](../roadmap.md), with identity revalidation, host-specific permissions and recovery drills.

## Alternatives and consequences

- Sampling on page load would save some idle work, but lose evidence of unattended stalls and multiply the work across browsers.
- A dedicated monitoring stack can support longer retention and richer queries. Making it a prerequisite would add another service, update path and database to every small host. Revisit an optional export interface if operators need it.
- Combining discovery and management would reduce the time to an interactive setup wizard. It would also give a classification error immediate consequences for user data. Keep discovery useful on hosts that may never expose privileged controls.

Activity times are sensitive. Bound retention, restrict access to administrators and exclude metrics from backups. The trade-off is loss of recent unflushed history or the entire cache during recovery.

## Review triggers

Measure idle CPU, disk wakeups, battery impact and resident memory on the M2 and older Linux hardware. Reduce the sampling rate or isolate a provider if collection disturbs sleep, exceeds the [small-host budgets](../verification.md) or stalls Core. Reconsider the storage graph if a shared container, virtual device or drive replacement is presented misleadingly. A device label alone must never select a target for a destructive action.
