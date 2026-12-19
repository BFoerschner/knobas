#!/usr/bin/env bash
# #3121: the app's commands around them, what Tauri moves, in release, with the profile cargo used. Sizes the compiler decides, no clock.
set -o pipefail
mkdir -p .scratch/out
export CARGO_TERM_COLOR=never CARGO_TARGET_DIR=/tmp/target
cat > /tmp/sizes-release.rs <<'RS'

#[tokio::test]
async fn print_the_sizes() {
    let pool = sqlx::postgres::PgPoolOptions::new().connect_lazy("postgres://knobas@127.0.0.1:1/knobas").unwrap();
    let registry = Registry::for_process();
    let query = SearchQuery { titles: false, raw: "p".to_owned(), limit: 40, filters: SearchFilters::default() };
    println!("SIZE the app's search {}", std::mem::size_of_val(&search_inner(&pool, &registry, query)));
    println!("SIZE the app's docs_search {}", std::mem::size_of_val(&knobas_app::commands::entity::docs_search_inner(&pool, &registry, "p", None)));
}
RS
red=0; ran=0
size() { # name, commit
  echo "== $1"
  git fetch -q --depth 1 origin "$2" && git worktree add -q --force "/tmp/w-$1" "$2" || { echo "NO CHECKOUT $1"; red=1; return; }
  cat /tmp/sizes-release.rs >> "/tmp/w-$1/crates/knobas-app/tests/it/search_ipc.rs"
  env -C "/tmp/w-$1" cargo test --release -v -p knobas-app --test it -- --nocapture print_the_sizes > "/tmp/$1.log" 2>&1; code=$?
  grep -E "^ *Finished" "/tmp/$1.log"
  for c in knobas_search knobas_app; do grep -oE -- "--crate-name $c .*" "/tmp/$1.log" | grep -oE -- "--crate-name [a-z_]+|--crate-type [a-z]+|-C (opt-level|lto|codegen-units|embed-bitcode|debuginfo)=[a-z0-9]+" | tr '\n' ' ' | cut -c1-600; echo; done
  grep -E "^SIZE|^error|^test result" "/tmp/$1.log"; [ $code = 0 ] || tail -40 "/tmp/$1.log"
  [ "$(grep -c '^SIZE' "/tmp/$1.log")" = 2 ] || { echo "NO SIZES $1"; red=1; }
  ran=$((ran + 1)); echo "exit $code"; [ $code = 0 ] || red=1
}
size combined-37 b8e5293739750a17ea5d22156cc4dce331320cb1
size 3123 17f860a27d788f4c6201167c13b47052116c448e
[ $ran = 2 ] || red=1
echo "== $ran of 2 parts ran, all $([ $red = 0 ] && echo green || echo RED)"; exit $red
