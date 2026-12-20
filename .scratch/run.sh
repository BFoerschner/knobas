#!/usr/bin/env bash
# #3208: clippy, the docs check and rustfmt.
set -uo pipefail
echo "== commit"; git --no-pager log -1 --format='%H %P %s'; export CARGO_TERM_COLOR=never; bad=0
for r in docs-check clippy; do just $r > /tmp/$r.log 2>&1; code=$?; echo "== just $r: exit $code"; [ $code = 0 ] || { bad=1; grep -vE '^ *(Compiling|Checking|Downloading|Downloaded) ' /tmp/$r.log | tail -60 | cut -c1-200; }; done
cargo fmt --check && echo "== fmt: exit 0" || bad=1
echo "== bad $bad"; exit $bad
