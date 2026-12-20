#!/usr/bin/env bash
# #3172: the mutant b:the-last-finished-id-and-one (NEXT_ID answers xmax and not the next id). How often the test that is to catch it does, alone and in the whole file.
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
python3 /tmp/edit.py mutant || exit 1
export CARGO_TERM_COLOR=never
cargo test -p knobas-sync --test it --no-run > /tmp/build.log 2>&1 || { echo "== DOES NOT BUILD"; grep -vE '^ *(Compiling|Downloading|Downloaded) ' /tmp/build.log | head -200; exit 1; }
grep Executable /tmp/build.log
t=marked_pages::a_file_that_can_not_be_marked_costs_one_more_vacuum
said() { grep -hoE 'SEES knobas_scratch_marks_nobody[^;]*; .*' /tmp/o.log | sed -E 's/knobas_scratch_//; s/_[0-9]+_[0-9]+:/:/' | cut -c1-190; }
kills=0
for n in $(seq 30); do
  cargo test -p knobas-sync --test it -- --nocapture --exact $t > /tmp/o.log 2>&1 && how=survived || { how=KILLED; kills=$((kills+1)); }
  grep -q '^test result' /tmp/o.log || how="DID NOT RUN"
  echo "-- alone $n: $how"; [ $n -gt 2 ] || { said; grep -E '^  left|^ right|panicked' /tmp/o.log | cut -c1-160; }
done
echo "== alone: $kills kills of 30"
kills=0; others=0
for n in $(seq 10); do
  cargo test -p knobas-sync --test it -- --nocapture marked_pages > /tmp/o.log 2>&1
  if grep -qE "^test $t .*FAILED|^    $t\$" /tmp/o.log; then how=KILLED; kills=$((kills+1)); else how=survived; fi
  grep -q '^test result' /tmp/o.log || how="DID NOT RUN"
  echo "-- whole file $n: $how, $(grep '^test result' /tmp/o.log | cut -c1-60)"; said; sed -n '/^failures:$/,/^test result/p' /tmp/o.log | grep '^    marked' | sort -u
done
echo "== whole file: $kills kills of 10"
