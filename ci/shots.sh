#!/bin/sh
# Saves the pictures from a finished job's log: ci/shots.sh <job id> [folder]
# Job ids: gh api repos/19XZE4/WX-DynamicDesktop/actions/runs/<run id>/jobs
set -e
out=${2:-shots}
mkdir -p "$out"
gh api "repos/19XZE4/WX-DynamicDesktop/actions/jobs/$1/logs" |
    sed -n 's/^.* SHOT \([^ ]*\) \([^ ]*\)$/\1 \2/p' | tr -d '\r' |
    while read -r name data; do
        printf %s "$data" | base64 -d >"$out/$name.jpg"
        echo "$out/$name.jpg"
    done
