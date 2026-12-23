#!/bin/bash
# Generate a signed static APT repository. Never uploads or handles credentials.
set -euo pipefail
export LC_ALL=C
input=${1:?Usage: publish-repository.sh RELEASES OUTPUT SIGNING_KEY_FINGERPRINT}
output=${2:?Supply a NEW repository directory}
key=${3:?Supply the full fingerprint of the dedicated release signing key}
[[ $key =~ ^[A-Fa-f0-9]{40,64}$ ]] || { echo 'Use a full signing-key fingerprint.' >&2; exit 1; }
[[ ! -e $output ]] || { echo 'Use a fresh output directory; publish it atomically.' >&2; exit 1; }
mkdir -p "$output/pool/main" "$output/dists/stable/main/binary-amd64" "$output/dists/stable/main/binary-arm64"
output=$(cd "$output" && pwd)
found=false
while IFS= read -r -d '' package; do
    name=$(basename "$package")
    [[ ! -e "$output/pool/main/$name" ]] || { echo "Duplicate package $name" >&2; exit 1; }
    [[ $(dpkg-deb -f "$package" Package) == hearth ]] || { echo 'Expected Sketos packages only.' >&2; exit 1; }
    cp "$package" "$output/pool/main/"
    found=true
done < <(find "$input" -type f -name '*.deb' -print0)
$found || { echo 'No packages found.' >&2; exit 1; }
cd "$output"
for arch in amd64 arm64; do
    dpkg-scanpackages --multiversion --arch "$arch" pool /dev/null > "dists/stable/main/binary-$arch/Packages"
    gzip -n -k "dists/stable/main/binary-$arch/Packages"
done
# Clients reject stale metadata. Publish a refreshed signed snapshot at least
# weekly, even when there is no new Sketos release. Never disable expiry checks.
valid=$(date -u -d '+14 days' -R)
apt-ftparchive \
    -o APT::FTPArchive::Release::Origin=Sketos \
    -o APT::FTPArchive::Release::Label=Sketos \
    -o APT::FTPArchive::Release::Suite=stable \
    -o APT::FTPArchive::Release::Codename=stable \
    -o APT::FTPArchive::Release::Architectures='amd64 arm64' \
    -o APT::FTPArchive::Release::Components=main \
    -o "APT::FTPArchive::Release::Valid-Until=$valid" \
    release dists/stable > dists/stable/Release
gpg --batch --local-user "$key" --digest-algo SHA256 --clearsign --output dists/stable/InRelease dists/stable/Release
gpg --batch --local-user "$key" --digest-algo SHA256 --armor --detach-sign --output dists/stable/Release.gpg dists/stable/Release
gpg --batch --export "$key" > hearth-archive-keyring.gpg
echo "Signed repository prepared at $output. Review it before publishing over private HTTPS."
