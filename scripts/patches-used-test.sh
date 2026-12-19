#!/usr/bin/env bash
# `scripts/patches-used.py`'s own test (#3122), run by `just witness-unit`.
# Small repositories of their own, so it runs no cargo: a patch that is built
# passes; one whose version the lockfile doesn't want, one beside a downloaded
# copy of the same or another version, one the lockfile lacks, one from git and
# no patch at all fail.
set -uo pipefail # no -e: a failed check is counted, and the run goes on
here=$(cd "$(dirname "$0")" && pwd)
scratch=$(mktemp -d "${TMPDIR:-/tmp}/knobas-patches-used.XXXXXX")
trap 'rm -rf "$scratch"' EXIT
fails=0
registry='source = "registry+https://github.com/rust-lang/crates.io-index"'
mkdir -p "$scratch/vendor/dep"
printf '[package]\nname = "dep"\nversion = "1.0.1"\n\n[dependencies.other]\nversion = "9.9.9"\n' > "$scratch/vendor/dep/Cargo.toml"

# check <name> <expected exit> <expected words> <patch section> <lock packages>
check() {
    local out status
    printf '[workspace]\nmembers = []\n\n%b' "$4" > "$scratch/Cargo.toml"
    printf 'version = 4\n\n%b' "$5" > "$scratch/Cargo.lock"
    out=$(python3 -I "$here/patches-used.py" "$scratch" 2>&1)
    status=$?
    if [ "$status" = "$2" ] && [[ $out == *"$3"* ]]; then
        echo "ok: $1"
    else
        echo "FAIL: $1: exit $status, '$out'" >&2
        fails=$((fails + 1))
    fi
}
patch='[patch.crates-io]\ndep = { path = "vendor/dep" }\n'
other='[[package]]\nname = "other"\nversion = "1.0.1"\n'"$registry"'\n\n'

check "a patch that is built" 0 "ok, dep" "$patch" "$other"'[[package]]\nname = "dep"\nversion = "1.0.1"\ndependencies = [\n "other",\n]\n'
check "the lockfile holds the older version" 1 "holds 1.0.0 from registry" "$patch" \
    '[[package]]\nname = "dep"\nversion = "1.0.0"\n'"$registry"'\n\n[[patch.unused]]\nname = "dep"\nversion = "1.0.1"\n'
check "the same version, downloaded" 1 "holds 1.0.1 from registry" "$patch" '[[package]]\nname = "dep"\nversion = "1.0.1"\n'"$registry"'\n'
check "the lockfile lacks the crate" 1 "holds none" "$patch" "$other"
check "no patch left" 1 "patches no crate" "" "$other"
good='[[package]]\nname = "dep"\nversion = "1.0.1"\n\n'
check "a patch in a table of its own" 0 "ok, dep" '[patch.crates-io.dep]\npath = "vendor/dep"\n' "$good"
check "a patch under another name" 0 "ok, dep" '[patch.crates-io]\nours = { path = "vendor/dep", package = "dep" }\n' "$good"
check "a patch from git beside a built one" 1 "gone names no folder" "$patch"'gone = { git = "https://example.com/gone" }\n' "$good"
check "a second, downloaded version beside the built one" 1 "holds 1.0.1 from a folder and 2.0.0 from registry" "$patch" \
    "$good"'[[package]]\nname = "dep"\nversion = "2.0.0"\n'"$registry"'\n'

# This repository's own files.
if python3 -I "$here/patches-used.py"; then echo "ok: this repository"; else
    echo "FAIL: this repository" >&2
    fails=$((fails + 1))
fi
if [ "$fails" -gt 0 ]; then
    echo "patches-used-test: $fails failed" >&2
    exit 1
fi
echo "patches-used-test: ok"
