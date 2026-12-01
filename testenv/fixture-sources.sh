#!/usr/bin/env bash
# The fixture adapter installed on the demo profile, with a source of it
# (#2728): what `just fixture-demo` runs before `just demo`, so an adapter's
# page (spec #2719) can be looked at in the running app. No server is needed:
# the fixture makes its data up, and its yard moves with the wall clock.
#
#   testenv/fixture-sources.sh [--second] [--data-dir <dir>]
#   testenv/fixture-sources.sh --stage
#
# The fixture must be built (`just wasm-fixture`, which the recipe runs first
# and which builds only when the fixture is stale). This stages it as a
# release, `target/fixture-demo/fixture.wasm` beside the `knobas-adapter.json`
# that names it, and runs `knobas-app live-sources apply --demo --install
# <that manifest>`: the install goes through the app's own install path, once
# (the same artifact again installs nothing; a rebuilt one updates the install
# in place and keeps its sources), and each source through `crud::add` or
# `crud::update`. Run again, it adds nothing twice.
#
#   fixture-yard   "Harbour yard"   always
#   fixture-quay   "Quay yard"      with --second: a second source for the rail
#
# Both have the yard on (`{"lanes": true}`) and no pinned clock. The app syncs
# them on start, as it does every source. No demo knobas may be running: the
# demo profile's database is one process's at a time. --data-dir puts the
# profile under a scratch directory instead.
#
# --stage stages the release and prints its manifest's path, and does nothing
# else: the speed budgets install it through a running windowless backend's own
# install command into their copy of the scale database
# (testenv/perf/fixture-page.mjs, #2755).

set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/.." && pwd)

say() { echo "fixture-sources: $*"; }
die() { echo "fixture-sources: $*" >&2; exit 1; }

second='' data_dir=() stage=''
while [ $# -gt 0 ]; do
    case $1 in
        --second) second=1; shift ;;
        --stage) stage=1; shift ;;
        --data-dir) data_dir=(--data-dir "${2:?--data-dir needs a directory}"); shift 2 ;;
        '') shift ;;
        *) die "unknown argument '$1' (usage: testenv/fixture-sources.sh [--second] [--data-dir <dir>] | --stage)" ;;
    esac
done

built=$repo/target/wasm32-wasip2/release/knobas_wasm_fixture.wasm
[ -f "$built" ] || die "no fixture at $built: run just wasm-fixture"

# The interface the artifact is built against is the open WIT package's.
interface=$(sed -n 's/^package knobas:adapter@\([0-9.]*\);$/\1/p' \
    "$repo/crates/knobas-wasm-host/wit/adapter.wit")
[ -n "$interface" ] || die "no package version in crates/knobas-wasm-host/wit/adapter.wit"

# The kind and version are the fixture descriptor's, read where they are
# written so a bump there needs nothing here; install refuses a manifest that
# does not match the descriptor, naming the field.
fixture_src=$repo/crates/knobas-wasm-fixture/src/lib.rs
kind=$(sed -n 's/^pub const KIND: &str = "\([^"]*\)";$/\1/p' "$fixture_src")
version=$(sed -n 's/^ *adapter_version: "\([^"]*\)"\.into(),$/\1/p' "$fixture_src")
[ -n "$kind" ] && [ "$(printf '%s\n' "$version" | grep -c .)" = 1 ] ||
    die "no single KIND and adapter_version in crates/knobas-wasm-fixture/src/lib.rs"

release=$repo/target/fixture-demo
mkdir -p "$release"
cp "$built" "$release/fixture.wasm"
sha=$(shasum -a 256 "$release/fixture.wasm" | cut -d' ' -f1)
jq -n --arg kind "$kind" --arg version "$version" --arg interface "$interface" --arg sha "$sha" \
    '{adapter_kind: $kind, adapter_version: $version, interface_version: $interface,
      artifact: {file: "fixture.wasm", sha256: $sha}, hosts: ["{base_url}"]}' \
    >"$release/knobas-adapter.json"
if [ -n "$stage" ]; then
    echo "$release/knobas-adapter.json"
    exit 0
fi

say "building target/debug/knobas-app"
env -C "$repo" env -u RUSTUP_TOOLCHAIN cargo build -p knobas-app --bin knobas-app --quiet

source_json() { # id name
    jq -cn --arg id "$1" --arg name "$2" --arg kind "$kind" \
        '{id: $id, adapter_kind: $kind, display_name: $name, base_url: "https://yard.example",
          auth_kind: "Pat", config: {lanes: true}, secret: {value: "the fixture reads no token"},
          sync_interval_secs: 60, enabled: true}'
}
sources=("$(source_json fixture-yard 'Harbour yard')")
[ -z "$second" ] || sources+=("$(source_json fixture-quay 'Quay yard')")

printf '%s\n' "${sources[@]}" | jq -s . |
    "$repo/target/debug/knobas-app" live-sources apply --demo "${data_dir[@]}" \
        --install "$release/knobas-adapter.json"
