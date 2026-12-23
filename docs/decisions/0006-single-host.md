# ADR 0006 · Start with one authoritative host

**Status** · Proposed, 11 December 2026. R1, R2, R4, R5, R7 and R9.

## Context

One household may own a server, a NAS and a faster machine for media processing. A second computer can add capacity. It also introduces network partitions, stale permissions and the possibility of two machines thinking they own the library. These issues complicate the first recovery exercise.

## Proposal

Run one modular application service on one host. Route all writes through an authoritative local metadata store with a single writer. Keep the policy and revision decisions in the same consistency boundary. Give the independent offline reader a narrow shared format library. Isolate untrusted applications and media tools outside the core. Keep remote connectivity replaceable.

A NAS can hold an independent backup or a referenced collection once its adapter is tested. Exclude shared live metadata on network filesystems from the initial profile. A sleeping host makes the service temporarily unavailable. Show that state honestly and require an explicit, verified transfer of authority to a replacement host.

## Alternatives and consequences

| Alternative | Benefit | Why defer |
| --- | --- | --- |
| One process including third-party code and parsers | Easy to start and debug | A faulty decoder or plugin can affect authentication and original files. |
| Many independently deployed services | Independent updates and scaling | More credentials, upgrade ordering and cross-service recovery before the first household has saved a file. |
| Multiple active home servers | Continued writes while one machine is down | Conflicting edits, partitioned revocation and recovery ownership need a substantially different design. |

The proposal creates one availability bottleneck and one trusted core. Reserve capacity for sign-in and interactive saves, bound background work and make restore practical. A separate process alone provides little isolation without OS restrictions.

## Validation and review

Start two instances against one store. Exactly one may write. Remove the storage volume, restart both, then reconnect it. Neither may initialize a replacement store silently. Bring a retired host back after recovery and verify that clients require a deliberate trust decision.

If the service cannot meet the [small-host budgets](../verification.md), measure which component is responsible. Consider moving a bounded, retryable job to another machine before splitting policy or allowing multiple writers. Require a new decision covering partition behavior, revocation and restore before adopting distributed writes.
