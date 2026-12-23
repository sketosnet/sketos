#!/bin/sh
# Start the installed build. Updates are explicit and run outside the server.
set -eu
umask 077
root="${HEARTH_UPDATE_ROOT:-$HOME/.local/share/hearth-test}"
bin="$root/current"
if [ ! -x "$bin/hearth-server" ] || [ ! -f "$root/core/state.json" ]; then
    echo 'Missing Sketos Core installation or settings. See docs/updates.md. Nothing was initialized.' >&2
    exit 1
fi
case "$#:${1-}" in
    0:) ;;
    1:--update) "$bin/hearth-update" ;;
    1:--rollback) "$bin/hearth-update" --rollback ;;
    *) echo 'Usage: sh scripts/start-test.sh [--update | --rollback]' >&2; exit 1 ;;
esac
exec "$bin/hearth-server" --data "$root/core" --open
