#!/usr/bin/env bash
# #3195: each mutant must be killed by the tests beside the change. Green first, then one mutation at a time.
set -uo pipefail
export CARGO_TERM_COLOR=never CARGO_INCREMENTAL=0
unset RUSTUP_TOOLCHAIN
ulimit -n "$(ulimit -Hn)"
cargo test --no-run -p knobas-sync > /tmp/build.log 2>&1 || { echo "BUILD FAILED"; grep -A16 '^error' /tmp/build.log | head -300; exit 1; }
cat > /tmp/m.py <<'PY'
import sys
path,a,b=sys.argv[1:4]; s=open(path).read()
if s.count(a)!=1: sys.exit(f"NOT APPLIED: {s.count(a)} of {a!r}")
open(path,'w').write(s.replace(a,b))
PY
L=crates/knobas-sync/src/lib.rs R=crates/knobas-sync/src/refresh.rs
suite() { cargo test --no-fail-fast -p knobas-sync --lib --test it -- tombstone_hold tests::a_kind_with_nothing; }
suite > /tmp/b.log 2>&1 || { echo "BASE RED"; grep -E 'FAILED|panicked' -A12 /tmp/b.log | head -200; exit 1; }
grep '^test result' /tmp/b.log
red=0
mutant() { # <name> <file> <from> <to>
  echo "== $1"
  python3 -I /tmp/m.py "$2" "$3" "$4" || { red=1; return; }
  git diff -U0 -- "$2" | grep '^[-+][^-+]'
  if suite > /tmp/m.log 2>&1; then echo "SURVIVED"; red=1
  elif grep -qE '^error(\[|: could not compile)' /tmp/m.log; then echo "DID NOT COMPILE"; grep -A8 '^error' /tmp/m.log | head -30; red=1
  else grep -E '^test .* FAILED$' /tmp/m.log | sed 's/^/   killed by /'; fi
  git checkout -q -- "$2"
}
mutant "the old count: by the kind the run has written" $L 'committed = live_kinds(pool, &ids).await?;' 'let _ = pool;
            committed = sqlx::query_as::<_, (String, String)>("select entity_id, kind from sync.item where entity_id = any($1)")
                .bind(&ids).fetch_all(&mut **tx).await?.into_iter().collect::<HashMap<_, _>>();'
mutant "the kinds read on the run's own transaction" $L 'committed = live_kinds(pool, &ids).await?;' 'let _ = pool;
            committed = live_kinds(&mut **tx, &ids).await?;'
mutant "an item that was dead has a kind too" $L 'where i.entity_id = any($1) and e.deleted_at is null' 'where i.entity_id = any($1)'
mutant "a walk reads after it wrote" $R '            if let Some(live_before) = live_before
' '            let live_before = match live_before {
                Some(_) => Some(LiveBefore::read(tx, source_id, &handed).await?),
                None => None,
            };
            if let Some(live_before) = live_before
'
mutant "the row counts for itself" $L 'hold.fewer_went(&retired_now(tx, source_id, Before::Committed(pool)).await?)' 'hold.fewer_went(&sqlx::query_as::<_, (String, i64)>("select i.kind, count(*) from sync.item i join knobas.entity e on e.id = i.entity_id where i.source_id = $1 and e.deleted_at = now() group by i.kind")
                        .bind(source_id).fetch_all(&mut **tx).await?.into_iter().map(|(kind, n)| (kind, n as u64)).collect())'
mutant "an item that was not live counts as a page" $L 'for kind in ids.iter().filter_map(|id| kind_of.get(id)) {' 'let page = "page".to_owned();
    for kind in ids.iter().map(|id| kind_of.get(id).unwrap_or(&page)) {'
mutant "a kind with nothing live is held" $L '        live > 0
            && tombstones' '        tombstones'
exit $red
