#!/usr/bin/env bash
# #3110 PR 2, second round: PR 1's head against this one in one run, judged by the criteria as Fable ruled them on
# 2026-12-19. Ends red where the new code misses one, where the old code does not fail the tests, or where an answer moved.
set -o pipefail
OLD=f0435e5216e5c27a9a80503ca4611713bd29819b NEW=7b2acef15ecae67ddffb585df59eee1c10c73c6e
mkdir -p .scratch/out
git fetch -q --depth 1 origin "$OLD" "$NEW"; echo "fetch exit $?"
cat > /tmp/explore.rs <<'RS'

async fn explore_hot(one: &sqlx::PgPool) -> (i64, i64) {
    sqlx::query("select pg_stat_force_next_flush()").execute(one).await.unwrap();
    sqlx::query_as("select n_tup_upd, n_tup_hot_upd from pg_stat_user_tables where schemaname = 'sync' and relname = 'item_search'")
        .fetch_one(one).await.unwrap()
}

#[tokio::test]
#[ignore = "exploration"]
async fn explore_every_kind_of_search() {
    let pool = pool().await;
    testing::seed_sources(&pool).await.unwrap();
    testing::seed_corpus(&pool, 100_000).await.unwrap();
    testing::seed_notes(&pool, NOTE_ROWS).await.unwrap();
    testing::seed_estate(&pool, "bench").await.unwrap();
    let one = one_connection(&pool).await;
    let searcher = Searcher::new(one.clone());
    for titles in [false, true] {
        for word in ["ledger", "payout", "settlement", "tombstone", "b", "be", "ben", "w10", "sepa retry", "-payout ledger"] {
            for ask in ["", "in:jira ", "#t ", "updated:7d ", "@me ", "by:jonas.becker ", "by:nobody ", "@me #t ",
                        "@me status:open ", "status:open ", "project:ENG ", "under:nothing ", "name:BEN-1* ", "by:jonas.becker name:BEN-1* "] {
                let raw = format!("{ask}{word}");
                let query = || SearchQuery { titles, ..q(&raw) };
                searcher.search(query()).await.unwrap();
                let before = touched(&one).await;
                let found = searcher.search(query()).await.unwrap();
                let n = touched(&one).await - before;
                let ids: Vec<String> = found.groups.iter().map(|g| format!("{}:{}[{}]", g.kind, g.total,
                    g.hits.iter().map(|h| h.row.entity_id.as_str()).collect::<Vec<_>>().join(" "))).collect();
                println!("READ launcher titles={titles} {raw:?} buffers={n} total={} answer={}", found.total, ids.join(";"));
            }
        }
    }
    for word in ["ledger", "payout", "settlement", "tombstone", "by:jonas.becker ledger", "@me ledger", "by:nobody ledger", "by:nobody payout", "by:nobody l", "l"] {
        for space in [None, Some(("jira", "ENG"))] {
            let before = { searcher.page_search(word, space, 50).await.unwrap(); touched(&one).await };
            let found = searcher.page_search(word, space, 50).await.unwrap().unwrap();
            let n = touched(&one).await - before;
            let ids: Vec<&str> = found.hits.iter().map(|h| h.row.entity_id.as_str()).collect();
            println!("READ docs space={} {word:?} buffers={n} total={} answer={}", space.is_some(), found.total, ids.join(" "));
        }
    }
    // A sync's write of the copy: five statements each, the middle one read.
    let mut moved = Vec::new();
    let hot = explore_hot(&one).await;
    for round in 0..5 {
        let before = touched(&one).await;
        sqlx::query("update sync.item set item_updated_at = item_updated_at + interval '1 minute' where entity_id in (select 'bench:' || g from generate_series($1::int, $1::int + 999) g)")
            .bind(1 + round * 1000).execute(&one).await.unwrap();
        moved.push(touched(&one).await - before);
    }
    let after = explore_hot(&one).await;
    let mut inserted = Vec::new();
    for round in 0..5 {
        let first = 900_001 + round * 1000;
        sqlx::query("insert into knobas.entity (id, kind, title) select 'new:' || g, 'ticket', 'New ' || g from generate_series($1::int, $1::int + 999) g")
            .bind(first).execute(&one).await.unwrap();
        let before = touched(&one).await;
        sqlx::query("insert into sync.item (entity_id, source_id, kind, title, body_text, author, item_updated_at, synced_at, payload) \
                     select 'new:' || g, 'jira', 'ticket', 'New ' || g, 'a payout of ledger ' || g, 'jonas.becker', timestamptz '2026-12-01', timestamptz '2026-12-01', '{}'::jsonb \
                       from generate_series($1::int, $1::int + 999) g")
            .bind(first).execute(&one).await.unwrap();
        inserted.push(touched(&one).await - before);
    }
    moved.sort_unstable(); inserted.sort_unstable();
    println!("WRITE move-1000-dates buffers={} all={moved:?}", moved[2]);
    println!("WRITE insert-1000-items buffers={} all={inserted:?}", inserted[2]);
    println!("WRITE copy-updates={} heap-only={}", after.0 - hot.0, after.1 - hot.1);
}

