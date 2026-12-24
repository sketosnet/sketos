#!/bin/bash
# Generate a signed static APT repository. Never uploads or handles credentials.
set -euo pipefail
export LC_ALL=C
suite=${4:-stable}
[[ $suite == stable || $suite == dev ]]
input=${1:?Usage: publish-repository.sh RELEASES OUTPUT SIGNING_KEY_FINGERPRINT}
output=${2:?Supply a NEW repository directory}
key=${3:?Supply the full fingerprint of the dedicated release signing key}
[[ $key =~ ^[A-Fa-f0-9]{40,64}$ ]] || { echo 'Use a full signing-key fingerprint.' >&2; exit 1; }
[[ ! -e $output ]] || { echo 'Use a fresh output directory; publish it atomically.' >&2; exit 1; }
mkdir -p "$output/pool/main" "$output/dists/$suite/main/binary-amd64" "$output/dists/$suite/main/binary-arm64"
output=$(cd "$output" && pwd)
found=false
while IFS= read -r -d '' package; do
    name=$(basename "$package")
    [[ ! -e "$output/pool/main/$name" ]] || { echo "Duplicate package $name" >&2; exit 1; }
    [[ $(dpkg-deb -f "$package" Package) == sketos ]] || { echo 'Expected Sketos packages only.' >&2; exit 1; }
    cp "$package" "$output/pool/main/"
    found=true
done < <(find "$input" -type f -name '*.deb' -print0)
$found || { echo 'No packages found.' >&2; exit 1; }
cd "$output"
for arch in amd64 arm64; do
    dpkg-scanpackages --multiversion --arch "$arch" pool /dev/null > "dists/$suite/main/binary-$arch/Packages"
    gzip -n -k "dists/$suite/main/binary-$arch/Packages"
done
# Clients reject stale metadata. Publish a refreshed signed snapshot at least
# weekly, even when there is no new Sketos release. Never disable expiry checks.
valid=$(date -u -d '+14 days' -R)
apt-ftparchive \
    -o APT::FTPArchive::Release::Origin=Sketos \
    -o APT::FTPArchive::Release::Label=Sketos \
    -o APT::FTPArchive::Release::Suite="$suite" \
    -o APT::FTPArchive::Release::Codename="$suite" \
    -o APT::FTPArchive::Release::Architectures='amd64 arm64' \
    -o APT::FTPArchive::Release::Components=main \
    release "dists/$suite" > Release.tmp
# Older apt-ftparchive silently ignores Valid-Until. Set it explicitly
# before signing and keep the temporary file outside the indexed directory.
grep -q '^Date: ' Release.tmp
sed -e '/^Valid-Until:/d' -e "/^Date: /a Valid-Until: $valid" Release.tmp > "dists/$suite/Release"
rm -f Release.tmp
grep -Fxq "Valid-Until: $valid" "dists/$suite/Release"
gpg --batch --local-user "$key" --digest-algo SHA256 --clearsign --output dists/$suite/InRelease dists/$suite/Release
gpg --batch --local-user "$key" --digest-algo SHA256 --armor --detach-sign --output dists/$suite/Release.gpg dists/$suite/Release
gpg --batch --export "$key" > sketos-archive-keyring.gpg
echo "Signed repository prepared at $output. Review it before publishing over private HTTPS."
