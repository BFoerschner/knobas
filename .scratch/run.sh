#!/usr/bin/env bash
# One part of `just check` on macOS, with the recipes that commit's own justfile names. The four parts together are the
# whole of it. `just check` stops a half at its first red; here the other recipes still run, so one run shows every red.
# Lint and test are one half there and two parts here: they share no build output.
set -uo pipefail
part=$1; out=$PWD/.scratch/out; mkdir -p "$out"; log=$out/$part.log
cargo_recipes=$(sed -n 's/^    cargo_recipes=(\(.*\))$/\1/p' justfile)
script_recipes=$(sed -n 's/^script_recipes := "\(.*\)"$/\1/p' justfile)
# A recipe added to `check` since must not be left out in silence.
[ "$cargo_recipes" = "fmt licences clippy clippy-libs test-build ipc-mirror test" ] || { echo "check's cargo recipes are now: $cargo_recipes"; exit 1; }
grep -q '^    run_half front "$front_log" front; front_pid=$!$' justfile || { echo "check's front half changed"; exit 1; }
case $part in
  front) recipes="front" ;;
  scripts) recipes="$script_recipes" ;;
  cargo-lint) recipes="fmt licences clippy clippy-libs" ;;
  cargo-test) recipes="test-build ipc-mirror test" ;;
  *) echo "no such part: $part"; exit 1 ;;
esac
# The scratch commit's parent is what is tested; a shallow checkout knows it by name alone.
echo "== $part on $(git cat-file commit HEAD | sed -n 's/^parent //p'): $recipes"
[ ! -f .scratch/over.txt ] || cat .scratch/over.txt
echo "bash $BASH_VERSION, $(just --version), node $(node --version), $(rustc --version)"

cat > /tmp/3172-servers.sh <<'SERVERS'
#!/usr/bin/env bash
# #3172: beside a running `just test`, what the ninth ruling asks of a full gate: the most servers and shared memory segments at one time, and every
# start of a test's own server that was tried again (a green gate throws its tests' output away).
# Start it before the gate, in the background: bash 3172-servers.sh /tmp/servers.txt & . Stop it by its pid after the gate.
out=${1:?a file}; all=0; own=0; seg=0; looks=0; seen=no; : > "$out.tries"
while :; do
  ps ax -ww -o command= 2>/dev/null | grep -v grep | grep 'postgres.* -D ' |
    sed -E 's/.* -D "?([^ "]+).*/\1/' | sort -u > "$out.now"   # by data folder: a server's new child still has its command line
  n=$(wc -l < "$out.now" | tr -d ' '); [ "$n" -gt "$all" ] && all=$n
  n=$(grep -c 'knobas-test-[0-9]*-own-' "$out.now"); [ "$n" -gt "$own" ] && own=$n
  n=$(ipcs -m | grep -c '0x'); [ "$n" -gt "$seg" ] && seg=$n
  for log in "${TMPDIR:-/tmp}"/knobas-gate.*/out/*.log; do
    [ -f "$log" ] && grep -q 'marked_pages::' "$log" 2>/dev/null || continue
    seen=yes; grep -h '^test_util: attempt' "$log" 2>/dev/null
  done > "$out.said"; grep -q . "$out.said" && { cat "$out.said" "$out.tries" | sort -u > "$out.x"; mv "$out.x" "$out.tries"; }
  ls "${TMPDIR:-/tmp}"/knobas-gate.*/out/*.log > /dev/null 2>&1 && grep -ql 'marked_pages::' "${TMPDIR:-/tmp}"/knobas-gate.*/out/*.log 2>/dev/null && seen=yes
  looks=$((looks+1))
  { echo "looks $looks; saw the output of the new tests: $seen"; echo "most servers at one time: $all, of them a test's own: $own; most shared memory segments: $seg"; echo "starts of a test's own server tried again: $(wc -l < "$out.tries" | tr -d ' ')"; cat "$out.tries"; } > "$out.new" && mv "$out.new" "$out"
  sleep 0.5
done
SERVERS
waiter=
[ "$part" != cargo-test ] || { bash /tmp/3172-servers.sh /tmp/servers.txt & waiter=$!; }
SECONDS=0; status=0; red=
[ "$part" != scripts ] || python3 -I scripts/doc-lists.py || { status=1; red="doc-lists"; }
# What the tests hold: shared memory segments (macOS allows 32 in all), the disk and the load, once a minute.
( while sleep 60; do
    printf '%s segments %s, data disk free %s, load %s\n' "$(date -u +%H:%M)" "$(ipcs -m | grep -c '^m ')" \
      "$(df -h /System/Volumes/Data | awk 'END { print $4 }')" "$(sysctl -n vm.loadavg)"
  done ) > "$out/$part-machine.txt" 2>&1 & watcher=$!
: > "$log"
for r in $recipes; do
  start=$SECONDS; code=0
  just "$r" >> "$log" 2>&1 || code=$?
  echo "step: $r $((SECONDS - start)) s, exit $code" | tee -a "$log"
  [ "$code" = 0 ] || { [ "$status" != 0 ] || status=$code; red="$red $r"; }
done
kill "$watcher" 2> /dev/null
[ -z "$waiter" ] || { sleep 2; kill "$waiter"; echo "== servers and segments at one time, and starts tried again"; cat /tmp/servers.txt; echo "== servers end"; }

[ "$status" = 0 ] || { echo "----- $part -----"; cat "$log"; echo "----- end of $part -----"; }
echo "== $part, the result"
echo "check: $part: exit $status after $SECONDS s${red:+, red:$red}"
case $part in
  front) grep -E 'svelte-check found|COMPLETED [0-9]+ FILES|Test Files|^ *.*Tests  |built in' "$log" || true ;;
  cargo-test)
    awk '/^test: (ok|FAILED)  / { n++; for (i = 1; i < NF; i++) {
           if ($(i+1) == "passed;") p += $i
           if ($(i+1) == "failed;") f += $i
           if ($(i+1) == "ignored;") g += $i } }
         END { printf "  %d test binaries and doc-test crates: %d passed, %d failed, %d ignored\n", n, p, f, g }' "$log"
    grep -E '^test: FAILED|^test: (build|run) |^  +[0-9.]+ s ' "$log" || true ;;
esac
sort -t' ' -k3,3n "$out/$part-machine.txt" | tail -1 | sed 's/^/  most segments: /'
df -h /System/Volumes/Data | tail -1
exit "$status"
