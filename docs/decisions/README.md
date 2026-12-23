# Architecture decision records

[Project overview](../../README.md) · [Requirements](../vision.md) · [Roadmap](../roadmap.md)

A decision record identifies the smallest choice being made, alternatives, consequences and a way to revisit it. The number is permanent. A decision can settle the product direction while leaving implementation open.

| ID | Decision | Status |
| --- | --- | --- |
| [0001](0001-solid.md) | Design around Solid interoperability from the beginning | Accepted product direction |
| [0002](0002-storage.md) | Begin with existing volumes and independent backups | Proposed |
| [0003](0003-core-language.md) | Use Rust for the local service and offline reader, with Go as the fallback | Selected for this design |
| [0004](0004-remote.md) | Separate local operation from remote connectivity | Accepted product direction |
| [0005](0005-nodejs.md) | Keep Node.js optional for apps and tooling | Selected for this design |
| [0006](0006-single-host.md) | Start with one authoritative host and isolate less trusted work | Proposed |
| [0007](0007-standalone-core.md) | Operate Sketos Core independently with zero applications | Accepted product direction |
| [0008](0008-host-observation.md) | Observe performance and discover storage in Core before managing disks | Accepted direction, implementation under test |
| [0009](0009-native-http-https.md) | Use native HTTP/HTTPS listeners and owner-controlled TLS | Accepted product direction |

| [0010](0010-development-lan-http.md) | Permit opt-in HTTP for the development LAN preview while TLS is deferred | Accepted for development only |

## Still open

Database and on-disk representation, frontend framework, federated identity implementation, Solid implementation, package runtime, RAID backend, cryptographic key custody, public mail hosting, signed release distribution, minimum OS versions, distribution license and commercial model all need further decisions.

## Record a new decision

Use the next available four-digit number and a descriptive filename. Link the record here and from the affected design. Include the following sections.

- **Status and date.** Use proposed, selected for this design, accepted, rejected or superseded. Selected decisions guide the draft pending maintainer review. Identify who decided and the evidence for acceptance.
- **Context.** Identify affected requirement IDs, constraints and the failure case this choice addresses.
- **Decision.** State exactly what changes and which choices stay open.
- **Alternatives.** Evaluate plausible options against the same criteria. Include doing less when appropriate.
- **Consequences.** Cover benefits, costs, migration, permissions, portability and recovery as relevant.
- **Validation and review.** Record a test, expected result and the evidence that would change the decision.

When reversing an accepted decision, add a superseding record and cross-link both. Preserve the original rationale so a future maintainer can understand the change.