#[tokio::test]
#[ignore = "exploration"]
async fn explore_orchestra_with_an_author() {
    let pool = knobas_db::test_util::scratch_database("orchestra_author").await.pool(5).await.unwrap();
    testing::seed_orchestra(&pool, 302_000).await.unwrap();
    let one = one_connection(&pool).await;
    let searcher = Searcher::new(one.clone());
    for raw in ["trace", "by:nobody trace", "by:nobody itokeb"] {
        searcher.search(q(raw)).await.unwrap();
        let before = touched(&one).await;
        let found = searcher.search(q(raw)).await.unwrap();
        println!("ORCHESTRA {raw:?} buffers={} total={}", touched(&one).await - before, found.total);
    }
}
RS
git checkout -q --detach "$NEW"; cp crates/knobas-search/tests/perf.rs /tmp/perf.rs; cat /tmp/explore.rs >> /tmp/perf.rs
place() {
  git checkout -q -- .; git checkout -q --detach "$1"; cp /tmp/perf.rs crates/knobas-search/tests/perf.rs
  # The old code has no such constant, which only a plan check at a test's end reads.
  grep -q 'pub const WRITTEN_SQL' crates/knobas-search/src/corpus.rs || echo 'pub const WRITTEN_SQL: &str = "select 1 where $1::text[] is not null and $2::bigint is not null";' >> crates/knobas-search/src/corpus.rs
}
for rev in "$OLD" "$NEW"; do place "$rev"; echo "== check $rev"; cargo check --tests --keep-going -p knobas-search; code=$?; echo "check exit $code"; [ "$code" = 0 ] || exit "$code"; done
for side in old new; do
  [ $side = old ] && rev=$OLD || rev=$NEW
  for state in vacuumed analyzed; do
    place "$rev"
    [ $state = analyzed ] && sed -i 's/"vacuum (analyze) sync.item, sync.item_search, sync.item_initial"/"analyze sync.item, sync.item_search, sync.item_initial"/' crates/knobas-search/src/testing.rs
    only=; [ $state = vacuumed ] && only=explore_orchestra
    echo "== $side-$state $(git rev-parse HEAD)"; git --no-pager diff --stat
    cargo test -p knobas-search --test perf -- --ignored --nocapture --test-threads=1 a_word_with_an_author a_rare_author a_date_that_moves explore_every_kind the_saved_lists_are_read the_match_set_is_not $only 2>&1 | tee ".scratch/out/$side-$state.log" | cut -c1-400
    echo "$side-$state exit $?"
  done
