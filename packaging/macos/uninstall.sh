#!/bin/bash
# Remove known program files only. Keep the non-login identity so that its
# private data cannot be handed to a different user by reusing the numeric ID.
set -euo pipefail
export PATH=/usr/bin:/bin:/usr/sbin:/sbin
label=net.sketos.server
base="/Library/Application Support/Hearth"
job="/Library/LaunchDaemons/$label.plist"
app="/Applications/Sketos.app"
contents="$app/Contents"

fail() { echo "Sketos removal stopped. $*" >&2; exit 1; }
[[ "$#" == 1 && "$1" == --keep-data && "$EUID" == 0 && "$(uname -s)" == Darwin ]] ||
    fail "Run as an administrator with --keep-data."
pkgutil --pkg-info "$label.pkg" >/dev/null || fail "Missing installer receipt."
for path in "$base" "$base/bin" "$base/service-id" "$job" "$app" "$contents" \
            "$contents/MacOS" "$contents/Resources" "$contents/_CodeSignature"; do
    [[ ! -L "$path" && "$(stat -f '%u' "$path")" == 0 ]] || fail "Unexpected ownership or link at $path."
done
[[ "$(id -u _hearth)" == "$(cat "$base/service-id")" ]] || fail "Service identity changed."
[[ "$(/usr/libexec/PlistBuddy -c 'Print :Label' "$job")" == "$label" ]] || fail "Unexpected system job."
[[ "$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$contents/Info.plist")" == "$label" ]] || fail "Different application."
codesign --verify --strict --deep "$app" || fail "Unexpected app contents."
if pgrep -x Sketos >/dev/null; then fail "Quit the Sketos menu app first."; fi
if launchctl print "system/$label" >/dev/null 2>&1; then
    launchctl bootout "system/$label"
fi
for attempt in {1..35}; do
    if ! pgrep -u _hearth -x hearth-server >/dev/null; then break; fi
    sleep 1
done
if pgrep -u _hearth -x hearth-server >/dev/null; then fail "Core is still running."; fi
# Never walk or change the ownership of Data, Console, or any home folder.
remove_programs() {
    rm -f "$job" "$base/bin/hearth-server" "$base/bin/Core.sb"
    rm -f "$contents/Info.plist" "$contents/MacOS/Sketos" "$contents/Resources/Sketos.icns" \
          "$contents/_CodeSignature/CodeResources"
    rmdir "$contents/MacOS" "$contents/Resources" "$contents/_CodeSignature" "$contents" "$app" ||
        echo "Unrecognized app files were left in Applications." >&2
    pkgutil --forget "$label.pkg" >/dev/null
    rm -f "$base/bin/uninstall"
    rmdir "$base/bin" || echo "Unrecognized files were left in the program directory." >&2
    echo "Sketos stopped and removed. Machine data and the private service account were kept."
}
remove_programs
