#!/usr/bin/env bash
# #3216: on macOS: the tests three times, and the code before the fix.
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
its clone_ipc || { echo "== RED BEFORE ANY MUTANT"; said; exit 1; }; echo "== green before any mutant: $(grep '^test result' /tmp/o.log)"
ONLY='as-before-the-fix'
mutants <<'PY'
import sys
P="crates/knobas-app/src/checkout/clone.rs"
WAIT="            helpers_end(stderr.take(), patience).await;\n"
KILL="            let _ = child.kill().await;\n"
M={
 "the-quit-asks-only-who-was-not-stopped":[("    for sender in senders {\n        // Its answer","    if senders.is_empty() {\n        return;\n    }\n    for sender in senders {\n        // Its answer")],
 "as-before-the-fix":[(WAIT,"            let _ = patience;\n            drop(stderr.take());\n")],
 "the-wait-has-no-end":[("timeout(patience, ended)","timeout(patience * 1_000, ended)")],
 "the-pipe-stays-open":[("    let _ = tokio::time::timeout(patience, ended).await;\n","    let _ = tokio::time::timeout(patience, ended).await;\n    std::mem::forget(stderr);\n")],
 "gits-group-is-killed":[("    let mut command = tokio::process::Command::from(knobas_db::console::command(git));\n","    let mut built = knobas_db::console::command(git);\n    std::os::unix::process::CommandExt::process_group(&mut built, 0);\n    let mut command = tokio::process::Command::from(built);\n"),(KILL,"            crate::renderers::stop(&mut child).await;\n")],
 "a-failed-clone-asks-for-gits-exit-first":[("            let n = stderr.read(&mut buf).await.unwrap_or(0);\n","            let n = tokio::select! { biased; _ = child.wait() => 0, n = stderr.read(&mut buf) => n.unwrap_or(0) };\n")],
 "the-folder-gets-one-try":[("    for _ in 0..50 {\n        let _ = tokio::fs::remove_dir_all(target).await;","    for _ in 0..1 {\n        let _ = tokio::fs::remove_dir_all(target).await;")],
}
if sys.argv[1]=="list": print("\n".join(M)); sys.exit()
for a,b in M[sys.argv[1]]:
    s=open(P).read()
    if s.count(a)!=1: sys.exit(f"NOT APPLIED: {s.count(a)} places")
    open(P,"w").write(s.replace(a,b))
PY
echo "== bad $bad"; exit $bad
