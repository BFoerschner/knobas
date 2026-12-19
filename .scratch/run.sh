#!/usr/bin/env bash
# #3121: the two futures of a search at four commits, as a test build has them. Sizes the compiler decides, no clock.
set -o pipefail
mkdir -p .scratch/out
export CARGO_TERM_COLOR=never CARGO_TARGET_DIR=/tmp/target
cat > /tmp/sizes.rs <<'RS'
use knobas_search::{SearchFilters, SearchQuery, Searcher, picker::Picker};

#[tokio::test]
async fn print_the_sizes() {
    let pool = sqlx::postgres::PgPoolOptions::new().connect_lazy("postgres://knobas@127.0.0.1:1/knobas").unwrap();
    let searcher = Searcher::new(pool).with_picker(Picker::default());
    let query = SearchQuery { titles: false, raw: "p".to_owned(), limit: 40, filters: SearchFilters::default() };
    println!("SIZE Searcher::search {}", std::mem::size_of_val(&searcher.search(query)));
    println!("SIZE Searcher::page_search {}", std::mem::size_of_val(&searcher.page_search("p", None, 40)));
}
RS
red=0; ran=0
size() { # name, commit
  echo "== $1"
  git fetch -q --depth 1 origin "$2" && git worktree add -q --force "/tmp/w-$1" "$2" || { echo "NO CHECKOUT $1"; red=1; return; }
  cp /tmp/sizes.rs "/tmp/w-$1/crates/knobas-search/tests/it/print_sizes.rs"; echo "mod print_sizes;" >> "/tmp/w-$1/crates/knobas-search/tests/it/main.rs"
  env -C "/tmp/w-$1" cargo test -p knobas-search --test it -- --nocapture print_the_sizes > "/tmp/$1.log" 2>&1; code=$?
  grep -E "^SIZE|^error|^test result" "/tmp/$1.log"; [ $code = 0 ] || tail -40 "/tmp/$1.log"
  [ "$(grep -c '^SIZE' "/tmp/$1.log")" = 2 ] || { echo "NO SIZES $1"; red=1; }
  ran=$((ran + 1)); echo "exit $code"; [ $code = 0 ] || red=1
}
size main 374d555f6dcbc03b16ee6d7321090c151e2c4825
size combined-37 b8e5293739750a17ea5d22156cc4dce331320cb1
size 3123 17f860a27d788f4c6201167c13b47052116c448e
size 3123+3120 50b4eff054ce665d55432c402152570cbb36ac15
[ $ran = 4 ] || red=1
echo "== $ran of 4 parts ran, all $([ $red = 0 ] && echo green || echo RED)"; exit $red
