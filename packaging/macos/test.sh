#!/bin/bash
# Install only on a new GitHub-hosted macOS VM. Never use a developer's machine.
set -euo pipefail
[[ "$GITHUB_ACTIONS" == true && "$RUNNER_ENVIRONMENT" == github-hosted && "$(uname -s)" == Darwin ]]
cd "$(dirname "$0")/../.."
pkg=$1
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
base="/Library/Application Support/Hearth"
job=net.sketos.server
app=/Applications/Sketos.app
test ! -e "$app" && test ! -e "$base" || exit 1
install_test_package() {
    if ! sudo /usr/sbin/installer -pkg "$pkg" -target / -verboseR; then
        sudo tail -120 /var/log/install.log | grep -iE 'hearth|failed|error' | tail -30 || true
        sudo launchctl print "system/$job" | grep -E 'state =|last exit|runs =|program =' || true
        if sudo test -x "$base/bin/hearth-server"; then
            sudo ls -lan "$base" "$base/Data" || true
            sudo -u _hearth /usr/bin/sandbox-exec -f "$base/bin/Core.sb" "$base/bin/hearth-server" --help | head -10 || true
        fi
        exit 1
    fi
}
install_test_package
codesign --verify --deep --strict --all-architectures --verbose=2 "$app"
codesign --verify --strict --all-architectures "$base/bin/hearth-server"
plutil -lint "$app/Contents/Info.plist"
test -s "$app/Contents/Resources/Sketos.icns"
test ! -e "$app/Contents/Helpers"
for program in "$app/Contents/MacOS/Sketos" "$base/bin/hearth-server"; do
    test -x "$program"
    if [[ $# == 1 ]]; then lipo "$program" -verify_arch arm64 x86_64; fi
    lipo -info "$program"
done
for arch in arm64 x86_64; do
    codesign --display --arch "$arch" --entitlements - --xml "$app/Contents/MacOS/Sketos" >"$tmp/signed.plist"
    python3 - "$tmp/signed.plist" <<'END'
import plistlib,sys
assert plistlib.load(open(sys.argv[1], 'rb')) == {
  'com.apple.security.app-sandbox': True,
  'com.apple.security.temporary-exception.files.absolute-path.read-only': ['/Library/Application Support/Hearth/Console/']
}
END
done
echo "Testing installed service on $(uname -m)"
sudo -u _hearth test -w "$base/write-probe"
if sudo -u _hearth /usr/bin/sandbox-exec -f "$base/bin/Core.sb" "$base/bin/hearth-server" --data "$base/Data/core" --mac-service --help >/dev/null; then
    echo "Service profile loads"
else
    exit 1
fi
python3 packaging/macos/check.py "$app/Contents/MacOS/Sketos" "$pkg"
shasum -a 256 "$pkg"
