#!/bin/bash
set -euo pipefail
export GNUPGHOME="$RUNNER_TEMP/signing"
mkdir -m 700 "$GNUPGHOME"
trap 'gpgconf --kill gpg-agent; rm -rf -- "$GNUPGHOME"' EXIT
fingerprint=4658E2A6501C3F8892A5B1101CC57EAFB76F6348
printf '%s\n' "$SIGNING_KEY" | gpg --batch --import
unset SIGNING_KEY
for channel in stable dev; do
    dir="$RUNNER_TEMP/site/$channel"
    [[ -d "$dir/pool/main" ]] || continue
    next="$RUNNER_TEMP/signed-$channel"
    bash packaging/linux/publish-repository.sh "$dir/pool/main" "$next" "$fingerprint" "$channel"
    cmp packaging/linux/sketos-archive-keyring.gpg "$next/sketos-archive-keyring.gpg"
    gpgv --keyring "$PWD/packaging/linux/sketos-archive-keyring.gpg" "$next/dists/$channel/InRelease"
    grep -q '^Valid-Until:' "$next/dists/$channel/InRelease"
    mv "$dir" "$RUNNER_TEMP/previous-$channel"
    mv "$next" "$dir"
done
