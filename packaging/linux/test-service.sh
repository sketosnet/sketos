#!/bin/bash
# Destructive package tests: only a fresh GitHub-hosted Linux VM, never a server.
set -euo pipefail
[[ ${GITHUB_ACTIONS:-} == true && ${RUNNER_ENVIRONMENT:-} == github-hosted ]]
[[ $(uname -s) == Linux && -d /run/systemd/system ]]
[[ ! -e /var/lib/hearth && ! -e /var/lib/hearth-deploy ]]
! getent passwd hearth >/dev/null
first=${1:?Supply the first test package}
second=${2:?Supply the second test package}
export GNUPGHOME="$RUNNER_TEMP/hearth-signing-fixture"
mkdir -m 0700 "$GNUPGHOME"
trap 'gpgconf --kill gpg-agent; rm -rf "$GNUPGHOME"' EXIT
gpg --batch --pinentry-mode loopback --passphrase '' --quick-generate-key 'Sketos CI fixture <ci@example.invalid>' ed25519 sign 1d
sudo install -d -m 0755 /etc/hearth
gpg --export ci@example.invalid | sudo tee /etc/hearth/release-keyring.gpg >/dev/null
sudo chmod 0644 /etc/hearth/release-keyring.gpg
for package in "$first" "$second"; do
    gpg --batch --armor --detach-sign "$(dirname "$package")/release.json"
done
sudo python3 packaging/linux/install-release.py "$(dirname "$first")" <<<Y
sudo /usr/lib/hearth/check-ready
sudo runuser -u hearth -- test ! -w /usr/lib/hearth/hearth-server
sudo runuser -u hearth -- test ! -w /var/lib/hearth-deploy/storage-contract
uid=$(id -u hearth)
instance=$(sudo cat /var/lib/hearth/core/instance)
sudo sh -c 'printf retained > /var/lib/hearth/core/fixture.txt'
sudo systemctl stop hearth
[[ $(systemctl show --property=ExecMainStatus --value hearth) == 0 ]]
sudo systemctl start hearth
sudo /usr/lib/hearth/check-ready
sudo hearth-install-release "$(dirname "$second")" <<<Y
sudo /usr/lib/hearth/check-ready
pid=$(systemctl show --property=MainPID --value hearth)
trial="$RUNNER_TEMP/hearth-rejected"
mkdir "$trial"
cp "$(dirname "$second")/"* "$trial/"
printf changed >> "$trial/$(basename "$second")"
if sudo hearth-install-release "$trial" <<<Y; then
    echo 'Unexpected installation of a changed package' >&2; exit 1
fi
[[ $(systemctl show --property=MainPID --value hearth) == "$pid" ]]
cp "$second" "$trial/$(basename "$second")"
python3 - "$trial/release.json" <<'PY'
import json, sys
from pathlib import Path
p = Path(sys.argv[1])
manifest = json.loads(p.read_text())
manifest['storage_contract'] = 'f' * 64
p.write_text(json.dumps(manifest))
PY
gpg --batch --yes --armor --detach-sign "$trial/release.json"
if sudo hearth-install-release "$trial" <<<Y; then
    echo 'Unexpected installation across a storage-contract change' >&2; exit 1
fi
[[ $(systemctl show --property=MainPID --value hearth) == "$pid" ]]
[[ $(id -u hearth) == "$uid" ]]
[[ $(sudo cat /var/lib/hearth/core/instance) == "$instance" ]]
[[ $(sudo cat /var/lib/hearth/core/fixture.txt) == retained ]]
if sudo hearth-install-release "$(dirname "$first")" <<<Y; then
    echo 'Unexpected implicit downgrade' >&2; exit 1
fi
sudo hearth-install-release "$(dirname "$first")" --rollback <<<Y
sudo /usr/lib/hearth/check-ready
[[ $(sudo cat /var/lib/hearth/core/instance) == "$instance" ]]
# A disabled service must remain disabled across an update.
sudo systemctl disable --now hearth
sudo apt-get install -y "$second"
! systemctl is-enabled --quiet hearth
! systemctl is-active --quiet hearth
sudo systemctl enable --now hearth
sudo /usr/lib/hearth/check-ready
# Missing data may not be replaced with a new household during configuration.
sudo systemctl stop hearth
sudo mv /var/lib/hearth/core /var/lib/hearth/preserved
if sudo /var/lib/dpkg/info/hearth.postinst configure; then
    echo 'Unexpected initialization after household disappearance' >&2; exit 1
fi
[[ ! -e /var/lib/hearth/core ]]
sudo mv /var/lib/hearth/preserved /var/lib/hearth/core
sudo /var/lib/dpkg/info/hearth.postinst configure
sudo /usr/lib/hearth/check-ready
sudo apt-get purge -y hearth
[[ $(sudo cat /var/lib/hearth/core/instance) == "$instance" ]]
[[ $(sudo cat /var/lib/hearth/core/fixture.txt) == retained ]]
[[ $(id -u hearth) == "$uid" ]]
sudo apt-get install -y "$first"
sudo /usr/lib/hearth/check-ready
[[ $(sudo cat /var/lib/hearth/core/instance) == "$instance" ]]
echo 'PASS: install, startup, SIGTERM, upgrade, downgrade, disabled service, missing data, purge and reinstall'
bash packaging/linux/test-repository.sh "$first" "$second"
