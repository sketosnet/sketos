# ADR 0003 · Use Rust for the server and offline recovery tool

**Status** · Selected for the first design, 11 December 2026. Draft for maintainer review.

**Scope** · The local service, its resource and policy logic, and the standalone recovery reader. R1, R2, R4, R5 and R7.

## Decision

Use **stable Rust** for the parts of Sketos that decide who can read a file, publish a revision and reconstruct a household from backup. Start with one core language. **Go is the fallback.** Keep Node.js optional for development, clients and independently packaged services. The [Node.js assessment](0005-nodejs.md) explains the cost of walking away from existing JavaScript work.

This decision allows design work to proceed. It leaves the database, web framework, async runtime, Solid server, UI language, extension runtime and installation format open. No candidate has been benchmarked on Sketos.

## What matters most

A note editor, a background import and a restore tool have different priorities. The editor needs a fast acknowledgement. An importer can wait. The reader must still work when the original server, network and package registries are gone. All three must agree about which revisions exist and which permissions survived recovery.

First require correct access, recovery and a maintainable distribution on supported hosts. Among credible candidates, favor constraints enforced during compilation, control over the lifetime of scarce resources, then engineering effort. Keeping an older Intel Mac useful is a preference. A requirement to serve from an obsolete OS would distort the decision.

## Compare the same workload

| Criterion | Rust | Go | Node.js with TypeScript |
| --- | --- | --- | --- |
| Concurrent mutation | Safe Rust rules out data races. Move-only values can represent a staged write that can be consumed once. | Goroutines, channels and a single writer can express the same flow. Aliases still require discipline. The race detector checks executed paths. | Serial callbacks simplify some mutations. Requests can interleave across an `await`. Workers introduce message and ownership boundaries. |
| Long imports on a small host | Explicit ownership and drop points for buffers and file handles. No tracing GC is required. Allocators can retain memory. | Good streaming primitives. A garbage-collected runtime and a soft memory target require measuring peak usage under pressure. | Good asynchronous I/O and streams. Synchronous work on the serving loop increases latency. Bound buffers and move heavy work out. |
| Clean-machine recovery | A native reader can share the format types with the server and omit networking and async dependencies. Audit dynamic libraries. | Also a strong native reader. Pure Go builds are appealing. A C dependency can complicate cross-builds. | A bundled executable can work offline. It carries a Node runtime and requires a tested distribution plan for native modules. |
| Bringing up a network service | More choices about HTTP, TLS, scheduling and dependencies. Cancellation and blocking work need explicit review. | The standard HTTP stack, tooling and straightforward concurrency make Go the strongest alternative for a small team. | Familiar development loop, mature network tools and direct access to existing JavaScript components. |
| Solid and the earlier media app | Reuse behavior and fixtures. Evaluate a protocol boundary before implementing a missing component. | Similar integration cost unless a maintained Go component passes the same profile. | Best prospect for direct reuse, including Community Solid Server. A separate authoritative store or policy path would still be a problem. |
| Maintenance risk | More contributor training, build time and dependency scrutiny are plausible costs. | Likely easiest native service to hand off. Shared mutable state needs particular review and stress tests. | Existing experience reduces ramp-up. Runtime, bundling and native add-ons must be kept current together. |

The runtime mechanisms are documented upstream. Relative cost, packaging effort and contributor productivity are engineering judgments. None of these facts ranks real-world throughput, latency or memory use.

## Why Rust edges out Go

Consider a pending import. The design can give one owner a non-cloneable staged object, require verification before it becomes a publishable value, then consume that value on commit. A worker that handed it off cannot keep mutating it through the same handle. Keep constructors and raw paths private. This makes a class of mistakes harder to introduce as more apps share the core.

Go can reproduce this protocol through encapsulation, channels and a single writer. A service primarily coordinating other programs over HTTP would tilt the decision toward Go. Here the same project will own the revision lifecycle, offline reader and recovery format. We judge the extra compile-time checks worth the added engineering cost. This choice still stands if legacy macOS support is dropped.

**Where the guarantee ends.** A valid Rust handle can outlive a grant. Two processes can open the same file. A crash can skip cleanup. Recheck access and expected revision at the durable commit, enforce a single writer per store and reconcile staged data on restart. The [write contract](../resource-contract.md) and [recovery drill](../storage.md) apply in every language.

## A real portability constraint

Published deployment baselines checked on 11 December 2026 follow. They are lower bounds for the respective toolchains or builds. A Sketos release will need evidence for its dependencies, host security support, TLS trust, installer, updates and restore.

| Candidate | Intel macOS | Apple silicon macOS | Implication |
| --- | --- | --- | --- |
| [Rust targets](https://doc.rust-lang.org/rustc/platform-support/apple-darwin.html) | 10.12, [Tier 2 with host tools](https://doc.rust-lang.org/rustc/platform-support.html) | 11.0, Tier 1 | An isolated legacy compatibility experiment is plausible. Tier 2 has weaker test guarantees. |
| [Go 1.27](https://go.dev/wiki/MinimumRequirements) | 13 | 13 | Current Go can cover both proposed maintained-host profiles. Older macOS builds would require a separate support plan. |
| [Node 24](https://github.com/nodejs/node/blob/v24.x/BUILDING.md) and [26](https://github.com/nodejs/node/blob/v26.x/BUILDING.md) | 13.5 | 13.5 | Embedding the runtime keeps the platform constraint. |

An older Intel Mac on maintained Linux is a separate target. Evaluate actual CPU instructions, kernel, C library, filesystem, hardware drivers and binary dependencies there. No platform is certified yet.

## Consequences for builders

- Keep the format and domain modules independent of the web runtime. The recovery reader must start without the server or its database process. Preserve an external format description and independent test vectors to catch defects shared by both binaries.
- Forbid unsafe code in first-party domain and policy modules. Review any necessary native boundary separately, including safety assumptions, supported targets and a replacement route. This policy cannot guarantee safe dependencies.
- Use bounded queues and byte limits. Separate blocking operations from request execution. Avoid holding a policy lock across slow I/O. Parse untrusted media outside the trusted process.
- Track the toolchain, lockfile, enabled features, build scripts and native dependencies. Rebuild for security fixes. Run clean builds and clean-machine recovery on each advertised target.

## When to reverse the decision

Run the [engineering trials](../verification.md) first in Rust. If a critical native dependency prevents a maintained build, the reader cannot ship independently, or routine changes repeatedly exceed available maintainer capacity, isolate the failing path and trial Go against the same inputs. Prefer Go if it clears the same integrity gates and materially reduces the demonstrated burden. Reopen Node if direct reuse proves decisive under [ADR 0005](0005-nodejs.md). Avoid maintaining multiple production cores to settle a hypothetical advantage.

## Primary sources

- Rust documents [ownership](https://doc.rust-lang.org/book/ch04-01-what-is-ownership.html), [data races versus logic races](https://doc.rust-lang.org/nomicon/races.html), [async runtimes](https://doc.rust-lang.org/book/ch17-01-futures-and-syntax.html) and [unsafe obligations](https://doc.rust-lang.org/reference/unsafe-keyword.html).
- Go documents [net/http](https://pkg.go.dev/net/http), [race detection](https://go.dev/doc/articles/race_detector), [garbage collection and memory limits](https://go.dev/doc/gc-guide) and [cgo cross-compilation](https://pkg.go.dev/cmd/cgo).
- The [Node.js assessment](0005-nodejs.md) links the runtime, packaging and Solid sources and identifies the parts worth keeping.
