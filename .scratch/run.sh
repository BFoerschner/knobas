#!/usr/bin/env bash
# #3232: the cheap checks side by side, then the front with one mutant, clippy and the generated types.
set -uo pipefail
export CARGO_TERM_COLOR=never CARGO_INCREMENTAL=0
unset RUSTUP_TOOLCHAIN
git fetch -q --unshallow origin || true
git fetch -q --tags origin
red=0
part() { # <name> <command...>: its output kept, shown whole if it fails
  local name=$1 t=$SECONDS c; shift
  "$@" > "/tmp/$name.log" 2>&1; c=$?
  echo "== $name: exit $c, $((SECONDS - t)) s"
  if [ $c -ne 0 ]; then cat "/tmp/$name.log"; else tail -2 "/tmp/$name.log"; fi
  return $c
}
pids=
part gates python3 -I scripts/interface-gates.py v3.4.0-rc19 HEAD & pids="$pids $!"
part fmt cargo fmt --all --check & pids="$pids $!"
part docs just docs-check & pids="$pids $!"
part shell just shell & pids="$pids $!"
for p in $pids; do wait "$p" || red=1; done
[ $red -eq 0 ] || exit 1
part front just check-front 6f0c053ceecab42a000d92e19cbd38b99d27a274 || red=1
T=app/src/lib/tf/settings/settings.ts
sed -i 's/if (hold?.no_position) {/if (false) {/' $T; git diff -U0 -- $T | grep '^[-+][^-+]'
if (cd app && npx vitest run src/lib/tf/settings/TfSettings.test.svelte.ts) > /tmp/v.log 2>&1; then echo "SURVIVED: the page keeps the old words"; red=1; else grep -aE 'FAIL|Tests ' /tmp/v.log | sort -u | head -5; fi
git checkout -q -- $T
part clippy just clippy || exit 1
part types cargo test -p knobas-app --lib ipc_mirror || red=1
git diff --exit-code -- app/src/lib/ipc/generated || { echo "THE GENERATED TYPES ARE STALE"; red=1; }
exit $red
