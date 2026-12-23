#!/bin/bash
# Package native or universal builds. No signing credentials are needed for a local preview.
set -euo pipefail
cd "$(dirname "$0")/../.."
inputs=${1:?Usage: build.sh native|INPUT_DIRECTORY OUTPUT_DIRECTORY}
# INPUT_DIRECTORY contains arm64/ and x86_64/ from the same commit.
out=$2
mkdir -p "$out"
out=$(cd "$out" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
assets=packaging/macos
payload="$tmp/root"
app="$payload/Applications/Sketos.app"
base="$payload/Library/Application Support/Hearth"
label=net.sketos.server
mkdir -p "$base/bin" "$payload/Library/LaunchDaemons"
cp "$assets/Core.sb" "$base/bin/"
install -m 0755 "$assets/uninstall.sh" "$base/bin/uninstall"
cp "$assets/$label.plist" "$payload/Library/LaunchDaemons/"
plutil -lint "$assets/$label.plist"
contents="$app/Contents"
mkdir -p "$contents"/{MacOS,Resources}
version=$(awk -F'"' '/^version = / {print $2;exit}' Cargo.toml)
number=$(echo "$version" | cut -d- -f1)
identity="${HEARTH_SIGNING_IDENTITY:--}"
sign=(--force --sign "$identity" --options runtime)
if [[ $identity != - ]]; then
    sign+=(--timestamp)
elif [[ -n ${HEARTH_NOTARY_PROFILE:-} ]]; then
    echo "Apple notarization requires a Developer ID Application identity." >&2
    exit 1
fi
cp "$assets/Info.plist" "$contents/"
plutil -replace CFBundleShortVersionString -string "$number" "$contents/Info.plist"
plutil -replace CFBundleVersion -string "${GITHUB_RUN_NUMBER:-1}" "$contents/Info.plist"
plutil -lint "$contents/Info.plist"
minimum=$(/usr/libexec/PlistBuddy -c 'Print :LSMinimumSystemVersion' "$contents/Info.plist")
architectures=(arm64 x86_64)
package_arch=universal
if [[ "$inputs" == native ]]; then
    architectures=("$(uname -m)")
    package_arch=$(uname -m)
fi
for arch in "${architectures[@]}"; do
    # Current CLT no longer ships Intel Swift 5.6 back-deployment libraries.
    target_min=$minimum
    if [[ $arch == x86_64 ]]; then target_min=13.0; fi
    xcrun swiftc -swift-version 5 -O -target "$arch-apple-macosx$target_min" \
        "$assets/main.swift" -o "$tmp/$arch"
done
launcher_inputs=()
for arch in "${architectures[@]}"; do launcher_inputs+=("$tmp/$arch"); done
lipo -create "${launcher_inputs[@]}" -output "$contents/MacOS/Sketos"
binary="$base/bin/hearth-server"
if [[ "$inputs" == native || "$inputs" == native-ci ]]; then
    cp target/release/hearth-server "$binary"
else
    lipo -create "$inputs/arm64/hearth-server" "$inputs/x86_64/hearth-server" -output "$binary"
fi
chmod 755 "$binary"
codesign "${sign[@]}" "$binary"
mkdir "$tmp/Sketos.iconset"
xcrun swift "$assets/icon.swift" "$tmp/Sketos.iconset"
iconutil -c icns "$tmp/Sketos.iconset" -o "$contents/Resources/Sketos.icns"
codesign "${sign[@]}" --entitlements "$assets/Hearth.entitlements" "$app"
codesign --verify --deep --strict --all-architectures --verbose=2 "$app"
codesign --verify --strict --all-architectures "$binary"
pkg="$out/Sketos-$version-$package_arch.pkg"
pkgbuild --analyze --root "$payload" "$tmp/components.plist"
# pkgbuild may omit default-valued keys from its analysis (including on local CLT).
/usr/libexec/PlistBuddy -c "Set :0:BundleIsRelocatable false" "$tmp/components.plist" 2>/dev/null ||
    /usr/libexec/PlistBuddy -c "Add :0:BundleIsRelocatable bool false" "$tmp/components.plist"
/usr/libexec/PlistBuddy -c "Set :0:BundleOverwriteAction upgrade" "$tmp/components.plist" 2>/dev/null ||
    /usr/libexec/PlistBuddy -c "Add :0:BundleOverwriteAction string upgrade" "$tmp/components.plist"
args=(--root "$payload" --scripts "$assets/scripts" --component-plist "$tmp/components.plist"
      --identifier "$label.pkg" --version "$number.${GITHUB_RUN_NUMBER:-1}" --install-location / --ownership recommended)
if [[ $identity != - ]]; then
    args+=(--sign "$HEARTH_INSTALLER_IDENTITY" --timestamp)
fi
pkgbuild "${args[@]}" "$pkg"
if [[ -n ${HEARTH_NOTARY_PROFILE:-} ]]; then
    xcrun notarytool submit "$pkg" --keychain-profile "$HEARTH_NOTARY_PROFILE" --wait
    xcrun stapler staple "$pkg"
    xcrun stapler validate "$pkg"
fi
shasum -a 256 "$pkg"
