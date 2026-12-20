#!/usr/bin/env bash
# #3192: the two tests on servers of their own, with their file five times; and what they were open to, staged: somebody older in another database and a
# snapshot here when the last vacuum begins. On one shared server the assert goes red, so the stage shows what the move takes away.
set -uo pipefail
echo "== commit"; git --no-pager log -1 --format='%H %P %s'
export CARGO_TERM_COLOR=never
build() { cargo test -p knobas-sync --test it --no-run > /tmp/build.log 2>&1 || { echo "== DOES NOT BUILD"; grep -vE '^ *(Compiling|Downloading|Downloaded) ' /tmp/build.log; exit 1; }; }
build; bad=0
for n in 1 2 3 4 5; do
  cargo test -p knobas-sync --test it -- expired_rows marked_pages > /tmp/o.log 2>&1 || bad=1
  echo "== time $n"; grep -E '^test .* FAILED|^test result|^test_util: attempt' /tmp/o.log; sed -n '/^failures:$/,$p' /tmp/o.log
done
python3 - <<'PY' || exit 1
p = "crates/knobas-sync/tests/it/expired_rows.rs"
s = open(p).read()
i = s.index("async fn what_a_pass_deleted_is_vacuumed_once_it_is_a_fiftieth")
a = "    // It ends, and the next pass, which deletes nothing, vacuums once more. The\n"
j = s.index(a, i)
# the older one has to be there before the deletes, so it is opened where the test's own transaction is
b = "    let mut run = f.pool.begin().await.unwrap();\n"
k = s.index(b, i); assert k < j
s = s[:k] + '''    let mut older = f.connector.with_database("postgres").connect().await.unwrap();
    sqlx::raw_sql("create table public.t (a int); ").execute(&mut older).await.unwrap();
    sqlx::raw_sql("begin; insert into public.t values (1)").execute(&mut older).await.unwrap();
''' + s[k:]
j = s.index(a, i)
s = s[:j] + '''    let mut worker = f.connector.connect().await.unwrap();
    sqlx::raw_sql("begin isolation level repeatable read; select 1 from knobas.entity limit 1").execute(&mut worker).await.unwrap();
''' + s[j:]
open(p, "w").write(s)
PY
build
cargo test -p knobas-sync --test it -- --exact expired_rows::what_a_pass_deleted_is_vacuumed_once_it_is_a_fiftieth > /tmp/o.log 2>&1 && bad=1
echo "== staged with both, red expected"; grep -E '^test result|^  left|^ right|panicked' /tmp/o.log | cut -c1-200; grep -q '^ right: (3, 0)' /tmp/o.log || bad=1
echo "== bad $bad"; exit $bad
