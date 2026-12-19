#!/usr/bin/env bash
# coverage_looks: where the one or two blocks of item_named_idx come from that no statement asked for. The old test and the
# new one, as they are and under each suspected cause made to happen on purpose; what the new one must still catch; and the
# old one and the new one in turn beside two whole test binaries, for six rounds. The same on Linux and macOS. Over the new test's commit.
set -o pipefail
export CARGO_TERM_COLOR=never
OLD=a886790b70452660bacbc0e608c4b98806f3f77f
F=crates/knobas-search/tests/it/coverage_looks.rs
W=coverage_looks::an_item_that_names_nobody_costs_the_index_of_the_named_nothing
LOOKS="coverage_looks::a_source_that_names_nobody_is_settled_without_reading_it coverage_looks::an_index_a_purge_left_nearly_empty_is_still_asked coverage_looks::withdrawn_named_items_are_looked_at_up_to_a_bound"
T=$(mktemp -d); red=0; ran=0
git fetch -q --depth 1 origin "$OLD" && git show "$OLD:$F" > "$T/old.rs" || { echo "NO OLD TEST"; exit 1; }
cp "$F" "$T/new.rs"
cat > "$T/patch.py" <<'PY'
import sys
which,path=sys.argv[1:]; s=open(path).read()
def put(a,b):
    global s
    assert s.count(a)==1,(which,a,s.count(a)); s=s.replace(a,b)
put("    knobas_db::plan_shape::never_analyzed(&pool).await;\n","    knobas_db::plan_shape::never_analyzed(&pool).await;\n    mutate(&pool).await;\n")
if which=="old":
    put("    let before = count().await;\n    sqlx::query(sql).execute(&one).await.unwrap();\n    count().await - before\n",'''    let before = count().await;
    provoke(pool, "before").await;
    let own = if std::env::var("DIAG").is_ok() {
        let mut tx = one.begin().await.unwrap();
        let first = own_reads(&mut tx).await;
        sqlx::query(sql).execute(&mut *tx).await.unwrap();
        let last = own_reads(&mut tx).await;
        tx.commit().await.unwrap();
        Some((last.0 - first.0, last.1 - first.1))
    } else {
        sqlx::query(sql).execute(&one).await.unwrap();
        None
    };
    provoke(pool, "after").await;
    let total = count().await - before;
    if let Some((named, witness)) = own {
        println!("DIAG total {total}, this connection's own {named}, of them planning (the witness) {witness}");
    }
    println!("WORKERS {}", workers(pool).await);
    total
''')
    put("    let mut over = Vec::new();\n    for (what, most, sql) in [","    if std::env::var(\"DIAG\").is_ok() {\n        sqlx::query(\"create index item_witness_idx on sync.item (source_id) where entity_id = 'nobody:2000'\").execute(&pool).await.unwrap();\n    }\n    let mut over = Vec::new();\n    for (what, most, sql) in [")
    put("    let before = touched(one).await;\n","    let before = touched(one).await;\n    provoke(pool_of(one), \"before\").await;\n")
else:
    put("    sqlx::query(sql).execute(&mut *tx).await.unwrap();\n","    let witness = own_reads(&mut tx).await.1;\n    provoke(pool, \"before\").await;\n    sqlx::query(sql).execute(&mut *tx).await.unwrap();\n    provoke(pool, \"after\").await;\n    println!(\"WITNESS {}\", own_reads(&mut tx).await.1 - witness);\n    println!(\"WORKERS {}\", workers(pool).await);\n")
    put("    let before = touched(pool, one).await;\n","    let before = touched(pool, one).await;\n    provoke(pool, \"before\").await;\n")
