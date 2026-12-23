# ADR 0002 · Begin with existing volumes and independent backups

**Status** · Proposed, 2026-12-11. Requirements R1, R2 and R5.

## Context

A household might have one internal disk, a removable library or an existing NAS. Requiring a dedicated array would exclude useful machines and turn setup into a potentially destructive migration. A mirror can carry an accidental deletion to both drives.

## Proposal

Support a managed directory on an existing volume and a separate read-only reference mode. Establish a portable, verified recovery set before offering destructive pool management. Discover optional array capabilities per host and begin with health reporting.

## Alternatives and consequences

| Approach | What it simplifies | What it costs |
| --- | --- | --- |
| Require one managed filesystem | Common snapshots and health behavior | Reformatting, platform lock-in and a higher entry barrier |
| Build a portable software RAID layer | Uniform product controls | Responsibility for data integrity through hardware failure, repair and upgrades |
| Adapt to existing volumes | Easier evaluation and non-destructive migration | Host-specific durability and capability tests, plus careful handling of missing mounts |

The proposed approach sacrifices some uniformity. It also makes the owner choose an independent backup destination before Sketos can claim protection from loss of the primary host.

## Validation and review

Run [the replacement-host drill](../storage.md) across two supported host profiles. Include filenames differing only by case, unavailable volumes, an interrupted import and unsupported metadata. If a destination cannot represent the source losslessly, provide a preflight report and preserve the original. Reconsider a narrower managed storage format if recovery repeatedly fails.
