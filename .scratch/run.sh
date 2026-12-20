#!/usr/bin/env bash
set -o pipefail
echo "== commit"; git --no-pager log -1 --format='%H %P %s'
echo "== the new tests"
cargo test -p knobas-sync --test it -- marked_pages expired_rows 2>&1 | grep -vE '^ *(Compiling|Downloading|Downloaded) ' | tail -90; echo "== exit $?"
echo "== clippy"
just clippy 2>&1 | grep -vE '^ *(Compiling|Checking|Downloading|Downloaded) ' | tail -60; echo "== exit $?"
echo "== the crate's tests"
cargo test -p knobas-sync 2>&1 | grep -vE '^ *(Compiling|Downloading|Downloaded) |^test .* ok$' | tail -80; echo "== exit $?"
echo "== done"
