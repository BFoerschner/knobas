#!/usr/bin/env bash
# The whole `just check` as check.yml runs it, with the recorder of #3172's servers beside it.
set -uo pipefail
echo "== just check on $(git cat-file commit HEAD | sed -n 's/^parent //p')"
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
bash /tmp/3172-servers.sh /tmp/servers.txt & waiter=$!
just check; code=$?
sleep 2; kill "$waiter"
echo "== servers and segments at one time, and starts tried again"; cat /tmp/servers.txt; echo "== servers end"
echo "== exit $code"; exit $code
