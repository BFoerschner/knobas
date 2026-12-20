#!/usr/bin/env bash
# #3172: the new tests eighty times on this runner, one of six, as `just test` runs them: the binary itself from the crate's folder, four test threads, one separate test server a run. Ends red if one repetition is red, didn't run, or had another number of tests.
set -uo pipefail
TIMES=80
echo "== commit"; git --no-pager log -1 --format='%H %P %s'
echo "== patched: $(git status --porcelain -- crates | wc -l) files, and against the parent commit $(git fetch -q --depth=2 origin "$(git rev-parse HEAD)" && git diff --name-only HEAD^ -- crates Cargo.toml Cargo.lock | wc -l) files of the code"
export CARGO_TERM_COLOR=never
build() { env -u RUSTUP_TOOLCHAIN cargo "$@" > /tmp/build.json 2> /tmp/build.log || { echo "== DOES NOT BUILD: cargo $*"; grep -vE '^ *(Compiling|Downloading|Downloaded) ' /tmp/build.log; exit 1; }; }
build test -p knobas-sync --test it --no-run --message-format=json-render-diagnostics
exe=$(jq -r 'select(.executable != null and .target.name == "it" and .profile.test == true) | .executable' /tmp/build.json)
build build -p knobas-db --features test-util --bin knobas-test-server --message-format=json-render-diagnostics
server=$(jq -r 'select(.executable != null and .target.name == "knobas-test-server") | .executable' /tmp/build.json)
[ -x "$exe" ] && [ -x "$server" ] || { echo "== no binary: '$exe' '$server'"; exit 1; }
want=$(grep -c '^#\[tokio::test' crates/knobas-sync/tests/it/marked_pages.rs)
echo "== $exe, $want tests in the file"
export RUST_TEST_THREADS=4
tries=0; ran=0; red=0; : > /tmp/counts; : > /tmp/names; begun=$SECONDS
for n in $(seq $TIMES); do
  d=$(mktemp -d /tmp/knobas-gate.XXXXXX); mkfifo "$d/stdin"
  "$server" < "$d/stdin" > "$d/url" 2> "$d/server.log" & pid=$!
  exec 3> "$d/stdin"; url=
  until read -r url 2>/dev/null < "$d/url" && [ -n "$url" ]; do
    kill -0 $pid 2>/dev/null || { echo "-- time $n: the test server ended"; tail -20 "$d/server.log"; break; }
    sleep 0.1
  done
  if [ -n "$url" ]; then
    code=0; ( cd crates/knobas-sync && KNOBAS_TEST_DB_URL=$url exec "$exe" marked_pages </dev/null ) > /tmp/o.log 2>&1 || code=$?
    k=$(grep -c '^test_util: attempt .* at a server of its own failed' /tmp/o.log); tries=$((tries+k)); [ "$k" = 0 ] || { echo "-- time $n: $k starts tried again"; grep '^test_util: attempt' /tmp/o.log | cut -c1-300; }
    line=$(grep '^test result' /tmp/o.log); passed=$(sed -n 's/^test result: [A-Za-z]*\. \([0-9]*\) passed.*/\1/p' <<<"$line"); failed=$(sed -n 's/.*; \([0-9]*\) failed;.*/\1/p' <<<"$line")
    [ -n "$line" ] && ran=$((ran+1)); echo "$(( ${passed:-0} + ${failed:-0} ))" >> /tmp/counts
    if [ $code != 0 ] || [ "${passed:-0}" != "$want" ]; then
      red=$((red+1)); echo "-- time $n RED, exit $code: $line"; grep -E '^test .* FAILED' /tmp/o.log | tee -a /tmp/names
      sed -n '/^failures:$/,$p' /tmp/o.log; [ -n "$line" ] || tail -60 /tmp/o.log
    fi
  else red=$((red+1)); fi
  exec 3>&-; wait $pid; rm -rf "$d"
done
echo "== tests a repetition, and how many had so many"; sort /tmp/counts | uniq -c
echo "== by test"; sort /tmp/names | uniq -c
echo "== starts tried again: $tries"
echo "== ran $ran of $TIMES, red $red, in $((SECONDS-begun)) s"
[ $red = 0 ] && [ $ran = $TIMES ] && [ "$(sort -u /tmp/counts)" = "$want" ]