s+='''
#[allow(dead_code)]
fn pool_of(one: &PgPool) -> &PgPool {
    one
}
async fn own_reads(tx: &mut sqlx::PgConnection) -> (i64, i64) {
    sqlx::query_as("select pg_stat_get_xact_blocks_fetched('sync.item_named_idx'::regclass), pg_stat_get_xact_blocks_fetched('sync.item_witness_idx'::regclass)")
        .fetch_one(tx).await.unwrap()
}
#[allow(dead_code)]
async fn workers(pool: &PgPool) -> String {
    let (item, bait): (i64, Option<i64>) = sqlx::query_as("select autovacuum_count + autoanalyze_count, (select autovacuum_count + autoanalyze_count from pg_stat_all_tables where relname = 'bait') from pg_stat_all_tables where schemaname = 'sync' and relname = 'item'")
        .fetch_one(pool).await.unwrap();
    format!("on sync.item {item}, on the bait {bait:?}")
}
async fn beside(pool: &PgPool, database: Option<&str>) -> PgPool {
    let mut options = (*pool.connect_options()).clone();
    if let Some(name) = database { options = options.database(name); }
    sqlx::postgres::PgPoolOptions::new().max_connections(1).connect_with(options).await.unwrap()
}
async fn provoke(pool: &PgPool, when: &str) {
    match (std::env::var("PROVOKE").unwrap_or_default().as_str(), when) {
        // What the other tests of a gate do to the server, in another database: create and drop.
        ("ddl", "before") => {
            let other = beside(pool, Some("postgres")).await;
            sqlx::raw_sql("do $$ begin for i in 1..200 loop execute format('create table if not exists p_%s_%s (a int primary key, b text)', pg_backend_pid(), i); execute format('drop table p_%s_%s', pg_backend_pid(), i); end loop; end $$").execute(&other).await.unwrap();
            other.close().await;
        }
        // What an autovacuum worker would do, were it let near the table.
        ("vacuum", "after") => {
            let other = beside(pool, None).await;
            sqlx::raw_sql("vacuum sync.item").execute(&other).await.unwrap();
            sqlx::raw_sql("select pg_stat_force_next_flush()").execute(&other).await.unwrap();
            other.close().await;
        }
        // Autovacuum as eager as it gets, with a table beside it that it may take.
        ("autovacuum", "before") => {
            let other = beside(pool, None).await;
            for sql in ["alter system set autovacuum_naptime = '1s'", "alter system set autovacuum_vacuum_threshold = 1", "alter system set autovacuum_vacuum_scale_factor = 0", "alter system set autovacuum_analyze_threshold = 1", "alter system set autovacuum_analyze_scale_factor = 0", "alter system set autovacuum_vacuum_insert_threshold = 1", "alter system set autovacuum_vacuum_insert_scale_factor = 0", "select pg_reload_conf()", "create table if not exists public.bait (a int)", "insert into public.bait select generate_series(1, 5000)", "select pg_stat_force_next_flush()"] {
                sqlx::raw_sql(sql).execute(&other).await.unwrap();
            }
            other.close().await;
        }
        ("autovacuum", "after") => tokio::time::sleep(std::time::Duration::from_secs(6)).await,
        _ => {}
    }
}
async fn mutate(pool: &PgPool) {
    let sql = match std::env::var("MUTANT").unwrap_or_default().as_str() {
        "every-item" => "drop index sync.item_named_idx; create index item_named_idx on sync.item (source_id, kind, item_updated_at desc nulls last, entity_id)",
        "one-kind-too-many" => "drop index sync.item_named_idx; create index item_named_idx on sync.item (source_id, kind, item_updated_at desc nulls last, entity_id) where nullif(author, '') is not null or kind = 'process'",
        // The least a trigger can cost: one look a statement, at an empty range.
        "a-trigger-that-looks" => "create function sync.zz_looks() returns trigger language plpgsql set enable_seqscan = off set enable_bitmapscan = off as $$ begin perform 1 from sync.item where source_id = 'nobody' and kind = 'process' and nullif(author, '') is not null order by item_updated_at desc nulls last, entity_id limit 1; return null; end $$; create trigger zz_looks after insert or update on sync.item for each statement execute function sync.zz_looks()",
        _ => return,
    };
    sqlx::raw_sql(sql).execute(pool).await.unwrap();
}
'''
open(path,"w").write(s)
PY
python3 "$T/patch.py" old "$T/old.rs" && python3 "$T/patch.py" new "$T/new.rs" || { echo "NOT PATCHED"; exit 1; }
build() { # package, which, args: prints nothing, leaves the executable's path in $T/<which>
  local pkg=$1 which=$2; shift 2
  cargo "$@" -p "$pkg" --message-format=json-render-diagnostics 2> "$T/build.log" | jq -r 'select(.executable != null and ((.target.name == "it") or (.target.name == "knobas-test-server"))) | .executable' > "$T/exe" || true
  [ -s "$T/exe" ] || { tail -60 "$T/build.log"; echo "NOT BUILT: $which"; exit 1; }
  cp "$(tail -1 "$T/exe")" "$T/$which"; echo "built $which"
}
echo "== build"
build knobas-search new-plain test --test it --no-run
cp "$T/old.rs" "$F"; touch "$F"; build knobas-search old test --test it --no-run
cp "$T/new.rs" "$F"; touch "$F"; build knobas-search new test --test it --no-run
cmp -s "$T/old" "$T/new" && { echo "THE TWO ARE ONE BUILD"; exit 1; }
build knobas-sync sync test --test it --no-run
build knobas-db server build --features test-util --bin knobas-test-server
root=$PWD
it() { local exe=$1; shift; ( cd "$root/crates/knobas-search" && "$T/$exe" "$@" ); }
show() { grep -E '^(new items|a changed|a stamp|an author)|^DIAG|^WORKERS|^WITNESS|^test result' "$1" | sort | uniq -c | sort -rn | head -${2:-40}; }
part() { # what, pass|fail|see, exe, filters...
  local what=$1 want=$2 exe=$3; shift 3; ran=$((ran + 1)); echo "== part $ran: $what (expected to $want)"
  it "$exe" --exact "$@" --nocapture > "$T/log" 2>&1; show "$T/log"
  # The most, by limit: of 150 a source, and with room for withdrawn rows.
  sed -nE 's/.*[: ]([0-9]+) buffers of ([0-9]+).*/\2 \1/p' "$T/log" | sort -k1,1n -k2,2n | awk '{ m[$1] = $2 } END { for (l in m) printf "most of %s: %s\n", l, m[l] }' | sort
  case $want in
    pass) grep -q "test result: ok. $# passed" "$T/log" || { echo "NOT AS EXPECTED"; tail -30 "$T/log"; red=1; } ;;
    # Red for a block nobody asked for, and for nothing else.
    fail) grep -q "test result: FAILED. 0 passed" "$T/log" && grep -qE '^(new items|a changed title), nobody named: [1-9]' "$T/log" || { echo "NOT AS EXPECTED"; tail -30 "$T/log"; red=1; } ;;
  esac; }
