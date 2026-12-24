# Sketos releases

Use a feature branch and open a pull request against **develop**. Pull requests run
tests without publishing. A successful push to develop produces the **Dev**
channel. The **Stable** channel follows releases on **main**, including clearly
numbered previews until 1.0. For a release, bump VERSION on develop and open a
release pull request into main. Use a merge commit to preserve ancestry. A change
to main without a new version cannot replace an existing release.

The Build Sketos workflow runs tests on Mac and on native x86-64 and ARM64 Linux
runners. Only the main-branch publisher can access the signing environment.
It takes packages from successful push builds at the current branch tips, signs
APT metadata and atomically pushes the apt branch and release tags. It refreshes
expiring metadata twice weekly. Re-run Publish tested packages on main to catch up
after a delivery failure. Watch the scheduled workflow for inactivity or failures.

The Homebrew tap polls the release tags. It generates versioned source archives
and updates the formula and corresponding tap tag together. The menu checks the
tap at startup, every six hours and on demand. Choose Release Channel, Stable or
Dev. A selection saves a preference and checks availability. Use the copy button
when ready, finish imports, back up the household and quit the menu before running
the command. The two formulas share data. Never start both login services.
Switching back can select an older build. A different storage contract blocks
startup until you review compatibility. Keep backups before trying Dev.

## Debian 13 with systemd

The package is named sketos. The internal service, account and data directory
retain their original names. This is for a new server. Do not install over an
existing manually deployed instance. Only add one channel. For Dev, substitute
dev in both the URI path and suite below. When switching back, wait for a newer
Stable version instead of forcing a downgrade.

Verify the public key fingerprint by an independent trusted route before installing
it. Stop if the key, signature or expiry check fails.

    curl -fsSLo sketos.gpg https://raw.githubusercontent.com/sketosnet/sketos/main/packaging/linux/sketos-archive-keyring.gpg
    gpg --show-keys --fingerprint sketos.gpg

Expected fingerprint: 4658 E2A6 501C 3F88 92A5 B110 1CC5 7EAF B76F 6348

    sudo install -d -m 755 /etc/apt/keyrings
    sudo install -m 644 sketos.gpg /etc/apt/keyrings/sketos.gpg
    echo 'deb [signed-by=/etc/apt/keyrings/sketos.gpg] https://raw.githubusercontent.com/sketosnet/sketos/apt/stable stable main' | sudo tee /etc/apt/sources.list.d/sketos.list
    sudo apt update
    apt-cache policy sketos
    sudo apt install sketos

The service binds to loopback. See [Debian setup](linux.md) for first sign-in.
For updates, finish work and back up the library before running sudo apt update
and sudo apt install --only-upgrade sketos. Package upgrades restart the service.
No workflow logs in to your server or deploys a development checkout.
