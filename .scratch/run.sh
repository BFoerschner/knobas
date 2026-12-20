#!/usr/bin/env bash
# #2954: the host's tests whole, then the mutants of what a test process remembers. Builds first, and stops there if red.
set -uo pipefail
export CARGO_TERM_COLOR=never CARGO_INCREMENTAL=0
unset RUSTUP_TOOLCHAIN
ulimit -n "$(ulimit -Hn)"
just wasm-fixture > /tmp/fixture.log 2>&1 & fixture=$!
cargo test --no-run -p knobas-wasm-host > /tmp/build.log 2>&1 || { echo "BUILD FAILED"; grep -A16 -E '^(error|warning: unused)' /tmp/build.log | head -300; exit 1; }
wait $fixture || { echo "FIXTURE FAILED"; cat /tmp/fixture.log; exit 1; }
cargo test --no-fail-fast -p knobas-wasm-host > /tmp/t.log 2>&1; code=$?
grep -E '^test result|FAILED' /tmp/t.log; echo "tests exit $code"
[ $code -eq 0 ] || { grep -A40 '^---- ' /tmp/t.log | head -300; exit 1; }
M=crates/knobas-wasm-host/src/compiled_once.rs; red=0
mutant() { # <name> <from> <to>
  echo "== $1"
  python3 -I -c 'import sys
p,a,b=sys.argv[1:]; s=open(p).read()
if s.count(a)!=1: sys.exit(f"NOT APPLIED: {s.count(a)} of {a!r}")
open(p,"w").write(s.replace(a,b))' "$M" "$2" "$3" || { red=1; return; }
  git diff -U0 -- "$M" | grep '^[-+][^-+]'
  if cargo test --no-fail-fast -p knobas-wasm-host --test it -- compiled_once > /tmp/m.log 2>&1; then echo "SURVIVED"; red=1
  elif grep -qE '^error(\[|: could not compile)' /tmp/m.log; then echo "DID NOT COMPILE"; grep -A8 '^error' /tmp/m.log | head -30; red=1
  else grep -E '^test .* FAILED$' /tmp/m.log | sed 's/^/   killed by /'; fi
  git checkout -q -- "$M"
}
mutant "every artifact is the same one" 'let artifact = artifact(digest);' 'let artifact = artifact(&digest[..0]);'
mutant "nothing is remembered" 'artifact.component = Some(component.clone());' 'let _ = &component;'
mutant "two that ask at once compile twice" '    artifact.compiles += 1;
    let component = compile()?;' '    artifact.compiles += 1;
    drop(artifact);
    let component = compile()?;
    let again = self::artifact(digest);
    let mut artifact = locked(&again);'
mutant "a failed compile is not tried again" '    artifact.compiles += 1;
' '    if artifact.compiles > 0 {
        return Err(wasmtime::Error::msg("failed before"));
    }
    artifact.compiles += 1;
'
exit $red