worked() { grep -qE '^WORKERS on sync.item 0, on the bait Some\([1-9]' "$T/log" || { echo "NOT AS EXPECTED: no worker came, or one came to sync.item"; red=1; }; }
part "old, left alone" pass old $W
DIAG=1 part "old, left alone, with the witness" pass old $W
PROVOKE=autovacuum part "old, autovacuum as eager as it gets" pass old $W
worked; PROVOKE=vacuum part "old, another connection vacuums the table" fail old $W
PROVOKE=ddl part "old, another database creates and drops tables" fail old $W
DIAG=1 PROVOKE=ddl part "old, the same, with the witness" fail old $W
PROVOKE=ddl part "old looks, the same" see old $LOOKS
part "new, as committed" pass new-plain $W $LOOKS
PROVOKE=autovacuum part "new, autovacuum as eager as it gets" pass new $W
worked; PROVOKE=vacuum part "new, another connection vacuums the table" pass new $W
PROVOKE=ddl part "new, another database creates and drops tables" pass new $W
grep -E '^WITNESS [1-9]' "$T/log" | head -1 | grep . || { echo "NOT AS EXPECTED: nothing was read again"; red=1; }
PROVOKE=ddl part "new looks, the same" pass new $LOOKS
for m in every-item one-kind-too-many a-trigger-that-looks; do
  MUTANT=$m part "new, mutant $m" fail new $W
  grep -E '^(new items|a changed title), nobody named: [1-9]' "$T/log" | head -1 | grep . || { echo "NOT AS EXPECTED: red for something else"; red=1; }
done
MUTANT=a-trigger-that-looks PROVOKE=ddl part "new, the mutant of one look while caches are thrown away" see new $W

ran=$((ran + 1)); echo "== part $ran: one server as in a gate, the old test and the new one in turn beside two whole test binaries"
mkfifo "$T/stdin"; "$T/server" < "$T/stdin" > "$T/url" 2> "$T/server.log" & server=$!; exec 3> "$T/stdin"
until [ -s "$T/url" ]; do kill -0 $server 2>/dev/null || { cat "$T/server.log"; echo "NO SERVER"; exit 1; }; sleep 0.2; done
export KNOBAS_TEST_DB_URL RUST_TEST_THREADS=4; KNOBAS_TEST_DB_URL=$(head -1 "$T/url")
: > "$T/natural-old"; n=0; fold=0; fnew=0; other=0
for round in 1 2 3 4 5 6; do
  it new-plain > "$T/whole" 2>&1 & a=$!
  ( cd "$root/crates/knobas-sync" && "$T/sync" ) > "$T/whole-sync" 2>&1 & b=$!
  while kill -0 $a 2>/dev/null || kill -0 $b 2>/dev/null; do
    n=$((n + 1))
    DIAG=1 it old --exact $W --nocapture > "$T/o" 2>&1 || { fold=$((fold + 1)); echo "-- old failed in try $n"; grep -E '^(new items|a changed title), nobody|^DIAG total [1-9]|^WORKERS' "$T/o" | head -20; }
    it new --exact $W > "$T/o" 2>&1 || { fnew=$((fnew + 1)); echo "-- NEW FAILED in try $n"; tail -30 "$T/o"; }
  done
  wait $a || { echo "round $round, the whole binary:"; grep -E 'FAILED|failed' "$T/whole"; grep -q 'coverage_looks.*FAILED' "$T/whole" && fnew=$((fnew + 1)); other=$((other + 1)); }
  wait $b || { echo "round $round, knobas-sync (it only keeps the server busy):"; grep -E 'FAILED' "$T/whole-sync" | head -5; }
done
exec 3>&-; wait $server
echo "NATURAL: $n tries of each; old failed $fold, new failed $fnew; $other of 6 whole binaries red"
[ "$fnew" = 0 ] || red=1
[ "$ran" = 17 ] || { echo "$ran parts ran"; red=1; }
echo "== $ran of 17 parts ran, all $([ $red = 0 ] && echo as expected || echo NOT AS EXPECTED)"; exit $red
