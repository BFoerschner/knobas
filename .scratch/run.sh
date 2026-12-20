#!/usr/bin/env bash
# #3214: the front check against round 27: svelte-check, the tests the change reaches, the guards, the build. Then the store's tests on round 27's product, where five have to be red.
set -uo pipefail
echo "== commit"; git --no-pager log -1 --format='%H %P %s'
B=91adbf9642dba6754e506d17fc6b41b8f0192200; export NO_COLOR=1
git cat-file -e $B 2>/dev/null || git fetch -q --depth=50 origin $B; git merge-base $B HEAD || git fetch -q --unshallow origin
just check-front $B > /tmp/f.log 2>&1; code=$?
echo "== check-front: exit $code"; grep -E 'svelte-check found|front-changed:|Test Files|^ +Tests|FAIL|rror:|check-front: ok|built in' /tmp/f.log | cut -c1-220 | tail -60; [ $code = 0 ] || tail -80 /tmp/f.log
git checkout -q $B -- app/src/lib/tf/openin/clones.svelte.ts
npm --prefix app test -- src/lib/tf/openin/clones.test.svelte.ts > /tmp/r.log 2>&1
echo "== on round 27's store"; grep -E '^ +×|^ +Tests ' /tmp/r.log; grep -qE 'Tests +5 failed \| 1 passed' /tmp/r.log || { echo "-- not the five expected"; code=1; }
echo "== exit $code"; exit $code
