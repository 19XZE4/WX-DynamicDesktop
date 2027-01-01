#!/bin/bash
# Publishes the setup that installer/build.sh made as the latest release on GitHub. Every
# installed copy then updates itself to it:  installer/release.sh [folder] [notes]
# Needs: gh, signed in, and main checked out as it is on GitHub.
set -e
cd "$(dirname "$0")/.."
out=${1:-target/installer}
repo=repos/19XZE4/WX-DynamicDesktop
version=$(sed -n 's/^version = //p' "$out/update.txt")
git fetch -q origin main
[ "$(git rev-parse HEAD)" = "$(git rev-parse origin/main)" ] || { echo "not on GitHub's main"; exit 1; }
[ "${version##*.}" = "$(git rev-list --count HEAD)" ] || { echo "$version is not a build of this commit"; exit 1; }
[ "$(sha256sum "$out/WX-DynamicDesktop-setup.exe" | cut -d' ' -f1)" = "$(sed -n 's/^sha256 = //p' "$out/update.txt")" ]
# A draft until both files are there, so that no app finds half a release.
id=$(gh api "$repo/releases" -f tag_name="v$version" -f target_commitish="$(git rev-parse HEAD)" \
    -f name="WX-DynamicDesktop $version" -f body="${2:-}" -F draft=true --jq .id)
for file in WX-DynamicDesktop-setup.exe update.txt; do
    gh api --method POST "https://uploads.github.com/$repo/releases/$id/assets?name=$file" \
        -H 'Content-Type: application/octet-stream' --input "$out/$file" --jq '"uploaded " + .name'
done
gh api --method PATCH "$repo/releases/$id" -F draft=false -f make_latest=true --jq .html_url
