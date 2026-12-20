#!/usr/bin/env bash
# #3245: the queue's tests, those of the passes that use it, and three mutants, the first of them the code before the fix.
set -uo pipefail
echo "== commit"; git --no-pager log -1 --format='%H %P %s'
export CARGO_TERM_COLOR=never
cat > /tmp/mut.py <<'PY'
import sys
P="crates/knobas-sync/src/passes.rs"
CALL="""                if let Err(error) = tokio::spawn(async move { pass().await }).await {
                    tracing::error!(%error, "a background pass over the mirror broke down");
                }
"""
M={
 "as-before-the-fix":[(CALL,"                pass().await;\n")],
 "what-was-owed-goes-with-the-panic":[(CALL,CALL.replace("                }\n","                    this.lock().owed = false;\n                }\n"))],
 "nobody-waits-for-the-pass":[(CALL,"                drop(tokio::spawn(async move { pass().await }));\n")],
}
if sys.argv[1]=="list": print("\n".join(M)); sys.exit()
for a,b in M[sys.argv[1]]:
    s=open(P).read()
    if s.count(a)!=1: sys.exit(f"NOT APPLIED: {s.count(a)} places")
    open(P,"w").write(s.replace(a,b))
PY
bad=0
build() { cargo test -p knobas-sync "$@" --no-run > /tmp/build.log 2>&1 || { echo "== DOES NOT BUILD"; grep -vE '^ *(Compiling|Downloading|Downloaded) ' /tmp/build.log | head -100; return 1; }; }
build --lib --test it || exit 1
for n in 1 2 3; do cargo test -p knobas-sync --lib -- passes:: > /tmp/o.log 2>&1 || bad=1; echo "== queue, time $n"; grep -E '^test ' /tmp/o.log; done
cargo test -p knobas-sync --test it -- analyze marked_pages expired_rows > /tmp/o.log 2>&1 || bad=1
echo "== the passes that use it"; grep -E '^test .* FAILED|^test result' /tmp/o.log; sed -n '/^failures:$/,$p' /tmp/o.log
for m in $(python3 /tmp/mut.py list); do
  echo "== mutant $m"; python3 /tmp/mut.py "$m" || { bad=1; continue; }
  git --no-pager diff -U0 crates/knobas-sync/src | grep -E '^[-+] '; red=0
  if build --lib; then for n in 1 2 3; do cargo test -p knobas-sync --lib -- passes:: > /tmp/o.log 2>&1; grep -q '^test result: FAILED' /tmp/o.log && red=$((red+1)); echo "time $n: by$(sed -n 's/^test \(.*\) \.\.\. FAILED$/ \1/p' /tmp/o.log | tr -d '\n')"; done; fi
  [ $red = 3 ] && echo "-- killed 3 of 3" || { echo "-- ONLY $red OF 3"; bad=1; }
  git checkout -q -- crates/knobas-sync/src
done
echo "== bad $bad"; exit $bad