done
for p in "$HOME"/.theseus/postgresql/*/bin/postgres; do "$p" --version; done
echo "== compare"
python3 - <<'PY'
import re, sys
red = []
def log(f): return open(f'.scratch/out/{f}.log', errors='replace').read()
def read(f):
    d = {}
    for m in re.finditer(r'READ (.*?) buffers=(\d+) (total=.*)', log(f)): d[m[1]] = (int(m[2]), m[3].strip())
    return d
rows_of = lambda said: re.sub(r':\d+\[', '[', re.sub(r'^total=\d+ ', '', said))
for state in ('vacuumed', 'analyzed'):
    old, new = read('old-' + state), read('new-' + state)
    if len(old) < 200 or set(old) != set(new): red.append(f'{state}: {len(old)} and {len(new)} readings')
    for k, (b, said) in old.items():
        a, now = new.get(k, (0, ''))
        author, nobody = '@me' in k or 'by:' in k, 'by:nobody' in k
        notes = []
        if said != now:
            total = int(re.search(r'total=(\d+)', said)[1])
            if rows_of(said) == rows_of(now) and author and total > 2000: notes.append(f'totals alone ({total} rows)')
            else: notes.append('DIFFERS'); red.append(f'{state} {k} answers otherwise')
        over = a > b if nobody else a > max(1.05 * b, b + 1)
        if over:
            notes.append('OVER')
            # Only analyzed, an autovacuum pass costs one call up to 230 buffers (#3113).
            if state == 'vacuumed' or a - b > 230: red.append(f'{state} {k}: {b} to {a}')
        print(f"{state} {k:<58} {b:>8} {a:>8} x{a / max(b, 1):.3f} {' '.join(notes) or 'same'}")
w = {s: dict(re.findall(r'WRITE ([\w-]+) buffers=(\d+)', log(s + '-vacuumed'))) for s in ('old', 'new')}
for k in w['old']:
    ratio = int(w['new'][k]) / int(w['old'][k]); print(f'{k}: {w["old"][k]} to {w["new"][k]}, x{ratio:.3f}')
    if ratio > 1.10: red.append(k)
hot = {s: int(re.search(r'heap-only=(\d+)', log(s + '-vacuumed'))[1]) for s in ('old', 'new')}
print('heap-only over neighbours', hot)
if hot['new'] < 0.9 * hot['old']: red.append('heap-only updates over neighbours')
orch = {s: dict(re.findall(r'ORCHESTRA "(.*?)" buffers=(\d+)', log(s + '-vacuumed'))) for s in ('old', 'new')}
print('orchestra', orch)
for k in orch['old']:
    if int(orch['new'][k]) > max(1.05 * int(orch['old'][k]) if 'nobody' not in k else int(orch['old'][k]), 0): red.append('orchestra ' + k)
rare = {s: dict((m[1], int(m[2])) for m in re.finditer(r'(by:\S+ \w+)\s+(\d+) buffers of', log(s + '-vacuumed'))) for s in ('old', 'new')}
for k, b in rare['old'].items():
    a = rare['new'].get(k, 0); print(f'RARE {k:<28} {b:>7} {a:>7} {a - b:+d}')
    if 'nobody' in k and a > b or a > b + 12: red.append(f'{k}: {b} to {a}')
for t in ('a_word_with_an_author_reads_what_a_word_in_a_source_reads', 'a_rare_author_reads_their_own_items', 'a_date_that_moves_writes_no_index_of_the_copy', 'the_match_set_is_not_joined_row_by_row', 'the_saved_lists_are_read_and_not_counted'):
    failed = {f: bool(re.search(rf"thread '{t}'.*panicked", log(f))) for f in ('old-vacuumed', 'new-vacuumed', 'old-analyzed', 'new-analyzed')}
    print(t, {f: 'RED' if v else 'green' for f, v in failed.items()})
    if failed['new-vacuumed']: red.append(t + ' is red on the new code')
    if t.startswith('a_word_with') and not failed['old-vacuumed']: red.append(t + ' does not fail on the old code')
for f in ('old-vacuumed', 'new-vacuumed', 'old-analyzed', 'new-analyzed'):
    if 'test result' not in log(f): red.append(f + ' did not finish')
print('== verdict', 'RED' if red else 'green'); print('\n'.join(red[:60])); sys.exit(1 if red else 0)
PY
code=$?
grep -aE 'buffers of|buffers, [0-9]+ rows|allowed|WRITE|ORCHESTRA|test result|panicked' .scratch/out/*.log | cut -c1-220
exit $code
