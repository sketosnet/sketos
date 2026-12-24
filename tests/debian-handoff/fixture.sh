#!/usr/bin/env bash
# Disposable GitHub VM only. The installed package and service are synthetic.
set -euo pipefail
[[ ${GITHUB_ACTIONS:-} == true && ${RUNNER_ENVIRONMENT:-} == github-hosted ]]
[[ ${RUNNER_OS:-} == Linux && -d /run/systemd/system && $EUID -ne 0 ]]
[[ $# -eq 2 && $1 == /* && -f $1 && -f $2 ]]
deb=$1
migration=$2
[[ $(dpkg-deb -f "$deb" Package) == sketos ]]
version=$(dpkg-deb -f "$deb" Version)
[[ $version == '0.9.0~dev.20-1' ]]
dev=/opt/hearth-development
dropins=/etc/systemd/system/hearth.service.d
helper=/usr/local/sbin/hearth-dev-restart
policy=/etc/hearth/development.json
sudoers=/etc/sudoers.d/hearth-development
library=/var/lib/test-vault/TestLibrary
core=/var/lib/hearth/core
for name in hearth sketos; do
    if dpkg-query -W "$name" >/dev/null 2>&1 || getent passwd "$name" >/dev/null || getent group "$name" >/dev/null; then
        echo "Refusing a runner with an existing $name package, account or group." >&2
        exit 1
    fi
done
for path in /var/lib/hearth /var/lib/hearth-deploy /etc/hearth /usr/lib/hearth /var/lib/test-vault "$dev" "$dropins" "$helper" "$sudoers"; do
    [[ ! -e $path && ! -L $path ]]
done
if systemctl cat hearth.service >/dev/null 2>&1; then exit 1; fi
work=$(mktemp -d "${RUNNER_TEMP:?}/migration.XXXXXXXX")
old=67c73bcc8d9f559000528026bf552d28ade0a9dcb223d5185225f42abd570229
tree=$work/package
dpkg-deb --raw-extract "$deb" "$tree"
new=$(cat "$tree/usr/share/hearth/storage-contract")
[[ $new =~ ^[a-f0-9]{64}$ && $old != "$new" ]]
sed -i -e 's/^Package: .*/Package: hearth/' -e 's/^Version: .*/Version: 0.9.0~preview.1-1/' \
    -e '/^Conflicts:/d' "$tree/DEBIAN/control"
sed -i "s/$new/$old/g" "$tree/DEBIAN/preinst"
grep -Fq "$old" "$tree/DEBIAN/preinst"
printf '%s\n' "$old" > "$tree/usr/share/hearth/storage-contract"
printf '%s\n' '{"channel":"Debian package","version":"0.9.0~preview.1-1","previous":null,"commit":"fixture"}' > "$tree/usr/lib/hearth/release.json"
dpkg-deb --root-owner-group --build "$tree" "$work/hearth.deb"
sudo env DEBIAN_FRONTEND=noninteractive apt-get install -y "$work/hearth.deb"
sudo /usr/lib/hearth/check-ready
[[ $(sudo cat /var/lib/hearth-deploy/storage-contract) == "$old" ]]
instance=$(sudo cat "$core/instance")
[[ -n $instance ]]
uid=$(id -u hearth)
printf '%s\n' retained | sudo -u hearth tee "$core/fixture.txt" >/dev/null

sudo /usr/bin/python3 -I - <<'CLAIM'
import urllib.request,json,secrets
from pathlib import Path
url,token=Path('/var/lib/hearth/core/setup-link').read_text().strip().split('#')
def api(action,body,key):
    req=urllib.request.Request(url+'api/'+action,json.dumps(body).encode(),{'Origin':url.rstrip('/'),'Content-Type':'application/json','Authorization':'Bearer '+key})
    return json.load(urllib.request.urlopen(req,timeout=10))
owner=api('claim',dict(name='Fixture',user='owner',password=secrets.token_hex(16)),token)
api('set-app',dict(app='photos',enabled=True),owner['token'])
CLAIM
sudo sed -i 's/^HEARTH_PORT=.*/HEARTH_PORT=8790/' /etc/hearth/service.conf
sudo install -d -m 0755 "$dropins" /var/lib/test-vault
sudo install -d -m 0700 -o hearth -g hearth "$library"
cat > "$work/vault.conf" <<'EOF'
[Unit]
RequiresMountsFor=/var/lib/test-vault/TestLibrary
[Service]
ReadWritePaths=/var/lib/test-vault/TestLibrary
EOF
sudo install -m 0664 "$work/vault.conf" "$dropins/vault.conf"
binary=$(sha256sum /usr/lib/hearth/hearth-server | cut -d' ' -f1)
printf '%s\n' '// Synthetic UI fixture' > "$work/admin.js"
web=$(sha256sum "$work/admin.js" | cut -d' ' -f1)
sudo install -d -m 0755 "$dev/servers/$binary" "$dev/assets/$web"
sudo install -m 0755 /usr/lib/hearth/hearth-server "$dev/servers/$binary/hearth-server"
sudo install -m 0644 "$work/admin.js" "$dev/assets/$web/admin.js"
sudo ln -s "servers/$binary" "$dev/server-current"
sudo ln -s "assets/$web" "$dev/web-current"
marker='# Hearth development workflow; managed by dev-setup.py'
{
    echo "$marker"
    cat <<'EOF'
[Service]
Environment=HEARTH_DEV_ASSETS=1
Environment=HEARTH_DEV_ASSET_ROOT=/opt/hearth-development/web-current
ExecStart=
ExecStart=/opt/hearth-development/server-current/hearth-server --data /var/lib/hearth/core --port ${HEARTH_PORT}
EOF
} > "$work/50-development.conf"
sudo install -m 0644 "$work/50-development.conf" "$dropins/50-development.conf"
printf '%s\n' '#!/bin/sh' "$marker" 'exit 1' > "$work/helper"
sudo install -m 0755 "$work/helper" "$helper"
# Comment only. This fixture must never grant privileges.
printf '%s\n' "$marker" '# No grants.' > "$work/sudoers"
sudo install -m 0440 "$work/sudoers" "$sudoers"
printf '%s\n' '{"checkout":"/home/fixture/hearth-dev","user":"fixture"}' | sudo tee "$policy" >/dev/null
sudo systemctl daemon-reload
sudo systemctl restart hearth.service || { sudo journalctl -u hearth.service --no-pager -n 12; exit 1; }
sudo /usr/lib/hearth/check-ready
pid=$(systemctl show -p MainPID --value hearth.service)
[[ $(sudo readlink "/proc/$pid/exe") == "$dev/servers/$binary/hearth-server" ]]

# Change only the three fixture-specific constants in an isolated copy.
/usr/bin/python3 -I - "$migration" "$work/migration.py" "$binary" <<'PY'
from pathlib import Path
import re, sys
text = Path(sys.argv[1]).read_text()
for name, value in {
    "LEGACY_BINARY": repr(sys.argv[3]),
    "LIBRARY": "Path('/var/lib/test-vault/TestLibrary')",
    "IS_NAS": "False",
}.items():
    text, count = re.subn(rf"^{name} = .+$", f"{name} = {value}", text, flags=re.MULTILINE)
    if count != 1:
        raise SystemExit(f"Unexpected migration constant {name}")
Path(sys.argv[2]).write_text(text)
PY
# Force a rehearsal-only failure after backup. The original service and
# credentials must still be in place and serving the original household.
sed 's/^        probe(folder)$/        raise RuntimeError("fixture probe failure")/' "$work/migration.py" > "$work/negative.py"
grep -q "fixture probe failure" "$work/negative.py"
if sudo /usr/bin/python3 -I "$work/negative.py" --apply > "$work/negative.log" 2>&1; then
    echo 'Fault injection should have failed.' >&2
    exit 1
fi
grep -F 'No package switch was made. Original service is running.' "$work/negative.log" || { tail -40 "$work/negative.log"; exit 1; }
sudo /usr/lib/hearth/check-ready
[[ $(sudo cat "$core/instance") == "$instance" ]]
[[ $(sudo cat /var/lib/hearth-deploy/storage-contract) == "$old" ]]
sudo test -f "$dropins/50-development.conf"
sudo test -f "$helper"
sudo install -d -m 0700 /run/sketos-handoff-test
sudo install -m 0600 "$work/migration.py" /run/sketos-handoff-test/migration.py
sudo systemd-run --unit=sketos-handoff-test --wait --collect --property=UMask=0077 --property=StandardOutput=journal --property=StandardError=journal /usr/bin/python3 -I /run/sketos-handoff-test/migration.py --apply || { sudo journalctl --no-pager -u sketos-handoff-test -n 40 -o cat; exit 1; }
sudo journalctl --no-pager -u sketos-handoff-test -n 8 -o cat
curl --noproxy '*' --max-time 10 -fsS http://127.0.0.1:8790/admin.js | grep -F 'status==="Running"&&c.estimates' >/dev/null
sudo /usr/lib/hearth/check-ready
systemctl is-active --quiet hearth.service
systemctl is-enabled --quiet hearth.service
pid=$(systemctl show -p MainPID --value hearth.service)
[[ $(sudo readlink "/proc/$pid/exe") == /usr/lib/hearth/hearth-server ]]
[[ $(dpkg-query -W -f='${Status} ${Version}' sketos) == "install ok installed $version" ]]
[[ $(sudo cat /var/lib/hearth-deploy/storage-contract) == "$new" ]]
[[ $(sudo cat "$core/instance") == "$instance" && $(id -u hearth) == "$uid" ]]
[[ $(sudo cat "$core/fixture.txt") == retained ]]
sudo grep -Fxq 'HEARTH_PORT=8790' /etc/hearth/service.conf
sudo cmp "$work/vault.conf" "$dropins/vault.conf"
for path in "$helper" "$policy" "$sudoers" "$dropins/50-development.conf"; do
    sudo test ! -e "$path"
    sudo test ! -L "$path"
done
echo 'PASS: development service to signed Sketos Dev 20, original household, UID, port and vault override retained.'
