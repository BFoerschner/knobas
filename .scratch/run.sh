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
build source cargo test -p knobas-source --locked
build jira cargo test -p knobas-source-jira --locked
build confluence cargo test -p knobas-source-confluence --locked
build sdk cargo test -p knobas-adapter-sdk --locked
part source cargo test -p knobas-source --locked --no-fail-fast
part jira cargo test -p knobas-source-jira --locked --no-fail-fast
part confluence cargo test -p knobas-source-confluence --locked --no-fail-fast
part sdk cargo test -p knobas-adapter-sdk --locked --no-fail-fast
echo "== done, red=$red"; exit $red
