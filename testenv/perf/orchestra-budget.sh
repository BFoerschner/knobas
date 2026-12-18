#!/usr/bin/env bash
# The Orchestra open budget (spec #3047, #3048; testenv/perf/README.md, *The Orchestra places*): `just open-budget
# --orchestra` runs this. It opens the Orchestra places alone, at 1x, 4x and 6x, on a mirror the size of a real server's,
# with every read of the source held, against the `orchestra` lines of `budget-open.json`.
#
#   testenv/perf/orchestra-budget.sh [--throttle 1,4,6] [--only a,b] [--rounds first,return,synced] [--out <dir>]
#                                    [--hold <ms>] [--backend <headless_ipc>] [--up]
#
# 1. The profile: the demo profile filled from the adapter's mirror sample at the pin `testenv/orchestra-sample.sh`
#    names (fetched there once), its processes, traces and messages multiplied to the server's counts in the sample's
#    `counts.json` (`orchestra-mirror.mjs`), and the pinned release installed, as `just orchestra-demo` does. The source
#    `orchestra-sample` points at the stand-in. Made once per pin, multiplier, stand-in port and newest migration under
#    target/orchestra-budget/ (some minutes), and each run starts on a clone of it, so nothing a run does stays.
# 2. The stand-in (`standin-hold.mjs`) on 127.0.0.1:$KNOBAS_ORCHESTRA_STANDIN_PORT (3911): every request the source
#    sends is recorded and held --hold ms (30 s), then closed with no answer, so no read lands during a run.
# 3. The windowless backend (examples/headless_ipc.rs, a release build, built here when --backend names none) on the
#    clone, on 127.0.0.1:$KNOBAS_ORCHESTRA_BACKEND_PORT (5431), and the app built as the probes measure it. The page
#    reaches the backend over 16 lanes from $KNOBAS_ORCHESTRA_LANES_PORT (5440, `ipc-lanes.mjs`,
#    `?fake-real-lanes=16`): headless Chrome opens six connections a port, and six held reads would hold every later
#    call of the page behind them, which Tauri's IPC never does.
# 4. `open.mjs --set orchestra --lines orchestra --standin <url>`: each place pressed at each throttle; the transcript
#    says, for each round, how many requests reached the stand-in between the press and the useful frame. A place over
#    its line fails the run unless its line names an owner (`owed`, `open-check.mjs`).
#
# --up  steps 1 to 3 only, the app served on $KNOBAS_PERF_PORT (5362) until Ctrl-C, for finding a place's selectors.
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
throttle=1,4,6 only="" rounds=first,return,synced out="" hold=30000 backend="" up=""
while [ $# -gt 0 ]; do
  case $1 in
    --throttle) throttle=$2; shift 2 ;;
    --only) only=$2; shift 2 ;;
    --rounds) rounds=$2; shift 2 ;;
    --out) out=$2; shift 2 ;;
    --hold) hold=$2; shift 2 ;;
    --backend) backend=$2; shift 2 ;;
    --up) up=1; shift ;;
    *) sed -n '2,25p' "$0" | sed 's/^# \{0,1\}//'; exit 2 ;;
  esac
done
standin_port=${KNOBAS_ORCHESTRA_STANDIN_PORT:-3911}
backend_port=${KNOBAS_ORCHESTRA_BACKEND_PORT:-5431}
lanes_port=${KNOBAS_ORCHESTRA_LANES_PORT:-5440}
app_port=${KNOBAS_PERF_PORT:-5362}
say() { echo "orchestra-budget: $*"; }
die() { echo "orchestra-budget: $*" >&2; exit 1; }
for p in "$standin_port" "$backend_port" "$app_port" $(seq "$lanes_port" $((lanes_port + 15))); do
  ! nc -z 127.0.0.1 "$p" 2>/dev/null || die "something already answers on 127.0.0.1:$p: quit it first"
done
out=${out:-$(mktemp -d "${TMPDIR:-/tmp}/knobas-orchestra-budget.XXXXXX")}
mkdir -p "$out"

if [ -z "$backend" ]; then
  backend=$root/target/release/examples/headless_ipc
  say "building the release backend"
  env -C "$root" env -u RUSTUP_TOOLCHAIN cargo build --release -p knobas-app --features test-util --example headless_ipc --quiet ||
    die "the build failed"
fi

