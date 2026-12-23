#!/bin/bash
# Only verified, stapled installers reach the distribution directory.
set -euo pipefail
cd "$(dirname "$0")/../.."
: "${HEARTH_SIGNING_IDENTITY:?Set the full Developer ID Application identity}"
: "${HEARTH_INSTALLER_IDENTITY:?Set the full Developer ID Installer identity}"
: "${HEARTH_NOTARY_PROFILE:?Set the notarytool keychain profile name}"
[[ $HEARTH_SIGNING_IDENTITY == "Developer ID Application: "* &&
   $HEARTH_INSTALLER_IDENTITY == "Developer ID Installer: "* &&
   ${HEARTH_SIGNING_IDENTITY#*: } == "${HEARTH_INSTALLER_IDENTITY#*: }" ]] ||
   { echo 'Use matching Developer ID identities.' >&2; exit 1; }
[[ -z $(git status --porcelain) ]] || { echo 'Commit or review pending changes first.' >&2; exit 1; }
export HEARTH_BUILD_COMMIT=$(git rev-parse HEAD)
export GITHUB_RUN_NUMBER=${HEARTH_BUILD_NUMBER:-$(git rev-list --count HEAD)}
export MACOSX_DEPLOYMENT_TARGET=12.3
export RUSTFLAGS="--remap-path-prefix=$HOME=/build --remap-path-prefix=$PWD=/src"
mkdir -p target
stage=$(mktemp -d "$PWD/target/signing.XXXXXXXX")
for pair in arm64:aarch64 x86_64:x86_64; do
    arch=${pair%:*}
    triple=${pair#*:}-apple-darwin
    cargo build --locked --release --target "$triple" --bin hearth-server
    mkdir -p "$stage/$arch"
    cp "target/$triple/release/hearth-server" "$stage/$arch/"
    lipo "$stage/$arch/hearth-server" -verify_arch "$arch"
    if LC_ALL=C grep -aFq "$HOME/" "$stage/$arch/hearth-server"; then
        echo 'Unexpected home path in server.' >&2
        exit 1
    fi
done
bash packaging/macos/build.sh "$stage" "$stage"
packages=("$stage"/*.pkg)
pkg=${packages[0]}
python3 packaging/macos/smoke.py "$pkg"
pkgutil --check-signature "$pkg"
spctl --assess --type install --verbose=4 "$pkg"
dest="target/distribution/$GITHUB_RUN_NUMBER"
mkdir -p target/distribution
mkdir "$dest"
cp "$pkg" "$dest/"
(cd "$dest" && shasum -a 256 *.pkg > SHA256SUMS)
echo "Verified package in $dest"
