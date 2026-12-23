#!/bin/sh
# Bootstrap the private test build. Do not change login files or system services.
set -eu
umask 077
cd "$(dirname "$0")/.."
for tool in git cargo rustc cc; do
    if ! command -v "$tool" >/dev/null 2>&1; then
        echo "Missing $tool. See docs/updates.md for prerequisites." >&2
        exit 1
    fi
done

case "$(git symbolic-ref --quiet --short HEAD)" in
    main) channel=main ;;
    feat/recoverable-core) channel=preview ;;
    *) echo 'Run from main or feat/recoverable-core in a trusted checkout.' >&2; exit 1 ;;
esac

case "$(git config --get remote.origin.url)" in
    git@github.com:sketosnet/sketos.git|git@github.com:sketosnet/sketos) set -- --ssh ;;
    https://github.com/sketosnet/sketos.git|https://github.com/sketosnet/sketos) set -- ;;
    *) echo 'Use the official sketosnet/sketos SSH or HTTPS clone URL. See docs/updates.md.' >&2; exit 1 ;;
esac

if [ -n "$(git status --porcelain)" ]; then
    echo 'Use a clean checkout. No local changes were discarded.' >&2
    exit 1
fi

echo "Installing the $channel test build for $(uname -s) $(uname -m) as the current user."
root="${HEARTH_UPDATE_ROOT:-$HOME/.local/share/hearth-test}"
case "$root" in
    /*) ;;
    *) echo 'Use an absolute installation path.' >&2; exit 1 ;;
esac
if [ -e "$root/core" ] || [ -L "$root/core" ]; then
    if [ -L "$root/core" ] || [ -L "$root/core/state.json" ] || [ ! -f "$root/core/state.json" ]; then
        echo 'Check the original Core directory and settings before updating. Nothing was initialized.' >&2
        exit 1
    fi
    # The version 1 updater correctly refuses a changed storage contract.
    # Bootstrap the checked-out reader, then resume normal same-format updates.
    if [ -f "$root/current/release.json" ] && grep -q '"hearth-core-1"' "$root/current/release.json"; then
        cargo run --release --locked --bin hearth-update -- --channel "$channel" "$@"
        exec sh scripts/start-test.sh
    fi
    exec sh scripts/start-test.sh --update
fi
if [ -e "$root/current" ] || [ -L "$root/current" ]; then
    # A previous Core installation must never silently re-claim a missing store.
    if [ ! -f "$root/household/hearth.sqlite" ] || [ ! -f "$root/current/release.json" ] ||
       grep -q '"core_format"' "$root/current/release.json"; then
        echo 'Installed programs found without Core settings. Check the volume and docs/updates.md.' >&2
        exit 1
    fi
    echo 'Leaving the previous library in household. Setting up Sketos Core separately.'
fi
cargo run --release --locked --target-dir "$root/target" --bin hearth-update -- --channel "$channel" "$@"
exec "$root/current/hearth-server" --data "$root/core" --init --open
