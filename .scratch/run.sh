#!/usr/bin/env bash
# #3267: the test as it was and as it is, ten times each in turn, against one live TeamCity on this runner. It writes to
# scratch databases alone. The accounts and tokens are the seed's throwaway ones (testenv/README.md), and none is printed.
set -uo pipefail
export CARGO_TERM_COLOR=never CARGO_INCREMENTAL=0 TMPDIR=/tmp
unset RUSTUP_TOOLCHAIN
BASE=356622c7b
T=teamcity_s_builds_are_its_runs_on_the_inbox_the_signals_and_the_proposals
git fetch -q --depth 1 origin probe-round-28 || exit 1
git show FETCH_HEAD:crates/knobas-app/tests/teamcity_seeded_live.rs > crates/knobas-app/tests/teamcity_seeded_live_old.rs || exit 1
echo "== the old test is of $(git rev-parse --short=9 FETCH_HEAD), wanted $BASE"; git diff --no-index --stat crates/knobas-app/tests/teamcity_seeded_live_old.rs crates/knobas-app/tests/teamcity_seeded_live.rs
cargo test --no-run -p knobas-app --test teamcity_seeded_live --test teamcity_seeded_live_old > /tmp/b.log 2>&1 || { echo "BUILD FAILED"; grep -A16 '^error' /tmp/b.log | head -100; exit 1; }
cat > /tmp/rounds.sh <<'IN'
set -uo pipefail
. testenv/live-lib.sh
live_session teamcity 3267-ten > /tmp/session.log 2>&1
for i in $(seq 10); do for w in teamcity_seeded_live_old teamcity_seeded_live; do
  cargo test -p knobas-app --test $w -- --ignored --nocapture --exact "$T" > /tmp/r.log 2>&1; code=$?
  echo "$w $i: exit $code; $(grep -aoE 'jira:PAY-231 has [0-9]+ proposals|fixture build [0-9]+ proposes .*' /tmp/r.log | head -1 | cut -c1-300)" | tee -a /tmp/all
done; done
IN
T=$T bash /tmp/rounds.sh; code=$?
[ -s /tmp/all ] || { echo "NO ROUND RAN, exit $code"; grep -viE 'token|password|api_key' /tmp/session.log | tail -30 | cut -c1-200; exit 1; }
old=$(grep -c '^teamcity_seeded_live_old .*exit [1-9]' /tmp/all); new=$(grep -c '^teamcity_seeded_live .*exit [1-9]' /tmp/all); n=$(grep -c '^teamcity_seeded_live ' /tmp/all)
echo "== red of $n: as it was $old, as it is $new"
[ "$new" = 0 ] && [ "$n" = 10 ]
