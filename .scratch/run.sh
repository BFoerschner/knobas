#!/usr/bin/env bash
# #3172: the mutant b:the-last-finished-id-and-one (NEXT_ID answers xmax and not the next id). The candidate with the extension made before the first holder: does it catch it alone and in the whole file, and is the right code green?
set -uo pipefail
echo "== commit"; git --no-pager log -1 --format='%H %P %s'
cat > /tmp/edit.py <<'PY'
import sys
p = "crates/knobas-sync/src/expired_rows.rs"
s = open(p).read()
def r(a, b):
    global s
    assert s.count(a) == 1, (s.count(a), a)
    s = s.replace(a, b)
# what the pass sees at the moment it asks: one more read on its own connection, which gives out no id
r("""            .fetch_optional(&mut *conn)
            .await?;
""", """            .fetch_optional(&mut *conn)
            .await?;
        let sees: String = sqlx::query_scalar(
            "select format('%s: xmax %s, next id %s, open here %s', current_database(), pg_snapshot_xmax(pg_current_snapshot()),
                           pg_snapshot_xmax(pg_current_snapshot())::text::bigint + age(pg_snapshot_xmax(pg_current_snapshot())::xid),
                           (select string_agg(backend_xid::text, ' ') from pg_stat_activity where datname = current_database() and backend_xid is not null))",
        )
        .fetch_one(&mut *conn)
        .await?;
        eprintln!("SEES {sees}; asks for older than {before}, finds somebody: {}, waited for before: {:?}", oldest.is_some(), self.waiting().map(|w| matches!(w, Waiting::OneMore)));
""")
if "mutant" in sys.argv:
    r("select x.seen::text::bigint + age(x.seen::xid)", "select x.seen::text::bigint")
open(p, "w").write(s)
PY
cat >> crates/knobas-sync/tests/it/marked_pages.rs <<'RS'

/// CANDIDATE: a holder whose id is the newest there is, and a tick beside it: none of its passes may vacuum.
async fn newest_is_waited_for(label: &str, rounds: usize) {
    let f = filled(label, 400).await;
    let rows = passes(&f, ANY, CancellationToken::new());
    // The extension is there before the first holder: the pass would create it in a transaction newer than that one.
    pages(&f).await;
    for round in 1..=rounds {
        let holder = open_run(&f).await;
        a_pass(&rows).await;
        let beside = pages(&f).await.vacuums;
        a_tick(&rows).await;
        assert_eq!(pages(&f).await.vacuums, beside, "round {round}: none while the holder is open");
        holder.commit().await.unwrap();
        no_longer_held_back(&rows).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn candidate_one_round() {
    newest_is_waited_for("marks-newest", 1).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn candidate_ten_rounds() {
    newest_is_waited_for("marks-newest-ten", 10).await;
}
RS
python3 /tmp/edit.py mutant || exit 1
export CARGO_TERM_COLOR=never
cargo test -p knobas-sync --test it --no-run > /tmp/build.log 2>&1 || { echo "== DOES NOT BUILD"; grep -vE '^ *(Compiling|Downloading|Downloaded) ' /tmp/build.log | head -200; exit 1; }
grep Executable /tmp/build.log
one=0; ten=0
for n in $(seq 10); do
  cargo test -p knobas-sync --test it -- --exact marked_pages::candidate_one_round > /tmp/o.log 2>&1 || one=$((one+1))
  cargo test -p knobas-sync --test it -- --exact marked_pages::candidate_ten_rounds > /tmp/p.log 2>&1 || ten=$((ten+1))
  grep -hE 'failed: round' /tmp/o.log /tmp/p.log | cut -c1-160
done
echo "== alone, with the mutant: one round kills $one of 10, ten rounds $ten of 10"
one=0; ten=0
for n in $(seq 10); do
  cargo test -p knobas-sync --test it -- marked_pages > /tmp/o.log 2>&1
  grep -q '^test marked_pages::candidate_one_round .*FAILED' /tmp/o.log && one=$((one+1)); grep -q '^test marked_pages::candidate_ten_rounds .*FAILED' /tmp/o.log && ten=$((ten+1))
  echo "-- whole file $n: $(grep '^test result' /tmp/o.log | cut -c1-60) $(grep -oE 'round [0-9]+:' /tmp/o.log | sort -u | tr '\n' ' ')"
done
echo "== whole file, with the mutant: one round kills $one of 10, ten rounds $ten of 10"
git checkout -q -- crates/knobas-sync/src
red=0
for n in $(seq 10); do cargo test -p knobas-sync --test it -- marked_pages > /tmp/o.log 2>&1 || { red=$((red+1)); sed -n '/^failures:$/,$p' /tmp/o.log; }; echo "-- the right code, whole file $n: $(grep '^test result' /tmp/o.log | cut -c1-60)"; done
echo "== the right code: red $red of 10"
