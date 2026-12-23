# Debian service and explicit updates

Sketos's Debian package installs native release binaries, a dedicated `hearth`
system account and a systemd service. No Rust compiler, source checkout, Node,
Homebrew, development watcher or GitHub credentials are required on the server.
This packages the current preview; it is not evidence of production readiness.
Use a disposable household until the small-host and recovery trials pass.

## Build and review

Build on Debian 13 or Ubuntu 24.04, natively for amd64 or arm64. The 2010 Mini
needs baseline x86-64: do not set `target-cpu=native`, enable AVX, or use a newer
CPU baseline. A Linux build is required; Mac binaries cannot be repackaged.

Install `build-essential dpkg-dev python3 git curl ca-certificates`, plus Rust
1.95 or newer. Run the existing release checks before packaging. `CARGO_BUILD_JOBS=1`
reduces build memory on the 2 GB Mini. Prefer building on a separate Linux host.

```sh
export HEARTH_BUILD_COMMIT="$(git rev-parse HEAD)"
export CARGO_BUILD_JOBS=1
bash scripts/build-local.sh --check
python3 packaging/linux/build.py --version 0.9.0~preview.1-1 --output target/releases/preview.1-amd64
```

The builder checks native ELF architecture, runs binary help probes, computes
shared-library dependencies and creates a `.deb` and `release.json`. Each
version is immutable: use a fresh output directory and a new monotonically
increasing Debian version. Keep the previous release for rollback.

Use a dedicated release-signing key, not a developer's login key. On the trusted
release machine, review the exact tested artifacts, then sign their manifest:

```sh
gpg --local-user FULL_SIGNING_KEY_FINGERPRINT --digest-algo SHA256 --armor --detach-sign target/releases/preview.1-amd64/release.json
gpg --export FULL_SIGNING_KEY_FINGERPRINT > hearth-release-keyring.gpg
```

Private keys never go into Git, release files, CI artifacts or the Mini. Bootstrap
the public key's full fingerprint through an independently trusted channel. Do
not trust a new key just because it accompanies a downloaded package. Maintain
separate offline signing-key backup and revocation material. Signing key
provisioning and actual publication are operator actions, not package hooks.

## First installation from a private release

Copy `release.json`, `release.json.asc`, its `.deb`, and the verified public
keyring to the Mini using SSH with its verified host key. The initial helper
must come from your trusted Sketos checkout, transferred over the same channel.
Review it before running as root. It never downloads or executes an incoming
package until the manifest signature, file digest, architecture and identity pass.

As root, install that verified public key at `/etc/hearth/release-keyring.gpg`
(root-owned directory mode 0755, key mode 0644). Then use the trusted helper:

```sh
python3 /path/to/trusted/install-release.py /path/to/incoming-release
```

Review APT's proposed transaction before confirming. After this initial install,
the root-owned helper is available as:

```sh
hearth-install-release /path/to/next-signed-release
```

An invalid signature, changed package, wrong architecture, older version without
`--rollback`, concurrent release installation, or changed storage contract stops
before APT executes the package. Update only through this helper or a configured
signed APT source. A bare `apt install ./file.deb` does not authenticate the file.
Reinstalling the same version is permitted to repair an interrupted transaction.

## Service and first enrollment

The service starts at boot and after a successful install. Binaries are
root-owned under `/usr/lib/hearth`. Household data is private to `hearth` under
`/var/lib/hearth/core`; root-owned package identity and compatibility state live
separately under `/var/lib/hearth-deploy`. The server cannot modify its package,
update trust or deployment state. Missing/partial data is never reinitialized
on an update. Package removal and purge retain data, trust and service identity.

```sh
systemctl status hearth
journalctl -u hearth --since today
```

The console listens only at `127.0.0.1:8787`. It has no public listener or router
changes. From the administrator's computer, forward the **same port** over SSH:

```sh
ssh -N -L 8787:127.0.0.1:8787 USER@MINI
```

