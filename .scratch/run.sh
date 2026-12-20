#!/usr/bin/env bash
# #3216: on macOS: the tests three times, and the mutant only macOS can tell, where a group of ended processes answers EPERM.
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
ONLY='any-error-says-nobody-is-left as-before-the-fix'
mutants <<'PY'
import sys
P="crates/knobas-app/src/checkout/clone.rs"
STOP="            crate::renderers::stop(&mut child).await;\n"
LEFT="    #[cfg(unix)]\n    crate::renderers::kill_left(pid).await;\n"
WAIT="timeout(GROUP_PATIENCE, group_ended(git))"
M={
 "as-before-the-fix":[(STOP,"            let _ = child.kill().await;\n"),(LEFT,""),("#[cfg(unix)]\nasync fn remove(","#[cfg(any())]\nasync fn remove("),("#[cfg(windows)]\nasync fn remove(","#[cfg(unix)]\nasync fn remove(")],
 "the-stop-ends-git-alone":[(STOP,"            let _ = child.kill().await;\n")],
 "a-failed-clone-leaves-them":[(LEFT,"")],
 "nobody-waits":[(WAIT,"timeout(GROUP_PATIENCE, async { let _ = group_ended(None).await; let _ = git; })")],
 "the-wait-has-no-end":[("const GROUP_PATIENCE: Duration = Duration::from_secs(5);","const GROUP_PATIENCE: Duration = Duration::from_secs(5_000);")],
 "a-finished-clone-ends-them-too":[("    if success {\n","    if success {\n        crate::renderers::kill_left(pid).await;\n")],
 "git-has-no-group-of-its-own":[("    std::os::unix::process::CommandExt::process_group(&mut built, 0);\n","    let _ = &mut built;\n")],
 "any-error-says-nobody-is-left":[("test_kill_process_group(group) != Err(rustix::io::Errno::SRCH)","test_kill_process_group(group).is_ok()")],
}
if sys.argv[1]=="list": print("\n".join(M)); sys.exit()
for a,b in M[sys.argv[1]]:
    s=open(P).read()
    if s.count(a)!=1: sys.exit(f"NOT APPLIED: {s.count(a)} places")
    open(P,"w").write(s.replace(a,b))
PY
echo "== bad $bad"; exit $bad
