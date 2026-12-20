#!/usr/bin/env bash
# The whole `just check` as check.yml runs it, with the recorder of #3172's waits beside it.
set -uo pipefail
echo "== just check on $(git cat-file commit HEAD | sed -n 's/^parent //p')"
cat > /tmp/3172-waits.sh <<'WAITS'
#!/usr/bin/env bash
# #3172: beside a running `just test`, keep what the new tests say of their waits: a green gate throws its tests' output away.
# Start it before the gate, in the background: bash 3172-waits.sh /tmp/waits.txt & . Stop it by its pid after the gate.
# At the end the file has every wait of 10 s and more and every setup in more than one round. The first line shows that it saw the test binary's output at all.
out=${1:?a file}; seen=; : > "$out"
while :; do
  for log in "${TMPDIR:-/tmp}"/knobas-gate.*/out/*.log; do
    [ -f "$log" ] && grep -q 'marked_pages::' "$log" 2>/dev/null || continue
    [ -n "$seen" ] || { seen=1; echo "saw the output of the new tests" >> "$out"; }
    grep -h '^SAID' "$log" 2>/dev/null
  done | sort -u > "$out.now"
  cat "$out" "$out.now" | awk '!had[$0]++' > "$out.all" && mv "$out.all" "$out"
  grep -qE '^(SAID|saw)' "$out" && seen=1
  sleep 1
done
WAITS
bash /tmp/3172-waits.sh /tmp/waits.txt & waiter=$!
just check; code=$?
sleep 2; kill "$waiter"
echo "== the waits the new tests said (10 s and more), and setups in more than one round"; cat /tmp/waits.txt; echo "== waits end"
echo "== exit $code"; exit $code
