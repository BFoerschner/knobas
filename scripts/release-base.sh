#!/usr/bin/env bash
# The release the frozen files of a revision are compared with: prints its tag.
# Light CI's freeze checks and `just interface-gates` both ask here (#2968).
#
# A pre-release tag is not on the branch: it is one commit off it that writes
# the version into the manifests (`v3.2.9-ux28` is `053ce699` plus that
# commit), so "the newest tag reachable from HEAD" would be the last full
# release and miss every pre-release since. Instead: the newest `v*` tag whose
# migrations and WIT worlds came from the revision's own history, that is, are
# the same at the tag as at its merge base with the revision.
#
# It needs the tags and the history: `git fetch --tags` first in a checkout
# that may lack the newest release.
#
# Usage: scripts/release-base.sh [REV]   (default HEAD)
set -euo pipefail
rev=${1:-HEAD}
top=$(git rev-parse --show-toplevel)
git -C "$top" rev-parse --verify --quiet "$rev^{commit}" > /dev/null || { echo "release-base: no such revision: $rev" >&2; exit 1; }
frozen=(crates/knobas-db/migrations crates/knobas-db/migrations.sha384
        ':(glob)crates/knobas-adapter-sdk/wit-*/**' crates/knobas-wasm-host/wit)
for t in $(git -C "$top" tag -l 'v*' --sort=-creatordate); do
    mb=$(git -C "$top" merge-base "$t" "$rev") || continue
    if git -C "$top" diff --quiet "$mb" "$t" -- "${frozen[@]}"; then
        echo "$t"
        exit 0
    fi
done
echo "release-base: no v* tag's migrations and WIT worlds are in the history of $rev; nothing to compare the frozen files with" >&2
exit 1
