# Sketos Homebrew preview for Mac

Requires macOS 13 or newer, Apple Command Line Tools and Homebrew. Homebrew may prompt to trust the tap.
Check the source first. Never turn off Gatekeeper. This preview builds the
server and flame app locally and uses an ad hoc signature. It has no Developer ID.

    brew install sketosnet/tap/sketos && sketos setup

Open the browser from the flame menu to claim the household within 30 minutes.
For an expired link run brew services restart sketos and then sketos setup.
After login the background service starts automatically. Run sketos open to
bring the menu back. Quit Menu Bar App leaves the server running. Use Home
Network to opt into private HTTPS. The Mac build has no public tunnel.
The local console is http://127.0.0.1:8790/ and the household lives under
~/Library/Application Support/Sketos Homebrew. Never share its setup-link.
This is a per-user service with your account's file access. It is separate
from the system installer and its dedicated account. No account migration
or automatic photo import occurs. Test on disposable data first.

## Switching from Hearth

Finish active imports, quit the Hearth menu, then run `brew services stop hearth`.
Back up the entire `~/Library/Application Support/Hearth Homebrew` folder and
any external media. Leave the original folder in place. Install Sketos using
the command above. The launcher recognizes the two previous Homebrew previews,
reuses the existing household and refuses to choose if both data folders exist.
Verify your account and libraries before retiring the old formula. Keep the old
service stopped. Upgrading the old tap alone will not switch products.

## Import

In the server Mac’s local console open Admin → Import → Browse drives.
Choose a mounted volume or folder, then Preview this folder. Check the
preview’s Review panel and choose Start import. The copy rechecks the folder
and can include changes after preview. Photos are shared with Everyone.
Unavailable libraries are skipped. Keep the device connected until completion.
The importer preserves originals and ignores symbolic links. macOS may require
removable-volume access for the service. Network shares, arbitrary folders in
your home directory and the startup volume are outside the picker.

Admin → Import also includes photo scans, file transfers, uploads and recent
drive jobs. Admin → Activity keeps server operations and links to Imports.

## Updates and removal

Choose **Release Channel** in the menu to follow Stable or opt into Dev. [Channel and update details](releases.md).

The flame menu checks release tags in the tap on launch and every
six hours while running. Check for Updates checks on demand. An upward arrow
indicates a newer version. Copy Upgrade Command places the commands on the
clipboard. Run them in Terminal when ready. The app never upgrades itself.
If GitHub access fails, check network access to GitHub in Terminal.


Quit the menu, stop the service with brew services stop sketos and back up
the entire household folder. Run brew update, brew upgrade sketos, then
sketos setup. If the storage contract changes, stop and review migration.
Do not remove the guard file. To uninstall, quit the menu, stop the service,
then run brew uninstall sketos. The household remains on disk.

## Publishing a Mac preview

The tap carries an archive of the required files. A Homebrew source
fetch does not need credentials for the development repository. For a reviewed
commit, generate an archive from the repository root. Use a new release version
and a fresh file for every update.

    git archive --format=tar.gz --prefix=sketos/ HEAD LICENSE Cargo.toml Cargo.lock src web packaging/homebrew packaging/macos/main.swift packaging/macos/Info.plist packaging/macos/icon.swift > "$archive"
    shasum -a 256 "$archive"

Review the archive before including it under Sources in the tap. Update the
formula URL, checksum, version, build commit and menu build number. Publish a matching sketos-vVERSION tag on the tap commit after verification. Verify
brew install and brew test with the tap and use a disposable household
for first-run testing. Never include a developer home, live library or Git token.
