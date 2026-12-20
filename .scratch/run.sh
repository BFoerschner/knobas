#!/usr/bin/env bash
# usage: PARTS is replaced per run; each part builds first, whole error on failure
set -uo pipefail
export CARGO_TERM_COLOR=never
red=0; mkdir -p .scratch/out
build() { local name=$1; shift
  echo "== build $name"; if ! "$@" --no-run > ".scratch/out/$name-build.log" 2>&1; then cat ".scratch/out/$name-build.log" | grep -vE '^ +(Compiling|Downloaded|Downloading)' | tail -150; echo "BUILD FAILED $name"; exit 1; fi; }
part() { local name=$1; shift
  echo "== $name"; "$@" > ".scratch/out/$name.log" 2>&1; local code=$?
  grep -E '^(error|warning: unused)|test result|panicked|FAILED|^test .*(FAILED|failed)' ".scratch/out/$name.log" | cut -c1-300 | head -60
  if [ "$code" != 0 ]; then sed -n '/^failures:/,$p' ".scratch/out/$name.log" | head -250; red=1; fi; echo "exit $code"; }
build sync cargo test -p knobas-sync --locked
part sync cargo test -p knobas-sync --locked --no-fail-fast
mkdir -p app/dist; [ -e app/dist/index.html ] || echo "<!doctype html>" > app/dist/index.html
build mirror cargo test -p knobas-app --lib --locked
part mirror cargo test -p knobas-app --lib --locked ipc_mirror
part generated git diff --exit-code -- app/src/lib/ipc/generated
echo "== done, red=$red"; exit $red
