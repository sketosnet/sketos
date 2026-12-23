# What Sketos is for

[Project overview](../README.md) · [Delivery plan](roadmap.md)

A household should be able to use a spare computer for shared storage and everyday services, keep control of its data, and move to a new machine later. Someone who has never managed a server should be able to tell whether a backup worked and recover a file without learning how the system is assembled.

The ambition is the breadth of a mature NAS platform and the care of a polished consumer application. The first release earns trust by completing a few jobs well.

## Product boundary

The [standalone Core decision](decisions/0007-standalone-core.md) establishes the first release boundary. A server administrator can claim a host, maintain it, protect settings and recover it with an empty application inventory. Everyday apps can ship together later. Removing the final app must leave sign-in, administration and recovery usable.

## Established requirements

These IDs connect product intent to the [roadmap](roadmap.md). They describe outcomes, with implementation details left to the design documents.

| ID | Commitment | Evidence we should eventually be able to show |
| --- | --- | --- |
| R1 | Open-source-first core on user-owned hardware | A third party can build, install and maintain the core on documented hardware without a vendor account. |
| R2 | Local control and independent recovery | With the WAN disconnected, a household can sign in locally, use local data, export it and recover onto another machine. |
| R3 | One product experience | First-party apps share account, navigation, access controls, error handling and accessibility conventions. |
| R4 | Household identity and privacy | A person can share one item, inspect effective access and withdraw it across supported access paths. |
| R5 | Storage management and protection | Owners can distinguish disk health, redundancy, retained versions and the last successful recovery test. RAID support depends on host capabilities. |
| R6 | Built-in personal services | People, Events, Notes, Files, Tasks and Mail are first-party applications with defined data ownership and independent lifecycles. |
| R7 | Solid integration from the foundation | An independent client can use a documented data profile with access consistent with the first-party app. |
| R8 | Optional remote access under owner control | An owner can use their own domain and provider, decline or leave a managed service and retain local access and recovery. |
| R9 | Integrated application catalog | An owner can evaluate, install, limit, update and remove an extension while retaining control of its data. |

## Trade-offs to resolve deliberately

- **Old hardware and old software have different risks.** Reusing a computer is valuable. Broad compatibility claims require evidence for the whole release, including updates. A supported OS on older hardware is a stronger first target than an unpatched internet-facing host.
- **A simple setup can hide consequential choices.** Importing, indexing in place and transferring ownership of a directory have different deletion and recovery consequences. Explain them before the owner chooses.
- **Local use and offline editing are different promises.** The server can work when the internet is down. Editing on a phone away from a disconnected server requires local copies, reconciliation and revocation rules. That remains open.
- **A built-in app can reuse existing software.** Sketos owns the user experience and recovery contract even when another project supplies the engine.

## Scope for design work

Define the core before expanding first-party services. Test Solid with the first data model. Defer a public app marketplace, managed connectivity operations, full public mail hosting, multi-machine orchestration and paid media distribution until their costs and failure modes are understood.

The [decision register](decisions/README.md) distinguishes the brief from engineering choices. [Rust](decisions/0003-core-language.md) is selected for the core and recovery tool in this draft. The working name Sketos does not determine executable names, DNS names or trademarks.
