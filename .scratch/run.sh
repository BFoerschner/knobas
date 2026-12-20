#!/usr/bin/env bash
set -uo pipefail
echo "== commit"; git --no-pager log -1 --format='%H %P %s'
export CARGO_TERM_COLOR=never
just clippy > /tmp/c.log 2>&1; code=$?
grep -vE '^ *(Compiling|Checking|Downloading|Downloaded) ' /tmp/c.log | tail -60; echo "== exit $code"; exit $code
