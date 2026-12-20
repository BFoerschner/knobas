#!/usr/bin/env bash
# #3118: what the read of a kept item costs, and by which plan, in the five states and both plan modes, at 4,000 and at
# 40,000 items. First as it is, then with each id looked up by itself. Counts of buffers, so the two sizes run side by side.
set -uo pipefail
export CARGO_TERM_COLOR=never CARGO_INCREMENTAL=0
unset RUSTUP_TOOLCHAIN
ulimit -n "$(ulimit -Hn)"
T=crates/knobas-search/tests/it/coverage_looks.rs C=crates/knobas-search/src/coverage.rs
python3 -I - <<'PY' || exit 1
T='crates/knobas-search/tests/it/coverage_looks.rs'; s=open(T).read()
def sub(a,b):
    global s
    assert s.count(a)==1,(a,s.count(a)); s=s.replace(a,b)
sub('''                    println!("{line}");
                    if buffers > most''','''                    println!("{line}");
                    if added > 0 {
                        let (ids, kinds, hidden) = (owned(sources), owned(kinds), owned(&["commit"]));
                        let plans = testing::coverage_look_plans(&one, &ids, &kinds, &hidden, &vouched, cache).await.unwrap();
                        println!("PLAN {} {state}, {mode}: {added}\\n{}", sources[0], plans[2]);
                    }
                    if buffers > most''')
i=s.index('#[tokio::test]\nasync fn a_live_item_behind_the_withdrawn_spares_the_source_the_next_read() {')
body=s[i:]; j=body.index('\n}\n')+3; body=body[:j]
for size in (4_000,40_000):
    b=body.replace('a_live_item_behind_the_withdrawn_spares_the_source_the_next_read',f'plans_at_{size}').replace('coverage-vouched',f'coverage-plans-{size}').replace('"named", 4_000, 2_000',f'"named", {size}, {size//2}').replace('"nobody", 4_000, 0',f'"nobody", {size}, 0')
    assert str(size) in b; s+='\n'+b
open(T,'w').write(s)
PY
look() {
  cargo test --no-run -p knobas-search --test it > /tmp/build.log 2>&1 || { echo "BUILD FAILED"; grep -A16 '^error' /tmp/build.log | head -120; exit 1; }
  cargo test -p knobas-search --test it -- --nocapture --test-threads=1 --exact coverage_looks::plans_at_4000 > /tmp/a.log 2>&1 & a=$!
  cargo test -p knobas-search --test it -- --nocapture --test-threads=1 --exact coverage_looks::plans_at_40000 > /tmp/b.log 2>&1 & b=$!
  wait $a $b
  for f in a b; do
    echo "== $1, $([ $f = a ] && echo 4,000 || echo 40,000) items"
    grep -oE '^\["[a-z]+"\].*by author (true|false), .*: [0-9]+ buffers of [0-9]+, [0-9]+ for what vouches' /tmp/$f.log | grep -v ' 0 for what' | sed -E 's/ kinds \["process"\]//'
    # one plan of each kind: for `nobody`, by author
    awk '/^PLAN nobody/ { key=$0; show = !(key in seen); seen[key]=1 } /^\[|^PLAN named/ { show=0 } show' /tmp/$f.log | grep -E 'PLAN|Scan|Cond|Filter|Buffers|Heap Fetches|Searches|Rows Removed'
  done
}
look "as it is"
python3 -I - <<'PY' || exit 1
C='crates/knobas-search/src/coverage.rs'; s=open(C).read()
def sub(a,b):
    global s
    assert s.count(a)==1,(a,s.count(a)); s=s.replace(a,b)
sub('macro_rules! coverage_sql {\n    ($only:literal) => {','macro_rules! coverage_sql {\n    ($items:literal) => {')
sub('''  from sync.live_item i
 where i.source_id = any($1)
   and (cardinality($2::text[]) = 0 or i.kind = any($2))
   and i.kind <> all($3::text[])
   and (i.source_id <> all($4::text[]) or nullif(i.author, '') is not null)",
            $only,
            r"
 group by''','''  from ",
            $items,
            r" i
 where i.source_id = any($1)
   and (cardinality($2::text[]) = 0 or i.kind = any($2))
   and i.kind <> all($3::text[])
   and (i.source_id <> all($4::text[]) or nullif(i.author, '') is not null)
 group by''')
sub('const AUTHOR_COVERAGE_SQL: &str = coverage_sql!("");','const AUTHOR_COVERAGE_SQL: &str = coverage_sql!("sync.live_item");')
i=s.index('pub(crate) const VOUCHED_SQL: &str = coverage_sql!('); j=s.index(');\n',i)+3
s=s[:i]+'''pub(crate) const VOUCHED_SQL: &str = coverage_sql!(
    "(select kept.source_id, kept.kind, kept.author, kept.entity_id
          from unnest($5::text[]) v(id)
         cross join lateral (
               select l.source_id, l.kind, l.author, l.entity_id
                 from sync.live_item l
                where l.entity_id = v.id
               offset 0) kept)"
);
'''+s[j:]
open(C,'w').write(s)
PY
look "each id by itself"