Open `http://127.0.0.1:8787/` there. If another local Sketos instance already uses
8787, set `HEARTH_PORT=8790` in `/etc/hearth/service.conf` on the Mini, restart
`hearth`, and forward `8790:127.0.0.1:8790`. Using different local and remote
port numbers fails Sketos's Host/Origin checks. The configuration is a dpkg
conffile and is preserved across updates.

First enrollment uses the private `core/setup-link`, valid for 30 minutes. Root
can make a mode-0600 copy readable by the SSH administrator, who transfers it
to their computer and opens it in a private local editor. Paste the complete
link into the browser using the matching tunnel port. Do not paste it into
chat, logs, shell arguments or synced editors. Remove those temporary copies
after enrollment. Restarting an unclaimed server refreshes an expired link.

The service's writable sandbox includes only `/var/lib/hearth`. To use a NAS
for originals, mount it at a dedicated location, grant only the required service
permissions, and add that exact path with a systemd `ReadWritePaths=` override.
Keep SQLite Library storage local. Confirm storage availability before changing
roots; a network mount does not become a backup automatically.

## Update and rollback

Make and independently verify a household backup and preserve its matching key
before updates. The package stops Sketos before replacing programs, retains
data and configuration, restarts enabled services, and checks a readiness
response whose PID must match systemd's service process. Disabled services stay
disabled. A failed start stops the service and fails package configuration;
it **does not silently claim success or automatically downgrade the database**.
Read the journal, fix configuration or install the previous signed package.

```sh
hearth-install-release /path/to/previous-signed-release --rollback
```

Rollback changes programs only; it does not undo user edits or storage moves.
Both directions require an identical conservative storage-implementation
fingerprint. Storage/schema changes, including unversioned changes, require a
separately reviewed migration and restore drill. There is no bypass flag. Keep
the old programs and untouched backup for that migration rather than downgrading
against a changed household. First-install and service-account interruptions
may need operator repair; the package retains partial state instead of guessing.

There is no self-update timer. Debian security updates are managed separately.
Do not add Sketos's origin to unattended-upgrades until you want that behavior.

## Optional private APT repository

APT is the normal distribution mechanism once a private HTTPS host exists.
Private GitHub release URLs alone do not provide an APT repository. A repository
server must serve static files over HTTPS and protect access separately from
package signatures. Keep its login in a root-only `/etc/apt/auth.conf.d/` file,
never in a sources URL, Git, or terminal arguments.

On a Linux release machine with `dpkg-dev apt-utils gnupg`, prepare an immutable
snapshot containing current and previous tested packages:

```sh
bash packaging/linux/publish-repository.sh target/releases target/apt-snapshot FULL_SIGNING_KEY_FINGERPRINT
```

Review and publish that directory atomically. Metadata expires after 14 days;
refresh and re-sign weekly even without new packages. Install its independently
verified public key in `/etc/apt/keyrings/hearth.gpg`. Configure a deb822 source
with the actual private host, `Suites: stable`, `Components: main`, the Mini's
architecture, and `Signed-By: /etc/apt/keyrings/hearth.gpg`. Never use
`trusted=yes`, global `apt-key`, or disabled signature/expiry verification.

Use `apt update`, inspect `apt-cache policy sketos`, and explicitly select a
version with `apt install sketos=VERSION`. Keep previous versions in the pool;
APT rollback uses `apt install --allow-downgrades sketos=PREVIOUS_VERSION` with
the same storage compatibility checks. The release-copy helper and APT repo
are two transports for the same immutable `.deb` files.

## Local command-line administration

Run `sudo hearth activity` or `sudo hearth logs` on the server. The CLI connects to Sketos's local Unix socket and verifies the server account. Linux authorizes root, the service account and an explicitly configured numeric `--control-uid` on the server. A debug development installation also authorizes the owner of its deployment directory.

Use `sudo hearth photos --scan "Library" "Import 2"` to queue multiple folders relative to the Photos originals root. Absolute paths inside that root are also accepted. The normal durable scan queue uses the current Photos import settings. Inspect jobs with `sudo hearth photos --history` (use `--after` for the next page), failures with `sudo hearth photos --failures JOB_ID`, and registration with `sudo hearth photos --file PATH`. The same jobs appear in Activity and Import History.
