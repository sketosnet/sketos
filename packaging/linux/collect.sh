#!/bin/bash
# No checkout or execution of a development build on this runner.
set -euo pipefail
site="$RUNNER_TEMP/site"
repo="https://github.com/sketosnet/sketos.git"
if git ls-remote --exit-code --heads "$repo" apt > /dev/null; then
    git clone -q --no-tags --depth=1 --single-branch -b apt "$repo" "$site"
else
    git init -q -b apt "$site"
    git -C "$site" remote add origin "$repo"
fi
: > "$RUNNER_TEMP/tags"
for branch in main develop; do
    channel=stable
    [[ $branch == main ]] || channel=dev
    sha=$(gh api "repos/$GITHUB_REPOSITORY/commits/$branch" --jq .sha)
    [[ $sha =~ ^[0-9a-f]{40}$ ]]
    run=$(gh api "repos/$GITHUB_REPOSITORY/actions/workflows/build.yml/runs?branch=$branch&event=push&head_sha=$sha&status=success" --jq '.workflow_runs[0] | select(. != null) | [.id,.run_number] | @tsv')
    [[ -n $run ]] || continue
    read -r id number <<< "$run"
    [[ $id =~ ^[0-9]+$ && $number =~ ^[0-9]+$ ]]
    version=$(gh api "repos/$GITHUB_REPOSITORY/contents/VERSION?ref=$sha" --jq .content | base64 -d)
    [[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+(-preview\.[0-9]+)?$ ]]
    tag=sketos-v$version
    if [[ $channel == dev ]]; then
        version="${version%%-*}-dev.$number"
        tag=sketos-dev-v$version
    fi
    previous=$(git ls-remote --refs "$repo" "refs/tags/$tag" | cut -f1)
    if [[ -n $previous ]]; then
        [[ $previous == "$sha" ]] || { echo "Bump VERSION before releasing a changed build"; exit 1; }
        continue
    fi
    input="$RUNNER_TEMP/$channel"
    mkdir -p "$input"
    for cpu in X64 ARM64; do
        arch=amd64
        [[ $cpu == X64 ]] || arch=arm64
        gh run download "$id" -n "deb-$cpu" -D "$input/$cpu"
        debver=$(echo "$version" | tr - '~')-1
        file="sketos_${debver}_${arch}.deb"
        path="$input/$cpu/$file"
        [[ -f $path && ! -L $path ]]
        [[ $(dpkg-deb -f "$path" Package) == sketos ]]
        [[ $(dpkg-deb -f "$path" Architecture) == "$arch" ]]
        [[ $(dpkg-deb -f "$path" Version) == "$debver" ]]
        mkdir -p "$site/$channel/pool/main"
        cp "$path" "$site/$channel/pool/main/"
    done
    printf '%s %s\n' "$sha" "$tag" >> "$RUNNER_TEMP/tags"
done
