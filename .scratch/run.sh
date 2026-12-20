#!/usr/bin/env bash
# #3212 against a real gitea: the old test and the new one thirty times each, in turn; then the rest of the clone tests,
# and the new test over a stop that leaves the folder. The forge is started and seeded here and goes with the runner.
set -uo pipefail
export CARGO_TERM_COLOR=never CARGO_INCREMENTAL=0 KNOBAS_LIVE_TARGET=local
unset RUSTUP_TOOLCHAIN
ulimit -n "$(ulimit -Hn)"
clean() { sed -E 's/[0-9a-f]{32,}/[hex]/g; s/([Tt]oken|password|PASSWORD)[=: ]+[^ ]+/\1 [redacted]/g'; }
BASE=972e98e76d6d2308678e75b5b0ae46e785ad5b64 # main, before the fix; the runner has one commit only
git fetch -q --depth 1 origin $BASE || exit 1
git show $BASE:crates/knobas-app/tests/clone_live.rs > crates/knobas-app/tests/clone_live_old.rs || exit 1
grep -q held_pack crates/knobas-app/tests/clone_live_old.rs && { echo "that is not the old test"; exit 1; }
# Both tests print each event, the stop and its answer with the time since the test began, and the old one waits for the
# clone's end also where it was too late, so that an answer before the end would show.
python3 -I - <<'PY' || exit 1
for f in ('clone_live','clone_live_old'):
    p=f'crates/knobas-app/tests/{f}.rs'; s=open(p).read()
    def sub(a,b):
        global s
        assert s.count(a)==1,(f,a,s.count(a)); s=s.replace(a,b)
    sub('#[derive(Default)]\nstruct Seen(','static T0: std::sync::LazyLock<std::time::Instant> = std::sync::LazyLock::new(std::time::Instant::now);\nfn at(what: &str) { eprintln!("T {:9.3} ms {what}", T0.elapsed().as_secs_f64() * 1e3); }\n\n#[derive(Default)]\nstruct Seen(')
    sub('        self.0.lock().unwrap().push(event);','        at(&format!("{:?}", event.state));\n        self.0.lock().unwrap().push(event);')
    sub('    let answer = stop(&pool, &clones, &id).await.unwrap();','    at("stop asked");\n    let answer = stop(&pool, &clones, &id).await.unwrap();\n    at(&format!("stop answered {answer:?}"));\n    let last = seen.end().await;\n    at(&format!("the end was {:?}", last.state));')
    open(p,'w').write(s)
PY
echo "== machine: $(nproc) cores, $(lscpu | sed -n 's/^Model name: *//p'), $(git --version)"
build() { cargo test --no-run -p knobas-app --test clone_live --test clone_live_old > /tmp/build.log 2>&1 || { echo "BUILD FAILED"; grep -A16 '^error' /tmp/build.log | head -200; exit 1; }; }
build
. testenv/live-lib.sh
# It may end this script itself, so what it says is shown as it comes.
live_session gitea gitea-live > >(clean) 2>&1 || exit 1
[ -n "${KNOBAS_GITEA_URL:-}" ] || { echo "no forge to ask"; exit 1; }
one() { cargo test -p knobas-app --test "$1" -- --ignored --nocapture --test-threads=1 --exact stopping_a_clone_leaves_nothing_behind > "/tmp/$1.log" 2>&1; }
old=0 new=0 red=0
times() { grep -aoE 'T +[0-9.]+ ms .*' "/tmp/$1.log" | clean | sed -E 's/path: "[^"]*", //' | tr -s ' ' | paste -sd'|' -; }
for n in $(seq 30); do
  if one clone_live_old; then r=ok; else r=RED; old=$((old + 1)); fi; echo "old $n $r: $(times clone_live_old)"
  if one clone_live; then r=ok; else r=RED; new=$((new + 1)); red=1; tail -25 /tmp/clone_live.log | clean | cut -c1-600; fi; echo "new $n $r: $(times clone_live)"
done
echo "== red of 30: the old test $old, the new test $new"
grep -o 'stopping after: .*' /tmp/clone_live.log | clean | cut -c1-600
cargo test -p knobas-app --test clone_live -- --ignored --test-threads=1 > /tmp/all.log 2>&1 || { red=1; tail -60 /tmp/all.log | clean; }
echo "== all clone tests"; grep '^test ' /tmp/all.log
python3 -I - <<'PY' || exit 1
p='crates/knobas-app/src/checkout/clone.rs'; s=open(p).read()
a='''            let removed = remove(&target).await;
            clones.release(&repo_id, run_id);
            send(CloneState::Stopped { removed });'''
assert s.count(a)==1
open(p,'w').write(s.replace(a,a.replace('remove(&target).await','true')))
PY
echo "== a stop that leaves the folder and says it is gone"; build
if one clone_live; then echo SURVIVED; red=1; else grep -E 'panicked|^test .*FAILED' /tmp/clone_live.log | clean | cut -c1-300; fi
git checkout -q -- crates
# The recipe, with a cargo that only says what it was asked and fails twice: all eight suites must be asked for.
mkdir -p /tmp/fake; printf '#!/bin/sh\necho "ASKED $*"\ncase "$*" in *"--test live_gitea "*|*clone_live*) exit 101;; esac\n' > /tmp/fake/cargo; chmod +x /tmp/fake/cargo
echo "== the recipe with two red suites"
PATH="/tmp/fake:$PATH" just gitea-live > /tmp/recipe.log 2>&1; code=$?
grep -aE '^ASKED|^gitea-live: red|^  cargo test' /tmp/recipe.log | cut -c1-200; echo "the recipe: exit $code"
[ $code -ne 0 ] && [ "$(grep -c '^ASKED' /tmp/recipe.log)" = 8 ] && [ "$(grep -c '^  cargo test' /tmp/recipe.log)" = 2 ] || { echo "THE RECIPE DID NOT RUN ON"; tail -30 /tmp/recipe.log | clean; red=1; }
exit $red
