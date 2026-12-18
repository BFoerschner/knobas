#!/usr/bin/env bash
# #3110 PR 3: PR 2's head against this one in one run, both over the new seed: the bounds, and what every
# kind of search reads and answers, with the declarations stored and with none. Vacuumed and only analyzed.
set -o pipefail
OLD=7b2acef15ecae67ddffb585df59eee1c10c73c6e NEW=2b2626fbfba1751b535b03f52df538c0179b66ed
mkdir -p .scratch/out
git fetch -q --depth 1 origin "$OLD" "$NEW"; echo "fetch exit $?"
cat > /tmp/explore.rs <<'RS'

async fn explore_reads(pool: &sqlx::PgPool, searcher: &Searcher, one: &sqlx::PgPool, set: &str) {
    for titles in [false, true] {
        for word in ["ledger", "payout", "settlement", "tombstone", "w101", "b", "be", "ben"] {
            let matches = testing::match_count(pool, word).await.unwrap();
            for ask in ["", "in:jira ", "#t ", "@me ", "status:open ", "-status:done ", "project:PAY ", "project:NONE ",
                        "assignee:nobody ", "-priority:high ", "-label:x ", "-sprint:current ", "has:blocker ",
                        "status:open project:PAY ", "@me status:open ", "@me -status:done ", "@me project:PAY ", "by:nobody status:open ", "by:jonas.becker status:open ", "in:jira -status:done ", "status:open name:BEN-1* ", "status:open under:nothing "] {
                let raw = format!("{ask}{word}");
                let query = || SearchQuery { titles, ..q(&raw) };
                searcher.search(query()).await.unwrap();
                let before = touched(one).await;
                let found = searcher.search(query()).await.unwrap();
                let n = touched(one).await - before;
                let ids: Vec<String> = found.groups.iter().map(|g| format!("{}:{}[{}]", g.kind, g.total,
                    g.hits.iter().map(|h| h.row.entity_id.as_str()).collect::<Vec<_>>().join(" "))).collect();
                println!("READ {set} launcher titles={titles} {raw:?} holds={matches} buffers={n} total={} answer={}", found.total, ids.join(";"));
            }
        }
    }
    for word in ["ledger", "w101", "payout", "settlement", "tombstone", "@me ledger", "by:nobody ledger", "space:OPS ledger", "l", "w"] {
        for space in [None, Some(("jira", "PAY"))] {
            searcher.page_search(word, space, 50).await.unwrap();
            let before = touched(one).await;
            let found = searcher.page_search(word, space, 50).await.unwrap().unwrap();
            let n = touched(one).await - before;
            let ids: Vec<&str> = found.hits.iter().map(|h| h.row.entity_id.as_str()).collect();
            println!("READ {set} docs space={} {word:?} holds=0 buffers={n} total={} answer={}", space.is_some(), found.total, ids.join(" "));
        }
    }
}

#[tokio::test]
#[ignore = "exploration"]
async fn explore_the_keys() {
    let pool = knobas_db::test_util::scratch_database("explore_keys").await.pool(5).await.unwrap();
    testing::seed_sources(&pool).await.unwrap();
    Searcher::declaring(pool.clone(), declared()).await.unwrap();
    testing::seed_corpus(&pool, 100_000).await.unwrap();
    testing::seed_notes(&pool, NOTE_ROWS).await.unwrap();
    let one = one_connection(&pool).await;
    explore_reads(&pool, &Searcher::new(one.clone()).with_payload_paths(declared()), &one, "declared").await;
    let pages: Vec<(String, f64, i64)> = sqlx::query_as("select relname::text, reltuples::float8, relpages::bigint from pg_class where relname in ('item', 'item_search', 'item_field', 'item_field_value_idx', 'item_card') order by 1")
        .fetch_all(&pool).await.unwrap();
    println!("PAGES {pages:?}");
    // The plan of one of each, for the log.
    for (word, filters) in [("tombstone", vec!["open"]), ("payout", vec!["open"])] {
        let vocab = Searcher::new(one.clone()).with_payload_paths(declared()).vocabulary().await.unwrap();
        let parsed = knobas_search::query::parse(&format!("status:{} {word}", filters[0]), &vocab);
        let filters = knobas_search::query::merge(&parsed, &SearchFilters::default());
        let stored = corpus::stored(&pool).await.unwrap();
        let built = sql::search_sql(&[stored.mirror], Some(word), true, &filters, 10, 40);
        println!("=== PLAN status:open {word}\n{}\n=== END", sql::explain_matched(&pool, built, false).await.unwrap());
    }
}

