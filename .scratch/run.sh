#!/usr/bin/env bash
# #3216: on main, with a real git: what does a clone that worked do while a program git's helper left behind holds git's stderr?
set -uo pipefail
echo "== commit"; git --no-pager log -1 --format='%H %P %s'; export CARGO_TERM_COLOR=never
cat >> crates/knobas-app/tests/it/clone_ipc.rs <<'RS'

#[tokio::test]
async fn who_holds_gits_stderr() {
    let pool = pool().await;
    let (_server, base) = upstream("tidewater", "payout-service");
    let id = repo(&pool, "gitea", &base, "tidewater/payout-service").await;
    let (_dir, root) = root(&pool).await;
    let seen = Arc::new(Seen::default());
    let clones = Clones::global();
    start_admitting(&pool, &Registry::for_process(), &clones, seen.clone(), &id, &["file"]).await.unwrap();
    let folder = root.join("payout-service");
    while !(folder.join("f1").is_file() && knobas_core::checkout::clone::is_finished(&folder)) {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    tokio::time::sleep(Duration::from_secs(5)).await;
    println!("HELD five seconds after the clone is whole on disk, the last event is {:?}", seen.all().last().map(|e| e.state.clone()));
    let answer = stop(&pool, &clones, &id).await.unwrap();
    println!("HELD Stop then answers {}, the folder is {}", serde_json::to_string(&answer).unwrap().replace(&*root.to_string_lossy(), "<root>"), if folder.exists() { "there" } else { "gone" });
}
RS
cargo test -p knobas-app --test it --no-run > /tmp/b.log 2>&1 || { echo "== DOES NOT BUILD"; grep -vE '^ *(Compiling|Downloading|Downloaded) ' /tmp/b.log | tail -60; exit 1; }
real=$(command -v git); mkdir -p /tmp/fake
printf '#!/bin/sh\ncase " $* " in *" clone "*) sleep 20 > /dev/null & ;; esac\nexec %s "$@"\n' "$real" > /tmp/fake/git; chmod 755 /tmp/fake/git; cat /tmp/fake/git
it() { cargo test -p knobas-app --test it -- --nocapture --exact "clone_ipc::$1" 2>&1 | grep -E '^HELD|HELD|^test result|panicked'; }
for who in real fake; do p=$PATH; [ $who = real ] || p=/tmp/fake:$PATH
  echo "== $who git: the clone that lands, then the same clone looked at and stopped"
  PATH=$p it a_clone_lands_in_the_root_under_the_repository_name; PATH=$p it who_holds_gits_stderr; done
echo "== done"
