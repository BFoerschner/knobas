#!/usr/bin/env bash
# #3172: the new tests twenty times on this runner, one of four, then each by itself, with a last look at the marks
# in the three tests that end with nothing remembered and don't look. Counts what ran. Red if one isn't green.
set -uo pipefail
echo "== commit"; git --no-pager log -1 --format='%H %P %s'
cat > /tmp/look.py <<'EOF'
p = "crates/knobas-sync/tests/it/marked_pages.rs"
s = open(p).read()
look = '    let after = pages(&f).await;\n    assert!(after.marked == after.all, "a last look: {after:?}");\n'
for name, end in [
    ("a_file_that_can_not_be_marked_costs_one_more_vacuum", "    later.rollback().await.unwrap();\n}\n"),
    ("a_tick_during_the_one_more_try_owes_no_other", "    assert!(!rows.held_back());\n}\n"),
    ("behind_the_deletes_own_vacuum_one_more_is_owed", "    assert!(!rows.held_back());\n}\n"),
]:
    head = f"async fn {name}() {{\n"
    assert s.count(head) == 1, name
    start = s.index(head)
    stop = s.index("\n}\n", start) + 3
    body = s[start:stop]
    assert body.endswith(end), name
    s = s[:start] + body[:-2] + look + "}\n" + s[stop:]
open(p, "w").write(s)
EOF
python3 /tmp/look.py || { echo "== the looks don't apply"; exit 1; }
git --no-pager diff -U0 | grep -E '^[-+@]'
cargo test -p knobas-sync --test it --no-run 2>&1 | grep -E '^error|Executable'; [ "${PIPESTATUS[0]}" = 0 ] || { echo "== does not build"; exit 1; }
want=$(grep -c '^#\[tokio::test' crates/knobas-sync/tests/it/marked_pages.rs)
red=0; : > /tmp/names
saw() { grep -E '^test .* FAILED' /tmp/o.log | tee -a /tmp/names; grep -E 'panicked|Pages \{|^ +left|^ +right|never|is over' /tmp/o.log | cut -c1-240; }
for n in $(seq 20); do
  if cargo test -p knobas-sync --test it -- marked_pages > /tmp/o.log 2>&1 && grep -q "^test result: ok. $want passed" /tmp/o.log; then continue; fi
  red=$((red+1)); echo "-- time $n: $(grep '^test result' /tmp/o.log | cut -c1-60)"; saw
done
echo "== $want tests a time, red $red times of 20"
echo "== each by itself, on a quiet server"
alone=0
for t in $(cargo test -p knobas-sync --test it -- marked_pages --list 2>/dev/null | sed -n 's/: test$//p'); do
  if cargo test -p knobas-sync --test it -- --exact "$t" > /tmp/o.log 2>&1 && grep -q '^test result: ok. 1 passed' /tmp/o.log; then alone=$((alone+1))
  else red=$((red+1)); echo "-- alone"; saw; fi
done
echo "== green alone $alone of $want"
echo "== by test"; sort /tmp/names | uniq -c | sort -rn
echo "== red $red"; [ "$red" = 0 ] && [ "$alone" = "$want" ]
