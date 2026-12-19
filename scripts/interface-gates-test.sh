#!/usr/bin/env bash
# `scripts/interface-gates.py`'s own test (#2968), run by `just witness-unit`:
# in a scratch repository whose tag `v0.1.0` carries `knobas:adapter@1.20.0`
# and three version gates, each case plants one change on top of the tag and
# asks the guard. A refusal must name the constant, so a guard that failed for
# another reason does not pass a red case; the unchanged tree is the control.
# Also `scripts/release-base.sh`, which finds the tag the guard compares with.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
guard=$here/interface-gates.py

scratch=$(mktemp -d "${TMPDIR:-/tmp}/interface-gates-test.XXXXXX")
trap 'rm -rf "$scratch"' EXIT
g() { git -C "$scratch" -c core.excludesFile=/dev/null -c user.name=t -c user.email=t@t "$@"; }
host=$scratch/crates/knobas-wasm-host
mkdir -p "$host/src/family" "$host/wit"
printf '// The world in development.\npackage knobas:adapter@1.20.0;\n' > "$host/wit/adapter.wit"

# gate <NAME> <major> <minor> <patch> [type]: the constant as rustfmt writes it.
gate() {
    printf 'pub(crate) const %s: %s = %s {\n    major: %s,\n    minor: %s,\n    patch: %s,\n};\n' \
        "$1" "${5:-Version}" "${5:-Version}" "$2" "$3" "$4"
}
{ gate INTERFACE_VERSION 1 20 0; gate FAMILIES_FROM 1 8 0; } > "$host/src/lib.rs"
gate READ_FIELD_FROM 1 17 0 crate::Version > "$host/src/source.rs"
gate BELOW_FROM 1 20 0 > "$host/src/family/pages.rs"
g init -q -b main
g add -A
GIT_COMMITTER_DATE="2026-01-01T12:00:00Z" g commit -q -m base
g tag v0.1.0

failures=0
fail() { echo "FAIL: $1" >&2; failures=$((failures + 1)); }
# ask <green|red> <label> [text the output must hold]...: commits what the case
# planted, asks the guard about v0.1.0..HEAD, and puts the tree back.
ask() {
    local want=$1 label=$2 out rc=0 text
    shift 2
    g add -A
    g commit -q --allow-empty -m "$label"
    out=$(env -C "$scratch" python3 -I "$guard" v0.1.0 HEAD 2>&1) || rc=$?
    case $want:$rc in green:0|red:1) ;; *) fail "$label (wanted $want, exit $rc): $out" ;; esac
    for text in "$@"; do
        case $out in *"$text"*) ;; *) fail "$label: the output does not hold '$text': $out" ;; esac
    done
    g reset -q --hard v0.1.0
}
pages=$host/src/family/pages.rs
in_pages=crates/knobas-wasm-host/src/family/pages.rs

ask green "nothing changed since the release" "3 version gates"

gate MARKS_FROM 1 20 0 >> "$pages"
ask red "a new gate on the released minor" MARKS_FROM "$in_pages" 1.20.0 v0.1.0 \
    docs/adapters/reference/interface.md "A minor version only adds"

gate MARKS_FROM 1 21 0 >> "$pages"
ask green "the same gate on the next minor" "4 version gates"

# set_gate <NAME> <minor>: the released constant names another minor.
set_gate() {
    python3 -I - "$host" "$1" "$2" <<'PY'
import re, sys
from pathlib import Path
root, name, minor = sys.argv[1:]
n = 0
for p in Path(root, "src").rglob("*.rs"):
    s, k = re.subn(rf"({name}: \S+ = [^;]*minor: )\d+", rf"\g<1>{minor}", p.read_text())
    p.write_text(s)
    n += k
assert n == 1, (name, n)
PY
}
set_gate BELOW_FROM 21
ask red "a released gate raised to the next minor" BELOW_FROM "$in_pages" 1.21.0 "released it at 1.20.0"
set_gate FAMILIES_FROM 7
ask red "a released gate lowered" FAMILIES_FROM 1.7.0 "released it at 1.8.0"
set_gate READ_FIELD_FROM 18
ask red "a released gate typed crate::Version, changed" READ_FIELD_FROM 1.18.0 "released it at 1.17.0"

