# Running, updating and recovering Sketos Core

[Overview](../README.md) · [Core checks](mvp.md) · [Installer](../scripts/install-test.sh) · [Updater](../src/bin/hearth-update.rs)

## Mac system package

The [Mac installer](mac.md) starts a dedicated system service at boot and stores household settings outside home folders. Install each new package as an administrator. The source updater cannot manage it. Keep the package and developer test installations separate.

## Developer preview

For a Debian server, use the [Linux service package and signed release path](linux.md).
The source updater below is for developer accounts and is not installed by that package.

Run the commands below as your own user on a trusted test computer. By default these scripts create a per-user test root in `~/.local/share/hearth-test`. They do not install a boot service. Use a unique trial password and disposable accounts. Both builds listen on `127.0.0.1` only. Stop any other server listening on port 8787 first.

## First source install on Apple silicon

Use a native Terminal window. Check that `uname -m` prints `arm64`. The first build needs access to the repository from the Mac, an internet connection, Git, a C compiler for the bundled SQLite experiment and a current stable Rust toolchain (at least 1.95 for the monitoring dependency). Use a current browser with native dialog support.

- If Git or the C compiler is missing, run `xcode-select --install` and complete [Apple’s setup](https://developer.apple.com/documentation/xcode/installing-the-command-line-tools).
- If Rust or Cargo is missing, use [Rust’s installer](https://rust-lang.org/tools/install/) or run `brew install rust` with [Homebrew](https://formulae.brew.sh/formula/rust).
- Use an account with access to `sketosnet/sketos`. For authenticated HTTPS replace the SSH URL below with `https://github.com/sketosnet/sketos.git`.

```sh
mkdir -p ~/local/sketosnet
cd ~/local/sketosnet
git clone --branch main git@github.com:sketosnet/sketos.git
cd sketos
sh scripts/install-test.sh
```

The installer builds and tests the preview, selects it and prepares an empty Core directory. Leave Terminal open. On macOS or Linux, open `~/.local/share/hearth-test/core/setup-link` in a private local text editor. If you chose another root, look under its `core` directory. Paste the entire address, including the fragment, directly into a private browser window on the same computer. Clear the clipboard afterward. Avoid synced editors, clipboard sharing and command lines. Core prints only the ordinary address and instructions. Automatic opening with `--open` is reserved for normal sign-in.

Choose the server name and administrator credentials. Usernames start with a lowercase English letter and can contain lowercase letters, numbers, dashes and underscores, up to 32 characters. Use a password of 12–128 bytes. The setup link is valid for 30 minutes, expires when claimed and is replaced on restart while unclaimed. Keep the link out of screenshots and logs. After setup, use your password to sign in at `http://127.0.0.1:8787/`.

## Moving from a standalone Core preview

**Before upgrading from v0.8 or earlier**, verify a household archive and its matching key, then stop the server with **Ctrl+C** and preserve the original store and matching executables separately. The new reader accepts `hearth-core-1` and writes `hearth-core-2` during startup. Older servers cannot enforce group restrictions or understand the new settings. They refuse the upgraded store. Program rollback is limited to compatible builds. To return to version 1, use the untouched original with its original programs. Changes made after the copy remain in version 2.

The version 1 updater rejects this format change. Once the new version is on main, use a trusted, clean main checkout, run `git pull --ff-only`, then `sh scripts/install-test.sh` once to build the new updater. For a review branch use a [fresh trial](preview.md) instead. Subsequent same-format updates use `sh scripts/start-test.sh --update` with the server stopped. Sign in with your existing account. Confirm that **Performance** updates after two samples. Use **Storage → Rescan** to refresh the inventory. The original account and Core backup formats remain readable. The [preview guide](preview.md) covers app enablement and the separate, larger household snapshot. An older Core build cannot read that snapshot or access the new workspace. Rolling back changes program files. Keep a verified backup before changing versions.

## Older Intel Macs

The recommended test path for an older x86-64 Mac dedicated to server work is a maintained 64-bit Linux installation with a current browser, a C toolchain, Git and Rust. The same clone and installer commands work from a Linux shell. Use `export CARGO_BUILD_JOBS=2` before installing or updating if compiler memory is constrained. Running the compiled server and building its dependencies have different resource requirements.

For example, Apple lists [High Sierra as the last official OS for the 27-inch Mid 2011 iMac](https://support.apple.com/en-us/108054). [Rust’s Intel deployment minimum](https://doc.rust-lang.org/rustc/platform-support/apple-darwin.html) alone cannot establish compatibility. The console uses native dialogs, which [arrived in Safari 15.4](https://webkit.org/blog/12445/new-webkit-features-in-safari-15-4/). The bundled Sierra browser cannot run this console. Neither legacy macOS nor the physical iMac has passed the native install and recovery checks. Preserve an existing family computer and use a separate test environment before considering an OS change.

## Moving from the previous library preview

Stop the old server with **Ctrl+C**. In the original clean checkout on `feat/recoverable-core`, refresh the launcher scripts once. Do this even if you ran the older updater. The updater leaves your checkout untouched.

```sh
cd ~/local/sketosnet/sketos
git pull --ff-only
sh scripts/install-test.sh
```

The old `household` directory stays in place. Core creates a separate `core` directory. Its settings, accounts and backups are independent. No content, grants or passwords are imported. The old preview cannot be selected as a Core rollback target. Preserve that installation and its recovery keys if you want its test data later.

## Normal use

Stop with **Ctrl+C** before selecting another build. Run commands in the checkout.

| Goal | Command |
| --- | --- |
| Start without a network check | `sh scripts/start-test.sh` |
| Inspect installed and candidate commits | `~/.local/share/hearth-test/current/hearth-update --check` |
| Fetch, test, install and start | `sh scripts/start-test.sh --update` |
| Switch back to the preceding compatible build offline and start | `sh scripts/start-test.sh --rollback` |

The installer chooses preview for `feat/recoverable-core` and main for `main`. It remembers the Git transport. After a merge that preserves the preview commit, switch using `~/.local/share/hearth-test/current/hearth-update --channel main`, then start normally. A squash or rewrite may fail the ancestry check. Preserve the installation and use a separate test root instead of bypassing the check.

For a development checkout, run `cargo run --locked -- --data "$HOME/hearth-core-trial" --init --open` once and omit `--init` on subsequent starts. This bypasses managed builds. The Updates screen identifies a development build.

## Storage and backup

The default installation root is `~/.local/share/hearth-test`. Before installation you can export `HEARTH_UPDATE_ROOT` with a private absolute path on an existing local disk. Keep it set for every start and adjust direct commands to match. Core checks its directory identity during operation. It cannot identify every disk replacement at cold boot.

| Path within the root | Contents |
| --- | --- |
| `current` and `build-*` | The active link, installed tools and retained build metadata |
| `target` | Reusable Cargo cache |
| `core/instance` | Server instance marker and exclusive writer lock |
| `core/setup-link` | Single-use enrollment URL for the source build, readable only by the owner. Removed at enrollment. |
| `core/state.json` | Settings, local password hashes, users, groups and the 50 most recent activity entries |
| `core/Meta/hearth.sqlite` | Shared local app metadata database (Library); can be relocated in Storage settings |
| `core/Data/<app>` | Original bodies; Data root and app subfolders are configurable |
| `core/storage-location.json` and `core/workspace-created` | Library location pointer and initialized-store marker |
| `core/drives-v1.json` | Local device fingerprints, last observation and recent health readings |
| `core/metrics.sqlite` | Disposable local [performance summaries](monitoring.md). Excluded from recovery archives. |
| `core/backups` and `core/recovery-keys` | Encrypted archives and separate matching keys, identified by creation time in milliseconds |

For Core settings alone use **Backups → Create backup**, then **Verify**. The archive contains settings, users, groups and recent events. It omits password hashes and active sessions. The initial copy and key share the same physical disk. Move copies to separate secure media and keep the original pair intact for verification. Anyone with both can open the archive. There is no automatic pruning or disk repair.

Choose **Backups → Back up household** to include the app workspace. Follow the [replica and household recovery instructions](preview.md). The drill below restores only the smaller Core archive.

## Offline restore drill

Stop Core first. The following exercise uses the most recent local archive from the default installation. To test separate media substitute your archive and its matching key. Keep the original installation intact.

```sh
(
  set -eu
  root="${HEARTH_UPDATE_ROOT:-$HOME/.local/share/hearth-test}"
  bin="$root/current"
  archive=$(find "$root/core/backups" -type f -name '*.hearth' | sort | tail -n 1)
  test -n "$archive" || { echo 'Create a Core backup first.' >&2; exit 1; }
  stamp=$(basename "$archive" .hearth)
  key="$root/core/recovery-keys/$stamp.key"
  "$bin/hearth-recover" verify-core "$archive" "$key"
  trial=$(mktemp -d "$root/restore.XXXXXXXX")
  "$bin/hearth-recover" restore-core "$archive" "$key" "$trial/core"
  echo "Restored directory is $trial/core"
  "$bin/hearth-server" --data "$trial/core" --port 8790 --open
)
```

Open the private link in `setup-link` inside the restored Core directory. The administrator username is preserved. Set a new password, inspect group membership and use **Reset password** only for members who should regain access. A reset reactivates that member. The original server and its credentials remain unchanged. Stop the drill with **Ctrl+C**. The normal launcher continues to use the original store.

## Failure handling and trust

- If a link expired before setup, stop and start again to receive a new one. For an initialized server use the normal sign-in screen.
- If port 8787 is busy, stop the other instance. For an existing installation you can run `~/.local/share/hearth-test/current/hearth-server --data "$HOME/.local/share/hearth-test/core" --port 8790 --open`. Add `--init` only on a verified first install where the server could not bind and never created the directory.
- If the data directory disappears, check the original volume and path. Normal startup refuses missing settings. Preserve any remaining files. Never initialize over a missing deployment.
- If a fetch, build or pre-activation check fails, use the plain start command. Rollback switches executables only. It cannot restore settings or repair data.
- The updater runs trusted Git and Cargo code as the current user. It checks ancestry, the declared Core format and the resource schema, builds with the lockfile, tests candidate executables and switches a single link by rename. Local hashes detect changes relative to local metadata. Signed distribution, migration handling, health-based rollback, support for power interruption and native Mac validation remain open.
