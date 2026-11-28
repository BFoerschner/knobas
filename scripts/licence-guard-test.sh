#!/usr/bin/env bash
# `scripts/licence-guard.py`'s own test (#2642), run by `just witness-unit`.
# Against fixture `cargo metadata` and `package-lock.json` files, so it runs
# no cargo and needs nothing but python3:
#
# 1. A GPL-family licence fails, wherever it is: a crate, an npm dependency,
#    an npm devDependency, behind AND, with a GCC exception, as LGPL or AGPL;
#    so does an expression that doesn't parse, whatever its first licence.
# 2. A choice that includes a licence outside the family passes: `MIT OR
#    GPL-3.0`, Cargo's `Apache-2.0/GPL-2.0`, a parenthesised OR under AND.
# 3. A package naming no licence fails until a `clarify` line names it; an
#    `allow` line passes a GPL package; a line nothing needs fails.
# 4. The repository's own lockfiles pass the real guard (npm only: cargo
#    metadata is the gate's `licences` recipe).
set -uo pipefail # no -e: a failed check is counted, and the run goes on
here=$(cd "$(dirname "$0")" && pwd)
guard="$here/licence-guard.py"
scratch=$(mktemp -d "${TMPDIR:-/tmp}/knobas-licence-guard-check.XXXXXX")
trap 'rm -rf "$scratch"' EXIT
fails=0
check() { # check <name> <actual> <expected>
    if [ "$2" = "$3" ]; then echo "ok: $1"; else echo "FAIL: $1: got '$2', want '$3'" >&2; fails=$((fails + 1)); fi
}
contains() { # contains <name> <haystack> <needle>
    case $2 in *"$3"*) echo "ok: $1" ;; *) echo "FAIL: $1: '$3' not in '$2'" >&2; fails=$((fails + 1)) ;; esac
}

# cargo <licence>: a metadata file with the workspace member and one crate.
cargo() {
    python3 -I - "$scratch/meta.json" "$1" <<'EOF'
import json, sys
licence = json.loads(sys.argv[2])
json.dump({"workspace_members": ["ws 0.1.0"], "packages": [
    {"id": "ws 0.1.0", "name": "knobas-ws", "version": "0.1.0", "license": "GPL-3.0"},
    {"id": "dep 1.0.0", "name": "dep", "version": "1.0.0", "license": licence},
]}, open(sys.argv[1], "w"))
EOF
}
# npm <licence> [dev]: a lockfile with one package.
npm() {
    python3 -I - "$scratch/lock.json" "$1" "${2:-}" <<'EOF'
import json, sys
package = {"version": "2.0.0"}
licence = json.loads(sys.argv[2])
if licence is not None:
    package["license"] = licence
if sys.argv[3]:
    package["dev"] = True
json.dump({"lockfileVersion": 3, "packages": {"": {"name": "app"}, "node_modules/pkg": package}},
          open(sys.argv[1], "w"))
EOF
}
: > "$scratch/allow.txt"
run() { # run <ecosystem> -> "<exit> <output>"
    local out status
    out=$(KNOBAS_LICENCE_CARGO_METADATA="$scratch/meta.json" KNOBAS_LICENCE_NPM_LOCK="$scratch/lock.json" \
        KNOBAS_LICENCE_ALLOW="$scratch/allow.txt" python3 -I "$guard" "$1" 2>&1)
    status=$?
    printf '%s %s' "$status" "$out"
}
status() { # status <ecosystem> -> the guard's exit status alone
    local got
    got=$(run "$1")
    printf '%s' "${got%% *}"
}

# 1. Red.
for licence in GPL-3.0 GPL-2.0-or-later LGPL-2.1+ AGPL-3.0-only "MIT AND LGPL-2.1" \
    "GPL-3.0-or-later WITH GCC-exception-3.1" "(Apache-2.0 OR MIT) AND GPL-2.0" \
    "MIT GPL-3.0" "MIT) OR (GPL-2.0" "(MIT" "MIT OR" "MIT WITH"; do
    cargo "\"$licence\""
    got=$(run cargo)
    check "crate under '$licence' fails" "${got%% *}" 1
    contains "crate under '$licence' is named" "$got" "cargo dep@1.0.0 is $licence"
done
npm '"GPL-3.0"'
got=$(run npm)
check "npm dependency under GPL-3.0 fails" "${got%% *}" 1
contains "npm dependency is named" "$got" "npm pkg@2.0.0 is GPL-3.0"
npm '"LGPL-3.0"' dev
check "npm devDependency under LGPL-3.0 fails" "$(status npm)" 1
npm '{"type": "GPL-2.0"}'
check "npm licence object under GPL-2.0 fails" "$(status npm)" 1

# 2. Green.
for licence in MIT "MIT OR GPL-3.0" "Apache-2.0/GPL-2.0" "MIT OR Apache-2.0 OR LGPL-2.1-or-later" \
    "(Apache-2.0 OR GPL-2.0) AND MIT" "MPL-2.0" "Apache-2.0 WITH LLVM-exception"; do
    cargo "\"$licence\""
    check "crate under '$licence' passes" "$(status cargo)" 0
done
cargo '"MIT"'
contains "the workspace's own crates are not read" "$(run cargo)" "ok, no GPL"

# 3. Missing licences and the allow file.
npm null
got=$(run npm)
check "npm package naming no licence fails" "${got%% *}" 1
contains "it says how to clarify it" "$got" "clarify npm pkg@2.0.0 <spdx>"
echo "clarify npm pkg@2.0.0 MIT  # its LICENSE file" > "$scratch/allow.txt"
check "a clarify line passes it" "$(status npm)" 0
echo "clarify npm pkg@2.0.0 GPL-3.0  # its COPYING file" > "$scratch/allow.txt"
check "a clarify line naming GPL fails it" "$(status npm)" 1
npm '"GPL-3.0"'
echo "allow npm pkg@2.0.0  # Björn, some day" > "$scratch/allow.txt"
check "an allow line passes a GPL package" "$(status npm)" 0
npm '"MIT"'
got=$(run npm)
check "an allow line nothing needs fails" "${got%% *}" 1
contains "it says to remove the line" "$got" "no longer needs it"
echo "allow npm pkg" > "$scratch/allow.txt"
check "a malformed line fails" "$(status npm)" 1

# 4. The tree's own npm lockfile and allow file.
out=$(python3 -I "$guard" npm 2>&1)
check "the repository's package-lock.json passes" "$?" 0
contains "and says so" "$out" "ok, no GPL"

if [ "$fails" -ne 0 ]; then
    echo "licence-guard-test: $fails failed" >&2
    exit 1
fi
echo "licence-guard-test: ok"