# 1. The profile, made once.
sample=$("$root/testenv/orchestra-sample.sh" --fetch | tail -1) || die "could not fetch the sample"
release=$(dirname "$sample")/release
pin=$(cat "$(dirname "$sample")/PIN")
# The newest migration too: a profile made before it would be migrated again at every run's start.
key=$( { echo "$pin $standin_port"; find "$root/crates/knobas-db/migrations" -name '*.sql' -exec basename {} \; | sort | tail -1; cat "$here/orchestra-mirror.mjs"; } | shasum | cut -c1-12)
cache=$root/target/orchestra-budget
made=$cache/profile-$key
if [ ! -f "$made/MADE" ]; then
  say "making the profile (once for this pin, multiplier and port; some minutes)"
  rm -rf "$cache"
  mkdir -p "$cache"
  node "$here/orchestra-mirror.mjs" "$sample" "$cache/mirror" || die "could not multiply the sample"
  # Only a debug build adds a live source to the demo profile (`live-sources`, P13), as `just orchestra-demo` builds it.
  env -C "$root" env -u RUSTUP_TOOLCHAIN cargo build -p knobas-app --bin knobas-app --quiet || die "the build failed"
  jq -cn --arg url "http://127.0.0.1:$standin_port" \
    '[{id: "orchestra-sample", adapter_kind: "orchestra", display_name: "Orchestra sample",
       base_url: $url, auth_kind: "UserPassword",
       config: {username: "sample", messages_kept: "every_process"},
       secret: {value: "the stand-in answers nothing"},
       sync_interval_secs: 3600, sync_by_hand: true, enabled: true}]' |
    "$root/target/debug/knobas-app" live-sources apply --demo --data-dir "$made" \
      --install "$release/knobas-adapter.json" --mirror-sample orchestra-sample "$cache/mirror" ||
    die "could not fill the profile"
  rm -rf "$cache/mirror"
  date -u +%FT%TZ > "$made/MADE"
fi
rm -rf "$out/profile"
cp -cR "$made" "$out/profile" || die "could not clone the profile"

stand=0 back=0 lanes=0
# shellcheck disable=SC2329 # the trap's
stop() {
  [ "$lanes" = 0 ] || kill "$lanes" 2>/dev/null
  [ "$back" = 0 ] || { curl -fsS -X POST "http://127.0.0.1:$backend_port/quit" >/dev/null 2>&1; for _ in $(seq 1 100); do kill -0 "$back" 2>/dev/null || break; sleep 0.2; done; kill "$back" 2>/dev/null; }
  [ "$stand" = 0 ] || kill "$stand" 2>/dev/null
  return 0
}
trap stop EXIT
trap 'exit 130' INT TERM

# 2. The stand-in.
node "$here/standin-hold.mjs" --port "$standin_port" --hold "$hold" --log "$out/standin.jsonl" > "$out/standin.log" 2>&1 &
stand=$!
# 3. The backend: a release build checks for an update a minute after it starts unless told not to (ADR-0052).
KNOBAS_UPDATE=off "$backend" --data-dir "$out/profile" --port "$backend_port" --timings "$out/ipc.jsonl" > "$out/backend.log" 2>&1 &
back=$!
for _ in $(seq 1 600); do
  curl -fsS -o /dev/null -X POST -H 'content-type: application/json' -d '{"cmd":"sync_status","args":{}}' "http://127.0.0.1:$backend_port/invoke" 2>/dev/null && break
  kill -0 "$back" 2>/dev/null || { tail -20 "$out/backend.log" >&2; die "the backend stopped"; }
  sleep 0.5
done
node "$here/ipc-lanes.mjs" --to "$backend_port" --from "$lanes_port" --count 16 > "$out/lanes.log" 2>&1 &
lanes=$!
say "backend on $backend_port over $out/profile, its lanes from $lanes_port, the stand-in on $standin_port"
KNOBAS_PERF=1 "$root/testenv/ui-checks/build-app.sh" "$root" "$out/app" || die "the app did not build"
url="http://127.0.0.1:$app_port/?fake-ipc&fake-hooks&fake-real=$lanes_port&fake-real-lanes=16#/time"
if [ -n "$up" ]; then
  say "the app: $url (Ctrl-C stops it all)"
  "$root/testenv/ui-checks/with-built.sh" "$out/app" "$app_port" bash -c 'while :; do sleep 3600; done'
  exit 0
fi

# 4. The places.
"$root/testenv/ui-checks/with-built.sh" "$out/app" "$app_port" node "$here/open.mjs" --app "$url" --out "$out/open.json" \
  --set orchestra --throttle "$throttle" --rounds "$rounds" ${only:+--only "$only"} --standin "http://127.0.0.1:$standin_port" \
  --max-minutes $((30 * $(echo "$throttle" | tr ',' '\n' | grep -c .))) --check "$here/budget-open.json" --lines orchestra
status=$?
total=$(wc -l < "$out/standin.jsonl" 2>/dev/null | tr -d ' ')
say "the stand-in was sent ${total:-0} requests over the run and answered none"
say "results in $out"
exit $status
