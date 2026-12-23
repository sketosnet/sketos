#!/bin/bash
# Called only inside the already guarded disposable service test.
set -euo pipefail
[[ ${GITHUB_ACTIONS:-} == true && ${RUNNER_ENVIRONMENT:-} == github-hosted ]]
first=${1:?First package}
second=${2:?Second package}
input="$RUNNER_TEMP/hearth-repo-input"
output="$RUNNER_TEMP/hearth-repo-output"
mkdir "$input"
cp "$first" "$second" "$input/"
key=$(gpg --batch --with-colons --list-keys ci@example.invalid | awk -F: '$1=="fpr" {print $10; exit}')
bash packaging/linux/publish-repository.sh "$input" "$output" "$key"
sudo cp -R "$output" /var/tmp/hearth-apt-fixture
sudo chmod -R a+rX /var/tmp/hearth-apt-fixture
sourcefile=/etc/apt/sources.list.d/hearth-ci.sources
printf '%s\n' 'Types: deb' 'URIs: file:/var/tmp/hearth-apt-fixture' 'Suites: stable' 'Components: main' 'Signed-By: /etc/hearth/release-keyring.gpg' | sudo tee "$sourcefile" >/dev/null
options=(-o "Dir::Etc::sourcelist=$sourcefile" -o 'Dir::Etc::sourceparts=-' -o 'APT::Update::Error-Mode=any')
sudo apt-get "${options[@]}" update
apt-cache policy hearth | grep -F '0.9.0~ci.1-1'
apt-cache policy hearth | grep -F '0.9.0~ci.2-1'
sudo sed -i 's/Label: Sketos/Label: Changed/' /var/tmp/hearth-apt-fixture/dists/stable/InRelease
if sudo apt-get "${options[@]}" update; then
    echo 'Unexpected acceptance of altered signed repository metadata' >&2; exit 1
fi
sudo rm "$sourcefile"
echo 'PASS: APT validates repository signatures and retains previous versions'
