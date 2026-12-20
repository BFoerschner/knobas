#!/usr/bin/env bash
# #3118: the knobas-search suite as it is, again and again under load. A reading over the bound also says which tables
# it read more of. It stops at the second one, or after an hour.
set -uo pipefail
export CARGO_TERM_COLOR=never CARGO_INCREMENTAL=0
unset RUSTUP_TOOLCHAIN
ulimit -n "$(ulimit -Hn)"
echo "== machine: $(nproc) cores, $(lscpu | sed -n 's/^Model name: *//p')"
python3 -I - <<'PY' || exit 1
p='crates/knobas-search/tests/it/coverage_looks.rs'; s=open(p).read()
def r(a,b):
    global s
    assert s.count(a)==1,(a[:60],s.count(a)); s=s.replace(a,b)
r('''    let before = touched(pool, one).await;
    let left = testing::left_for_the_grouped_read(one, &ids, &kinds, &hidden, by_author, vouchers)
        .await
        .unwrap();
    (touched(pool, one).await - before, left)''','''    let before = touched(pool, one).await;
    let tables = by_table(one).await;
    let left = testing::left_for_the_grouped_read(one, &ids, &kinds, &hidden, by_author, vouchers)
        .await
        .unwrap();
    let read = touched(pool, one).await - before;
    let now = by_table(one).await;
    let moved: Vec<String> = now.iter().zip(&tables).filter(|(a, b)| a.1 != b.1)
        .map(|(a, b)| format!("{} {}", a.0, a.1 - b.1)).collect();
    let vouched = sources.iter().any(|s| !vouchers.held(s).is_empty());
    println!("READ {sources:?} vouched {vouched} by author {by_author}: {read}; {}", moved.join(", "));
    (read, left)''')
s+='''
async fn by_table(one: &PgPool) -> Vec<(String, i64)> {
    sqlx::query_as(
        "select relname || ' heap', (heap_blks_hit + heap_blks_read)::bigint from pg_statio_user_tables
          union all
         select indexrelname::text, (idx_blks_hit + idx_blks_read)::bigint from pg_statio_user_indexes
          order by 1",
    )
    .fetch_all(one)
    .await
    .unwrap()
}
'''
open(p,'w').write(s)
PY
cargo test --no-run -p knobas-search --test it > /tmp/b.log 2>&1 || { echo "BUILD FAILED"; grep -A16 '^error' /tmp/b.log | head -200; exit 1; }
over='^\["(named|nobody)"\] kinds \["process"\].* ([4-9][0-9]|[0-9]{3,}) for what vouches'
hits=0 runs=0
while [ $hits -lt 2 ] && [ $SECONDS -lt 4500 ]; do
  runs=$((runs + 1))
  RUST_TEST_THREADS=24 cargo test -p knobas-search --test it -- --nocapture > /tmp/t.log 2>&1; code=$?
  if grep -aqE "$over" /tmp/t.log; then
    hits=$((hits + 1)); echo "== run $runs: exit $code, over the bound"
    grep -aE "$over" /tmp/t.log | sort -u | head -4
    grep -aE '^READ \["(named|nobody)"\] vouched' /tmp/t.log | cut -c1-900 | head -14
  else echo "== run $runs: exit $code, $((SECONDS)) s in all"; fi
done
echo "== $hits over the bound in $runs runs"
