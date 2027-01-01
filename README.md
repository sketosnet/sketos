# Sketos

Sketos is a self-hosted family server for photos, music, files and shared spaces.
Run it on a computer you own. Each installation has its own accounts and library.

## Mac preview

On macOS 13 or newer with Homebrew and Apple Command Line Tools installed, run

```sh
brew install sketosnet/tap/sketos && sketos setup
```

Open the flame menu to create the first administrator account. The server
starts at login. The Homebrew preview builds locally and has no public tunnel.
Use disposable media while testing and keep a separate backup.

[Release channels and signed APT](docs/releases.md) · [Mac setup, imports and upgrades](docs/homebrew.md) · [Moving from Hearth](docs/homebrew.md#switching-from-hearth) · [Debian package build](docs/linux.md) · [Security](SECURITY.md) · [MIT license](LICENSE)

The Debian build and the separate macOS system installer are for development.
Some service names, data paths, tools and protocol fields retain the original
Hearth name for compatibility. The design notes describe both working features
and planned work.

## Develop locally

```sh
python3 scripts/dev.py
```

Open the private setup URL in `.hearth/dev/core/setup-link` on first launch.
The development server uses `http://127.0.0.1:8788/` and keeps its household in
`.hearth/dev/core`. Web edits appear on refresh without a rebuild or sign-in. Saving Rust files
rebuilds and restarts the server; refresh after **Ready** and sign in again. Development data
survives restarts. Failed builds leave the previous server running. Stop with
Ctrl+C, or `python3 scripts/dev.py --stop` from another terminal.
Set `HEARTH_DEV_PORT` to select a different port. Requires Python 3 and Rust.

[Try the Finances preview with a disposable household](docs/finances-mvp.md)

## Build locally

Install Rust 1.95 or newer (`brew install rust` on macOS) and a C compiler
(`xcode-select --install` on macOS). From this checkout:

```sh
bash scripts/build-local.sh
bash scripts/build-local.sh --check
# macOS: create an installer for this Mac without installing it
bash scripts/build-local.sh --package
```

Programs are in `target/release/`; installers are in `target/packages/`.
These commands build the checked-out source without GitHub Actions or GitHub
credentials. The first build downloads Cargo dependencies. To run the server
with a new local test store, use
`target/release/hearth-server --data "$HOME/.local/share/hearth-local/core" --init --open`.
Stop it with Ctrl+C; omit `--init` when reopening that store.
See [Mac builds](docs/mac.md#build-and-verify) for universal installers.

## Run the test build from source

For a feature branch, use the [isolated trial instructions](docs/preview.md). For a clean main checkout with GitHub access, current stable Rust (1.95 or newer), Cargo and a C compiler, run the installer. The developer scripts use a per-user test location by default. They run separately from the system service and leave the old library household untouched.

```sh
sh scripts/install-test.sh
```

Open the private `core/setup-link` file inside the installation root in a local text editor. Paste the complete address into a private browser window on this computer. Stop with **Ctrl+C**. Restart offline with `sh scripts/start-test.sh` or update and start with `sh scripts/start-test.sh --update`. The [operator guide](docs/updates.md) covers prerequisites, recovery and offline rollback.

**Use disposable accounts on a trusted host.** This development build runs in the foreground on loopback. Recovery is a command-line operation. Archive and key initially share a disk. All six apps start uninstalled. Enable Files, Notes, People, Events, Tasks or Mail individually. Small built-in resource records retain a 24 MiB workspace budget. [Large files](docs/large-files.md) use a separate SQLite catalog and streamed originals up to 1 TiB each, including registration of existing mounted files without copying. Keep independent backups of originals and Library metadata.

## Platform and applications

Sketos Core owns authentication, the server console and storage supervision. The [optional family apps](docs/apps.md) use scoped credentials, a versioned store and per-item sharing. The [household archive](docs/preview.md) adds workspace revisions to the backup. The original Core backup still protects settings and identities separately. The earlier [resource drill](scripts/household-drill.sh) stays independent.

**Design direction.** We selected **Rust** for the always-on server and independent recovery reader. [Compare Rust, Go and Node.js](docs/decisions/0003-core-language.md) or read [why Node stays optional](docs/decisions/0005-nodejs.md). The database, web stack, license and supported platforms remain open. The test installer builds from source. There is no production release.

## Review this design

Start with the [requirements](docs/vision.md) and [decision register](docs/decisions/README.md). The most consequential open questions are who can recover another member’s files, whether an independent Solid client can honor all the same restrictions, and which host profiles we can keep secure and test.

## Read the design

| Question | Guide |
| --- | --- |
| What have we committed to? | [Product principles and requirements](docs/vision.md) |
| Where does responsibility for each operation live? | [Core architecture](docs/architecture.md) · [What a successful save means](docs/resource-contract.md) |
| Who can see what, and who can recover access? | [Identity and permissions](docs/identity.md) · [Security model](docs/security.md) |
| What survives a disk failure or accidental deletion? | [Storage, RAID and recovery](docs/storage.md) · [Migration from The Vault](docs/migration.md) |
| How can other apps work with household data? | [Solid Pods](docs/solid.md) |
| What belongs in the product? | [Built-in apps](docs/apps.md) · [Application catalog](docs/catalog.md) |
| What does a household member actually see? | [Setup and everyday use](docs/experience.md) · [Minimalist design and personal themes](docs/appearance.md) |
| How can owners reach home from elsewhere? | [Cloudflare Tunnel and passkeys on Debian](docs/cloudflare.md) · [Optional remote administration](docs/cloudflare.md#optional-remote-administration) · [Connectivity options](docs/connectivity.md) |
| How do we reuse and distribute open source? | [Licensing and dependencies](docs/licensing.md) |
| What evidence would justify a release? | [Engineering trials and performance budgets](docs/verification.md) |
| What comes next? | [Roadmap and acceptance tests](docs/roadmap.md) · [Decision records](docs/decisions/README.md) |

## How to read a decision

**Requirements** describe the product mandate. **Proposals** describe a way to meet it. **Open questions** need evidence or an owner decision. A **selected** decision guides this draft and remains subject to maintainer review. Accepted product directions come from the product brief. Each architectural decision record (ADR) states its scope. A proposed design, example or technology name does not extend that scope.

Sketos succeeds the earlier *The Vault* proof of concept. Any future migration must leave the source installation intact. “My Vault” was an earlier working title.
