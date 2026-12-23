#!/bin/sh
# From the repo root. The working directory and all credentials are disposable.
set -eu
umask 077
cd "$(dirname "$0")/.."
if [ -n "${HEARTH_BIN_DIR:-}" ]; then
    bin=$(cd "$HEARTH_BIN_DIR" && pwd -P)
else
    cargo build --locked --bins
    bin=$(cd "${CARGO_TARGET_DIR:-target}/debug" && pwd)
fi
trial=$(mktemp -d "${TMPDIR:-/tmp}/hearth-drill.XXXXXXXX")
trial=$(cd "$trial" && pwd)
trap 'rm -rf "$trial"' EXIT
cd "$trial"

owner() { "$bin/hearth" --store home.sqlite --key alex.key "$@"; }
reader() { "$bin/hearth" --store home.sqlite --key bea.key "$@"; }
restored() { "$bin/hearth" --store restored.sqlite --key new.key "$@"; }
require_denial() {
    if "$@" >output.txt 2>error.txt; then
        echo "Unexpected access." >&2
        exit 1
    fi
    grep -Eq 'resource unavailable|access denied' error.txt || { cat error.txt >&2; exit 1; }
}

printf '# Picnic\n[Private image](photo.ppm)\n' > plan.md
printf 'P3\n1 1\n255\n17 86 73\n' > photo.ppm
owner init alex
owner enroll bea bea.key
owner save plan.md plan.md --expect 0 --op note-1
owner save photo.ppm photo.ppm --expect 0 --op image-1
owner share plan.md bea
reader export plan.md copy.md
cmp plan.md copy.md
require_denial reader export photo.ppm leaked.ppm
echo 'Bea opened the note. The linked image stayed private.'

owner backup copy.hearth recovery.key
owner revoke plan.md bea
require_denial reader export plan.md revoked.md
mv home.sqlite retired.sqlite
"$bin/hearth-recover" verify copy.hearth recovery.key
"$bin/hearth-recover" restore copy.hearth recovery.key restored.sqlite new.key
require_denial "$bin/hearth" --store restored.sqlite --key bea.key list
restored shares
restored enroll bea replacement.key
require_denial "$bin/hearth" --store restored.sqlite --key replacement.key export plan.md stale.md
restored share plan.md bea
"$bin/hearth" --store restored.sqlite --key replacement.key export plan.md restored.md
restored export photo.ppm restored.ppm
cmp plan.md restored.md
cmp photo.ppm restored.ppm
echo 'Passed. Both files match. Bea regained access only after a fresh grant.'
