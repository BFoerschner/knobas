#!/usr/bin/env bash
# #3216: the clones' tests three times, and those of the code that shares kill_left.
set -uo pipefail
echo "== commit"; git --no-pager log -1 --format="%H %P %s"
export CARGO_TERM_COLOR=never
build() { cargo test -p knobas-app --test it --no-run > /tmp/build.log 2>&1 || { echo "== DOES NOT BUILD"; grep -vE "^ *(Compiling|Downloading|Downloaded) " /tmp/build.log | tail -100; return 1; }; }
its() { cargo test -p knobas-app --test it -- "$@" > /tmp/o.log 2>&1; }
said() { grep -E '^test .* FAILED|^test result' /tmp/o.log; sed -n '/^failures:$/,$p' /tmp/o.log | head -80; }
mutants() { cat > /tmp/mut.py; for m in $ONLY; do
  echo "== mutant $m"; python3 /tmp/mut.py "$m" || { bad=1; continue; }
  git --no-pager diff -U0 crates/knobas-app/src | grep -E '^[-+] '; red=0
  if build; then for n in 1 2 3; do its clone_ipc; grep -q '^test result: FAILED' /tmp/o.log && red=$((red+1)); echo "time $n: by$(sed -n 's/^test \(.*\) \.\.\. FAILED$/ \1/p' /tmp/o.log | tr -d '\n')"; done; fi
  [ $red = 3 ] && echo "-- killed 3 of 3" || { echo "-- ONLY $red OF 3"; bad=1; }
  git checkout -q -- crates/knobas-app/src; done; }
bad=0
build || exit 1
for n in 1 2 3; do its clone_ipc || bad=1; echo "== the clones, time $n"; said; done
its folder_render renderers || bad=1; echo "== who else uses kill_left"; said
echo "== bad $bad"; exit $bad
