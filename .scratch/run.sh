#!/usr/bin/env bash
# #3216: the clones' tests three times.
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
sed -i '/^        clones\.lock()\.clear();$/d' crates/knobas-app/src/checkout/clone.rs; git --no-pager diff -U0 crates/knobas-app/src | grep -E '^[-+] '
git diff --quiet -- crates/knobas-app/src && { echo "-- NOT APPLIED"; bad=1; }
build || bad=1; its clone_ipc; echo "== the list is not cleared, one red expected"; grep -E '^test .* FAILED|^test result' /tmp/o.log
[ "$(grep '^test .* FAILED$' /tmp/o.log)" = "test clone_ipc::a_second_quit_waits_for_nobody ... FAILED" ] || { echo "-- not the one expected"; bad=1; }
echo "== bad $bad"; exit $bad
