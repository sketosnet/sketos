# ADR 0005 · Keep Node.js optional

**Status** · Selected for the first design, 11 December 2026. Companion to [ADR 0003](0003-core-language.md). R1, R2, R5 and R7.

## Decision

A household must be able to start the core, open the local interface, export data and restore a backup without Node.js, npm or a package registry. Choose Rust for those jobs. TypeScript remains a candidate for the interface, build tools, test clients and optional applications. A prebuilt browser bundle is compatible with this decision.

## Why Node deserves a serious look

The Vault already uses JavaScript, Node 24, SQLite and a mix of image and audio tools. The shortest route to a familiar media application might be to keep it. Node handles concurrent I/O well, TypeScript offers static checking, and [Community Solid Server](https://github.com/CommunitySolidServer/CommunitySolidServer) offers an existing implementation worth testing before writing protocol code. Reusing a working implementation could avoid years of subtle interoperability problems.

The design question is whether those advantages carry over to the code entrusted with *every* household's identity, durable writes and disaster recovery. Three considerations lead us to keep them separate.

### 1. Reuse ends at the trust boundary

The earlier application's process owns its import queue and media metadata. Sketos needs revocable grants across apps, a durable publication rule, per-device sessions and a recoverable policy history. Wrapping the previous service with a login screen would leave its internal file access and queued jobs outside that contract. A proper Node redesign could enforce it, but the amount of code we could safely reuse is uncertain.

Preserve import fixtures, expected metadata, media grouping behavior and export cases. Evaluate reusable components behind the same restricted interfaces as any other app. First test Community Solid Server as an interoperability reference. An optional adapter would need to demonstrate one authoritative policy and revision history plus predictable behavior when the adapter stops.

### 2. An installer can hide a runtime, but the project still maintains it

Node supports [single executable applications](https://nodejs.org/api/single-executable-applications.html). A homeowner need not install a runtime manually. That removes a setup objection. The release still contains Node and its JavaScript engine. Native add-ons may require files on disk, and media tools require suitable binaries for each OS and CPU. An update must service that whole bundle. TypeScript changes the authoring experience while the distributed application still depends on a runtime.

Rust and Go also need rebuilt binaries when linked components change. The narrower advantage here is that the recovery reader can omit the JavaScript engine, server runtime and media pipeline entirely. Keep the reader's dependencies small and test its actual package. Native code alone makes no guarantee about size or security.

The Mac compatibility difference is concrete. Apple lists High Sierra as the newest supported OS for the [27-inch Mid 2011 iMac](https://support.apple.com/en-us/108054). [Node 24](https://github.com/nodejs/node/blob/v24.x/BUILDING.md) and [Node 26](https://github.com/nodejs/node/blob/v26.x/BUILDING.md) target at least macOS 13.5 on Intel. [Go 1.27](https://go.dev/wiki/MinimumRequirements) also misses this machine on stock macOS. Rust's lower [deployment baseline](https://doc.rust-lang.org/rustc/platform-support/apple-darwin.html) leaves a lab experiment possible. Running maintained Linux changes the comparison. Freezing an [end-of-life runtime](https://nodejs.org/en/about/eol) would create an ongoing patch responsibility.

### 3. Keep import work from delaying sign-in and recovery

Consider a large directory scan, a batch of synchronous database operations and a parent trying to open a shared note. Long callbacks on the [event loop](https://nodejs.org/en/learn/asynchronous-work/dont-block-the-event-loop) can delay unrelated requests. For example, Node's [DatabaseSync](https://nodejs.org/api/sqlite.html#class-databasesync) runs synchronously. This is a risk to evaluate, with no evidence of a performance incident in the earlier installation.

A fair Node design streams I/O, bounds queued bytes and isolates blocking database or CPU work. [Worker threads](https://nodejs.org/api/worker_threads.html) are an option for CPU-intensive JavaScript. Separate processes provide a place to enforce stronger restrictions on media tools. Rust executors can stall too. The same limits and cancellation rules apply to all candidates. Rust adds compile-time checks on ownership when moving work across threads.

## What would change the decision?

If a maintained Node component removes substantial protocol or migration work, test a properly packaged Node alternative. Use a supported LTS build, the [same fixtures and failure tests](../verification.md), equivalent worker isolation and a clean offline host. Include runtime patching, native dependency rebuilds and access after revocation. If it delivers the same recovery and privacy guarantees with materially less ongoing work, revisit the relevant boundary first.

No speed, memory or security ranking is implied. A useful Node-based Solid adapter or music application could justify shipping that component without changing the core language.
