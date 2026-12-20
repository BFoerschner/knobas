#!/usr/bin/env bash
# kuma-live on a GitHub runner: the product runs in the runner's own Docker, seeded from nothing, and is gone with the runner.
# The seed's accounts and tokens are the throwaway ones testenv/README.md names; no secret of the repository is used.
set -uo pipefail
mkdir -p .scratch/out; export TMPDIR=/tmp
echo "code under test: the parent of $(git rev-parse HEAD)"
docker version --format 'docker {{.Server.Version}}'; docker compose version
red=0; ran=0
part() {
  local name=$1; shift
  echo "== $name $(date -u +%T)"
  "$@" > ".scratch/out/part$ran.log" 2>&1; local code=$?
  # Docker Hub failing while an image is pulled is not a result (2026-12-20, 502): once more, and only where no test had started.
  if [ "$code" != 0 ] && grep -qE 'registry-1\.docker\.io|failed to copy: httpReadSeeker|toomanyrequests' ".scratch/out/part$ran.log" && ! grep -qE '^running [0-9]+ test' ".scratch/out/part$ran.log"; then
    echo "-- the image registry failed, trying once more"; sleep 30
    "$@" > ".scratch/out/part$ran.log" 2>&1; code=$?
  fi
  ran=$((ran+1))
  # no token in the public log: the seed prints its variables
  grep -vE 'TOKEN|PASSWORD|API_KEY|KEY=|uk[0-9]+_' ".scratch/out/part$((ran-1)).log" | grep -E '^test |^test result|panicked|left:|right:|^error|^live:|^seed|FAILED|refused|not found' | cut -c1-260 | tail -150
  if [ "$code" != 0 ]; then echo "-- the last lines"; grep -vE 'TOKEN|PASSWORD|API_KEY|KEY=|uk[0-9]+_' ".scratch/out/part$((ran-1)).log" | tail -40 | cut -c1-260; fi
  echo "exit $code"; [ "$code" = 0 ] || red=1
}
part "wasm-fixture" just wasm-fixture
part "kuma-live" just kuma-live
passed=$(sed -n 's/^test result: [a-zA-Z]*\. \([0-9]*\) passed.*/\1/p' .scratch/out/part1.log | awk '{n+=$1} END {print n+0}')
echo "== $ran of 2 parts ran, $passed live tests passed, red=$red"
[ "$passed" -gt 0 ] || { echo "NO LIVE TEST RAN"; red=1; }
# what is uploaded is public too
sed -i -E '/TOKEN|PASSWORD|API_KEY|KEY=|uk[0-9]+_/d' .scratch/out/*.log
exit $red
