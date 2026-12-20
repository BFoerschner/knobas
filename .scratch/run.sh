#!/usr/bin/env bash
# #3249: does a source added again over its items lose a live one at its second run? Red means yes. Beside it, what the
# Jira adapter says at that run: a test for this run alone, green if the issue reads the adapter right.
set -uo pipefail
export CARGO_TERM_COLOR=never CARGO_INCREMENTAL=0
unset RUSTUP_TOOLCHAIN
ulimit -n "$(ulimit -Hn)"
python3 -I - <<'PY' || exit 1
p='crates/knobas-source-jira/src/sync.rs'; s=open(p).read()
a='''    /// Within the day the source syncs as usual, and the walk is not made on
    /// every run.
'''
assert s.count(a)==1
open(p,'w').write(s.replace(a,'''    #[tokio::test]
    async fn scratch_a_first_run_that_meets_nothing_leaves_the_second_nothing_to_ask() {
        let mut api = FakeApi { issues: five_issues(), ..FakeApi::default() };
        for key in ["PAY-219", "PAY-228", "PAY-231", "PAY-236", "OPS-77"] {
            api.indexed_as.insert(key, None);
        }
        let (handed, first) = keys_of(&api, &pay(), None).await;
        assert!(handed.is_empty());
        println!("SCRATCH the first position: {first}");
        api.indexed_as.clear();
        api.indexed_as.insert("PAY-228", None);
        api.asked_by_key();
        let (handed, whole, _) = run_at(&api, &pay(), 1, &first).await;
        println!("SCRATCH the second run hands {handed:?}, says whole: {whole}, asked Jira by key for {:?}", api.asked_by_key());
        assert!(whole && !handed.contains(&"PAY-228".to_owned()));
    }

'''+a))
PY
cargo test --no-run -p knobas-sync -p knobas-source-jira > /tmp/b.log 2>&1 || { echo "BUILD FAILED"; grep -A16 '^error' /tmp/b.log | head -200; exit 1; }
cargo test -p knobas-source-jira --lib -- --nocapture scratch_ > /tmp/j.log 2>&1 & jira=$!
cargo test --no-fail-fast -p knobas-sync --test it -- tombstone_hold > /tmp/t.log 2>&1; code=$?
wait $jira; echo "jira: exit $?"; grep -aE '^SCRATCH|^test .*scratch|panicked' /tmp/j.log
grep -aE '^test .*(added_again|FAILED)|^test result' /tmp/t.log | sort -u; grep -a -A4 panicked /tmp/t.log | cut -c1-300; echo "the engine: exit $code"
exit $code
