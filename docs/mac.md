# Sketos for Mac

[Releases](https://github.com/sketosnet/sketos/releases) · [Console walkthrough](preview.md) · [Source builds](updates.md) · [Security model](security.md)

**Development preview for disposable Macs or VMs only.** The universal package targets Apple silicon on macOS 12.3 or later and Intel on macOS 13 or later and a current browser. GitHub Actions is disabled; use the local build instructions below. The installer runs with administrator privileges. The preview package is unsigned, its programs are ad-hoc signed and Apple has not notarized the download. Keep Gatekeeper enabled. Stop if macOS blocks installation. Keep your MacBook and family files out of this trial.

## One server for the Mac

The installer registers a system LaunchDaemon. Once macOS boots, launchd runs Core as the dedicated, non-login account `_hearth`, even with nobody signed in. Closing the browser, choosing **Quit Menu Bar App** or logging out leaves Core running. Each Mac login can open the same local console. Sketos accounts and permissions are independent of Mac accounts.

A Mac asleep or waiting at the [FileVault unlock screen](https://support.apple.com/guide/security/volume-encryption-with-filevault-sec4c6dc1b6e/web) cannot serve requests. A cold start may require an unlock before the operating system starts. The installer leaves power and encryption settings alone.

| Machine location | Purpose |
| --- | --- |
| `/Applications/Sketos.app` | Optional menu bar client. No server or recovery executable inside the app. |
| `/Library/LaunchDaemons/net.sketos.server.plist` | System startup job and restart policy. |
| `/Library/Application Support/Hearth/bin` | Root-controlled Core executable, write policy and removal tool. |
| `/Library/Application Support/Hearth/Data/core` | Private settings, identities, workspace, performance history, local backups and recovery keys. |
| `/Library/Application Support/Hearth/Console/name` | Display name for the menu, readable by Mac administrators. |
| `/Library/Application Support/Hearth/Console/enroll` | Temporary setup code readable by Mac administrators. Invalidated at enrollment. |

The server stores no configuration in a Mac login's home directory. macOS may maintain a sandbox container for the menu client. Browser sessions, downloads and history belong to the browser profile. These have no role in starting Core or locating its settings.

## First installation

1. Use a disposable system and build a package from a trusted checkout using the instructions below, or obtain a separately verified published release. GitHub Actions artifacts are no longer the package delivery path. A checksum alone does not establish publisher identity.
2. Stop any previous Core using port 8787. The earlier disk image and the developer scripts default to `~/.local/share/hearth-test/core`. The package starts a separate machine store. It does not import, alter or remove the old household. Preserve the old app and a verified backup separately if you need that preview.
3. Install on the boot volume with an administrator account. Installation creates the service identity and starts Core. No Terminal window, Rust toolchain, Homebrew installation or login item is needed to serve requests.
4. Open **Sketos** from Applications as a Mac administrator. Choose the household server name and first Sketos administrator in the browser. The link is private. While unclaimed, Core replaces expired codes roughly every 30 minutes. Reopen the console from the flame menu to get the current link. Other local administrators can also claim an unconfigured server.
5. After setup, use **Open Sketos** or `http://127.0.0.1:8787/` and sign in with Sketos credentials. The menu offers **Copy Local Address** and shows the server name to Mac administrators. The default listener is accessible only from this Mac.

### Optional home HTTPS

Open **Home Network…** from the flame menu after claiming the household. Sign in as its administrator on the server Mac. The service waits until it sees one private IPv4 address on an Ethernet or Wi-Fi interface. Reserve that address in the router. Choose **Enable home HTTPS** on a trusted home network. Copy the displayed address and transfer only the public certificate to your devices. Verify its SHA-256 fingerprint against the one shown on the server before trusting it. This certificate is separate from Apple installer signing.

The listener binds that private address on port 8443 and accepts only private IPv4 peers with the same first three octets. It does not identify the Wi-Fi network itself. Turn off home access before moving the Mac to another network. After an address change restart the service and issue a replacement certificate. Remove old trust entries after disabling or renewing. Keep the loopback console for recovery. Public tunnels, server discovery and cross-household connections are unavailable in this build. The machine service cannot read arbitrary Music or Photos libraries, mounted volumes or execute external transcoders. Use browser uploads for testing.

## What the service can do

The [system job](../packaging/macos/net.sketos.server.plist) runs without administrator rights. Its [profile](../packaging/macos/Core.sb) allows filesystem writes only under the machine Data and Console directories, denies reads under normal home and mounted-volume paths and restricts outbound connections and program execution. Core checks its effective identity, directories and an otherwise writable test file at startup. If that file opens for writing, Core refuses to serve. This tests one boundary. Other system resources may still be accessible.

The menu client uses Apple App Sandbox with a read-only exception for Console. The daemon uses the [deprecated sandbox-exec utility](https://manp.gs/mac/1/sandbox-exec). Removing that dependency is a release requirement. Missing policy support must stop installation or startup. Never compensate by running Core as root, removing its policy or giving it Full Disk Access.

The packaged Storage view reports the Core volume only. It does not inventory attached drives, invoke SMART tools, operate on ZFS pools, set up shares or mount disks. The separate [storage commands](preview.md) are available to source operators only. The unprivileged account can modify the entire household under its control. Keep independent backups.

## Updates, recovery and stopping the service

Review a trusted replacement package or build from a reviewed checkout. For the first upgrade to v0.9, preserve the original VM and test on its copy. The [new settings format](updates.md) prevents a downgrade to v0.8. Verify a household backup, quit the menu client and run the replacement package as an administrator. This interrupts all sessions, preserves the service identity and reopens the same household. The installer refuses a missing store on upgrade. It does not roll back schema changes or automatically download updates.

A local copy and its key are on the same disk. A machine administrator must secure independent copies of the archive and its matching key separately. For a recovery drill, use the [offline reader](preview.md) built from matching source and a fresh, private test destination. The package omits the reader. Do not run source tools as root against the live store, change ownership or delete a damaged store to trigger setup.

To inspect the job on a test Mac, use `sudo launchctl print system/net.sketos.server`. To stop it for the current boot, use `sudo launchctl bootout system/net.sketos.server`. To restart after bootout, use `sudo launchctl bootstrap system /Library/LaunchDaemons/net.sketos.server.plist`. To keep the stopped service disabled across boots, use `sudo launchctl disable system/net.sketos.server`. Reverse that choice with `sudo launchctl enable system/net.sketos.server` before starting it again.

### Remove the programs and keep the household

Quit the menu app in every desktop session. From an administrator account on the disposable Mac, use the installed tool while the app and package receipt are still intact.

```sh
sudo "/Library/Application Support/Hearth/bin/uninstall" --keep-data
```

The tool checks the installation, stops the system job, removes the known programs and job file, and forgets the package receipt. It leaves the private `_hearth` identity, identity record, write probe, Data and Console directories in place. The account remains reserved so another user cannot inherit the files by reusing its ID. A compatible reinstall reopens the household. Removing only the menu app leaves the service running and interferes with these checks. For a complete reset revert the disposable VM snapshot.

## Build and verify

Build and validate locally with the commands below. The retained installer test script is guarded for disposable GitHub-hosted VMs and is not part of an active workflow. It checks the service identity, setup, login, removal and recovery; adapting it to another disposable VM requires a separate change to its safety guard. Local unit and recovery tests do not simulate physical power loss, an actual cold boot, FileVault unlock, Gatekeeper approval or default-browser handoff.

For a local build, install Rust 1.95+ (`brew install rust`) and Apple's Command
Line Tools (`xcode-select --install`). Build the current checkout and create a
package for this Mac's architecture with:

```sh
bash scripts/build-local.sh --check --package
```

The package is written to `target/packages/Sketos-0.9.0-dev-arm64.pkg` on Apple
silicon or `Sketos-0.9.0-dev-x86_64.pkg` on Intel. Building does not install it
or register a service. No Actions artifacts or GitHub credentials are needed.
The first build needs internet access to download Cargo dependencies.

For a universal package, use a Rust installation managed by rustup (rather than
Homebrew's `rust` formula) and run:

```sh
bash scripts/build-local.sh --universal
```

This adds both Apple Rust targets, cross-compiles both server binaries on this
Mac, and combines them with the two Swift launchers. Output is
`target/packages/Sketos-0.9.0-dev-universal.pkg`. The local `--check` command
runs formatting, Clippy and release tests. The retained installer test remains
restricted to disposable GitHub-hosted VMs.

## Distribution from a trusted Mac

Enroll in the [Apple Developer Program](https://developer.apple.com/programs/enroll/). Use [Developer ID certificates](https://developer.apple.com/help/account/certificates/create-developer-id-certificates/) to create both an Application and Installer identity for the same team using a CSR from this Mac. Install both certificates with their private keys in Keychain. Never send private keys or credentials to another person. Use the interactive notarytool prompts once, with an app-specific password or Apple API key.

```sh
xcrun notarytool store-credentials SketosNotary
rustup target add aarch64-apple-darwin x86_64-apple-darwin
export HEARTH_SIGNING_IDENTITY='Developer ID Application: YOUR NAME (TEAMID)'
export HEARTH_INSTALLER_IDENTITY='Developer ID Installer: YOUR NAME (TEAMID)'
export HEARTH_NOTARY_PROFILE=SketosNotary
bash packaging/macos/distribute.sh
```

Use the exact Keychain identity names. Build from a clean checkout. To override the default Git revision count, set HEARTH_BUILD_NUMBER to a new increasing positive integer. The script submits to Apple, staples the ticket, and checks Gatekeeper before copying to target/distribution. Keep all intermediate builds private. Verify the final download on a clean Mac or VM, including fresh setup, relaunch, LAN on/off, upgrade and retained data. Signing alone does not validate the service or grant network permissions. Never disable Gatekeeper.
