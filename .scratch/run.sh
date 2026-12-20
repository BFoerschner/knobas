#!/usr/bin/env bash
# #3192: the docs check and the shell check on the new head, whose change is docs and one comment.
set -uo pipefail
echo "== commit"; git --no-pager log -1 --format='%H %P %s'; bad=0
for r in docs-check shell; do just $r > /tmp/$r.log 2>&1; code=$?; echo "== just $r: exit $code"; tail -15 /tmp/$r.log | cut -c1-200; [ $code = 0 ] || bad=1; done
cargo fmt --check && echo "== fmt: exit 0" || bad=1
exit $bad
