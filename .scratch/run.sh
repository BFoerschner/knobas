#!/usr/bin/env bash
# #3208: five mutants, three times each; the first is the code before the fix.
set -uo pipefail
echo "== commit"; git --no-pager log -1 --format="%H %P %s"
export CARGO_TERM_COLOR=never
build() { cargo test -p knobas-sync --test it --no-run > /tmp/build.log 2>&1 || { echo "== DOES NOT BUILD"; grep -vE "^ *(Compiling|Downloading|Downloaded) " /tmp/build.log | head -100; return 1; }; }
its() { cargo test -p knobas-sync --test it -- brought_in sweep > /tmp/o.log 2>&1; }
bad=0
cat > /tmp/mut.py <<'PY'
import sys
P="crates/knobas-sync/src/brought_in.rs"
OLD="""                            and (b.entity_id = $4
                                 or not exists (
                                    select 1 from knobas.entity e
                                     where e.id = b.entity_id and e.deleted_at is null))))
"""
M={
 "as-before-the-fix":[(OLD,"                            and ($4::text is null or true)))\n")],
 "whatever-was-read-goes-after-the-week":[("                            and (b.entity_id = $4\n","                            and ((b.entity_id = any($5) or b.entity_id = $4)\n"),("    .bind(&of.failed)\n","    .bind(&of.failed)\n    .bind(&of.read)\n")],
 "a-failed-read-never-ends-it":[("b.entity_id = $4\n","(b.entity_id = $4 and false)\n")],
 "a-tombstone-is-kept-for-good":[("or not exists (\n","or false and not exists (\n")],
 "a-failed-read-ends-it-at-once":[("e.deleted_at is null))))\n","e.deleted_at is null)))\n                        or ($3 and b.entity_id = $4))\n")],
}
if sys.argv[1]=="list": print("\n".join(M)); sys.exit()
for a,b in M[sys.argv[1]]:
    s=open(P).read()
    if s.count(a)!=1: sys.exit(f"NOT APPLIED: {s.count(a)} places")
    open(P,"w").write(s.replace(a,b))
PY
build || exit 1; its || { echo "== RED BEFORE ANY MUTANT"; sed -n '/^failures:$/,$p' /tmp/o.log; exit 1; }
for m in $(python3 /tmp/mut.py list); do
  echo "== mutant $m"; python3 /tmp/mut.py "$m" || { bad=1; continue; }
  git --no-pager diff -U0 crates/knobas-sync/src | grep -E '^[-+] '; red=0
  if build; then for n in 1 2 3; do its; grep -q '^test result: FAILED' /tmp/o.log && red=$((red+1)); echo "time $n: by$(sed -n 's/^test \(.*\) \.\.\. FAILED$/ \1/p' /tmp/o.log | tr -d '\n')"; grep -m1 -E 'syntax error|could not determine' /tmp/o.log; done; fi
  [ $red = 3 ] && echo "-- killed 3 of 3" || { echo "-- ONLY $red OF 3"; bad=1; }
  git checkout -q -- crates/knobas-sync/src
done
echo "== bad $bad"; exit $bad