gate MARKS_FROM 1 20 1 >> "$pages"
ask red "a new gate on a patch of the released minor" MARKS_FROM 1.20.1
gate MARKS_FROM 1 9 0 >> "$pages"
ask red "a new gate on a minor before the released one" MARKS_FROM 1.9.0
gate MARKS_FROM 2 0 0 >> "$pages"
ask green "a new gate on the next major"

: > "$pages"
ask red "a released gate removed" BELOW_FROM "$in_pages" "is gone"
gate UNDER_FROM 1 20 0 > "$pages"
ask red "a released gate renamed" UNDER_FROM "BELOW_FROM, released in v0.1.0 at 1.20.0, is gone" "keeps its old name"
mv "$pages" "$host/src/family/views.rs"
ask green "a released gate moved to another file" "3 version gates"

gate BELOW_FROM 1 20 0 >> "$host/src/lib.rs"
ask red "a second gate under a released name" "BELOW_FROM is declared 2 times"
printf 'const MARKS_FROM: Version = FAMILIES_FROM;\n' >> "$pages"
ask red "a gate that does not spell its version" MARKS_FROM "does not spell its version"

# The source is read as Rust: a comment or a string is no gate and no part of
# one, and a gate is seen however it is declared.
planted='MARKS_FROM: Version = Version { major: 1, minor: 20, patch: 0 };'
printf '// const %s\n/*\nconst %s\n*/\nconst S: &str = "\nconst %s\n";\n' "$planted" "$planted" "$planted" >> "$pages"
ask green "a gate in a comment or a string" "3 version gates"
gate MARKS_FROM 1 20 0 | sed 's|minor: 20,|minor: 20, // not minor: 21|' >> "$pages"
ask red "a released minor with the next one in a comment" "MARKS_FROM names 1.20.0"
gate MARKS_FROM 1 21 0 | sed 's|minor: 21,|minor: 21, // opened; see #2855|' >> "$pages"
ask green "the next minor with a semicolon in a comment" "4 version gates"
for spelled in "#[rustfmt::skip] const $planted" "const MARKS_FROM: Version /* why */ ${planted#*Version }" \
    "static $planted" "const MARKS_FROM: &Version = &${planted#*= }" "const MARKS_FROM: V = V ${planted##*Version }"; do
    printf '%s\n' "$spelled" >> "$pages"
    ask red "$spelled" "MARKS_FROM names 1.20.0"
done
printf 'const SENT_FROM: \x26str = "knobas";\n' >> "$pages"
ask green "a constant of another type" "3 version gates"

# A guard that read nothing must not pass.
unread() { # unread <label> <base>
    local rc=0
    env -C "$scratch" python3 -I "$guard" "$2" HEAD > /dev/null 2>&1 || rc=$?
    [ "$rc" -eq 2 ] || fail "$1 exits $rc, want 2"
}
unread "a base that does not exist" v9.9.9
rm -r "$host/src"
g commit -qam "no host source"
unread "a head with no gate at all" v0.1.0
g reset -q --hard v0.1.0

# The release a head is compared with: a tag one commit off the branch, as the
# release recipe leaves it, is found; a newer one whose world never reached
# this history is passed over; with no such tag at all it fails.
base_of() { env -C "$scratch" "$here/release-base.sh" "$@" 2>&1 || echo "exit $?"; }
# release <tag> <date>: tags what is planted, one commit off `main`.
release() {
    g checkout -q --detach
    g add -A
    GIT_COMMITTER_DATE="$2T12:00:00Z" g commit -q -m "$1"
    g tag "$1"
    g checkout -q main
}
echo 1 > "$scratch/Cargo.toml"
release v0.2.0 2026-01-02
got=$(base_of)
[ "$got" = v0.2.0 ] || fail "a release one commit off the branch: got '$got', want v0.2.0"
sed -i.bak 's/1\.20\.0/1.21.0/' "$host/wit/adapter.wit" && rm "$host/wit/adapter.wit.bak"
release v0.3.0 2026-01-03
got=$(base_of HEAD)
[ "$got" = v0.2.0 ] || fail "a newer release whose world is not in this history: got '$got', want v0.2.0"
g tag -d v0.1.0 v0.2.0 > /dev/null
case $(base_of) in *"nothing to compare"*"exit 1") ;; *) fail "no release in this history does not fail" ;; esac

[ "$failures" -eq 0 ] && echo "interface-gates-test: ok"
