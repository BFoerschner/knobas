#!/usr/bin/env bash
# Does round 4's Rust compile together, and do the quick clash finders pass? Not a gate.
set -uo pipefail
red=0; mkdir -p .scratch/out
part() {
  local name=$1; shift
  echo "== $name"
  "$@" > ".scratch/out/$name.log" 2>&1; local code=$?
  grep -E '^(error|warning: unused)|test result|panicked|FAILED' ".scratch/out/$name.log" | cut -c1-220 | head -40
  echo "exit $code"; [ "$code" = 0 ] || red=1
}
part clippy just clippy
part clippy-libs just clippy-libs
part mirror cargo test -p knobas-app --lib commands::
part transport cargo test -p knobas-http --test transport
echo "== done, red=$red"; exit $red
