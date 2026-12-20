#!/usr/bin/env bash
# #3191: six mutants, each against the tests of the pass, three times.
set -uo pipefail
echo "== commit"; git --no-pager log -1 --format='%H %P %s'
export CARGO_TERM_COLOR=never
build() { cargo test -p knobas-sync --test it --no-run > /tmp/build.log 2>&1 || { echo "== DOES NOT BUILD"; grep -vE '^ *(Compiling|Downloading|Downloaded) ' /tmp/build.log; return 1; }; }
build || exit 1
cat > /tmp/mut.py <<'PY'
E="crates/knobas-sync/src/expired_rows.rs"
M={
 "it-is-not-made-again":[("            left = AGAIN_AT_MOST;","            left = 0;")],
 "it-is-made-again-for-ever":[("self.again.swap(0, Ordering::AcqRel).saturating_sub(1);","self.again.swap(0, Ordering::AcqRel);")],
 "made-again-it-starts-the-count-again":[("        if asked {\n            self.fruitless.store(0, Ordering::Relaxed);\n","        if asked || again {\n            self.fruitless.store(0, Ordering::Relaxed);\n        }\n        if asked {\n")],
 "broken-off-behind-a-vacuum-it-is-through":[("Err(error) if deletes != DeletesVacuum::NotDue => (None, Err(error)),","Err(_) if deletes != DeletesVacuum::NotDue => (None, Ok(())),")],
 "a-tick-does-not-ask-for-it":[("            || self.inner.again.load(Ordering::Acquire) > 0\n","")],
 "the-tick-asks-while-it-is-under-way":[("            left = AGAIN_AT_MOST;\n","            left = AGAIN_AT_MOST;\n            self.again.store(left, Ordering::Release);\n"),("        if broke_off && (asked || again) {\n            self.again.store(left, Ordering::Release);","        self.again.store(0, Ordering::Release);\n        if broke_off && (asked || again) {\n            self.again.store(left, Ordering::Release);")],
}
import sys
if sys.argv[1]=="list": print("\n".join(M)); sys.exit()
for a,b in M[sys.argv[1]]:
    s=open(E).read()
    if s.count(a)!=1: sys.exit(f"NOT APPLIED: {s.count(a)} places")
    open(E,"w").write(s.replace(a,b))
PY
its() { cargo test -p knobas-sync --test it -- marked_pages expired_rows > /tmp/o.log 2>&1; }
its || { echo "== RED BEFORE ANY MUTANT"; sed -n '/^failures:$/,$p' /tmp/o.log; exit 1; }; grep '^test result' /tmp/o.log
bad=0
for m in $(python3 /tmp/mut.py list); do
  echo "== mutant $m"; python3 /tmp/mut.py "$m" || { bad=1; continue; }
  git --no-pager diff -U0 crates/knobas-sync/src | grep -E '^[-+] '; red=0
  if build; then for n in 1 2 3; do its; grep -q '^test result: FAILED' /tmp/o.log && red=$((red+1)); echo "time $n: by$(sed -n 's/^test \(.*\) \.\.\. FAILED$/ \1/p' /tmp/o.log | tr -d '\n')"; done; fi
  [ $red = 3 ] && echo "-- killed 3 of 3" || { echo "-- ONLY $red OF 3"; bad=1; }
  git checkout -q -- crates/knobas-sync/src
done
echo "== bad $bad"; exit $bad
