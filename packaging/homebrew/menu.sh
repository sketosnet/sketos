#!/bin/bash
set -euo pipefail
app=$1
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$app/Contents/"{MacOS,Resources} "$tmp/Sketos.iconset"
assets=packaging/macos
plist="$app/Contents/Info.plist"
cp "$assets/Info.plist" "$plist"
plutil -replace CFBundleIdentifier -string net.sketos.homebrew "$plist"
plutil -replace CFBundleShortVersionString -string 0.9.0 "$plist"
plutil -insert SketosFormulaVersion -string "$3" "$plist"
plutil -replace CFBundleVersion -string "$2" "$plist"
xcrun swiftc -swift-version 5 -D HOMEBREW -O "$assets/main.swift" -o "$app/Contents/MacOS/Sketos"
xcrun swift "$assets/icon.swift" "$tmp/Sketos.iconset"
iconutil -c icns "$tmp/Sketos.iconset" -o "$app/Contents/Resources/Sketos.icns"
codesign --force --sign - --options runtime "$app"
codesign --verify --strict --deep "$app"