#[tokio::test]
#[ignore = "exploration"]
async fn explore_undeclared() {
    let pool = pool().await;
    testing::seed_sources(&pool).await.unwrap();
    testing::seed_corpus(&pool, 100_000).await.unwrap();
    testing::seed_notes(&pool, NOTE_ROWS).await.unwrap();
    let one = one_connection(&pool).await;
    explore_reads(&pool, &Searcher::new(one.clone()), &one, "undeclared").await;
}
RS
git checkout -q --detach "$NEW"; cp crates/knobas-search/src/testing.rs /tmp/testing.rs; cp crates/knobas-search/tests/perf.rs /tmp/perf.rs; cat /tmp/explore.rs >> /tmp/perf.rs
place() { git checkout -q -- .; git checkout -q --detach "$1"; cp /tmp/perf.rs crates/knobas-search/tests/perf.rs; cp /tmp/testing.rs crates/knobas-search/src/testing.rs; }
for rev in "$OLD" "$NEW"; do place "$rev"; echo "== check $rev"; cargo check --tests --keep-going -p knobas-search; code=$?; echo "check exit $code"; [ "$code" = 0 ] || exit "$code"; done
for side in old new; do
  [ $side = old ] && rev=$OLD || rev=$NEW
  for state in vacuumed analyzed; do
    place "$rev"
    [ $state = analyzed ] && sed -i 's/"vacuum (analyze) sync.item, sync.item_search, sync.item_initial, sync.item_field"/"analyze sync.item, sync.item_search, sync.item_initial, sync.item_field"/' crates/knobas-search/src/testing.rs
    echo "== $side-$state $(git rev-parse HEAD)"; git --no-pager diff --stat
    cargo test -p knobas-search --test perf -- --ignored --nocapture --test-threads=1 a_word_with_a_key an_undeclared_key a_word_with_an_author a_rare_author explore_the_keys explore_undeclared the_saved_lists_are_read the_match_set_is_not 2>&1 | tee ".scratch/out/$side-$state.log" | cut -c1-330
    echo "$side-$state exit $?"
  done
done
for p in "$HOME"/.theseus/postgresql/*/bin/postgres; do "$p" --version; done
echo "== compare"
python3 - <<'PY'
import re
def read(f):
    d = {}
    for l in open(f'.scratch/out/{f}.log', errors='replace'):
        m = re.search(r'READ (.*?) holds=\d+ buffers=(\d+) (total=.*)', l)
        if m: d[m[1]] = (int(m[2]), m[3].strip())
    return d
import sys
red = []
for state in ('vacuumed', 'analyzed'):
    old, new = read('old-' + state), read('new-' + state)
    if len(old) < 300 or set(old) != set(new): red.append(f'{state}: {len(old)} and {len(new)} readings')
    for k, (b, said) in old.items():
        a, now = new.get(k, (0, ''))
        notes = []
        if said != now: notes.append('DIFFERS'); red.append(f'{state} {k} answers otherwise')
        if a > 1.05 * b:
            notes.append('OVER')
            # Only analyzed, an autovacuum pass costs one call up to 230 buffers (#3113).
            if state == 'vacuumed' or a - b > 230: red.append(f'{state} {k}: {b} to {a}')
        print(f"{state} {k:<74} {b:>8} {a:>8} x{a / max(b, 1):.3f} {' '.join(notes) or 'same'}")
for t in ('a_word_with_a_key_is_matched_in_the_search_copy', 'an_undeclared_key_opens_no_row', 'a_word_with_an_author_reads_what_a_word_in_a_source_reads', 'a_rare_author_reads_their_own_items', 'the_match_set_is_not_joined_row_by_row', 'the_saved_lists_are_read_and_not_counted'):
    failed = {f: bool(re.search(rf"thread '{t}'.*panicked", open(f'.scratch/out/{f}.log', errors='replace').read())) for f in ('old-vacuumed', 'new-vacuumed', 'old-analyzed', 'new-analyzed')}
    print(t, {f: 'RED' if v else 'green' for f, v in failed.items()})
    if failed['new-vacuumed']: red.append(t + ' is red on the new code')
    if ('key' in t) and not failed['old-vacuumed']: red.append(t + ' does not fail on the old code')
print('== verdict', 'RED' if red else 'green'); print('\n'.join(red[:80])); sys.exit(1 if red else 0)
PY
code=$?
grep -aE 'buffers of|in one space|undeclared:|buffers: |PAGES|test result|panicked|allowed|against' .scratch/out/*.log | cut -c1-260
exit $code
