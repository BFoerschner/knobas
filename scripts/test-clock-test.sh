#!/usr/bin/env bash
# The wall-clock guard's own tests (`scripts/test-clock.py`, #2921), run by
# `just witness-unit`.
#
# Each check builds a scratch git repository holding the guard, an allow-list
# and a few test files, runs the guard there, and asserts on its exit status.
# Every check that expects green has a sibling that expects red.

set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)

# Not `knobas-test-...`: the test connector's reaper sweeps that prefix (#799).
scratch=$(mktemp -d "${TMPDIR:-/tmp}/knobas-clock-check.XXXXXX")
trap 'rm -rf "$scratch"' EXIT

failures=0
checks=0

check() {
    local what=$1 expected=$2 outcome=pass log="$scratch/log"
    shift 2
    checks=$((checks + 1))
    "$@" >"$log" 2>&1 || outcome=fail
    if [ "$outcome" = "$expected" ]; then return 0; fi
    printf 'test-clock-test: FAIL %s\n  expected: %s\n  actual:   %s\n' "$what" "$expected" "$outcome" >&2
    sed 's/^/  | /' "$log" >&2
    failures=$((failures + 1))
}

# new_root -- a fresh repository that passes: a test that pins its instant, a
# source file whose clock read is outside its test module, and an empty list.
new_root() {
    local root
    root=$(mktemp -d "$scratch/root.XXXXXX")
    mkdir -p "$root/scripts" "$root/crates/a/tests/it" "$root/crates/a/src" "$root/app/src/lib"
    cp "$here/test-clock.py" "$root/scripts/"
    : > "$root/scripts/test-clock-allow.txt"
    printf '%s\n' 'const NOON: &str = "2026-12-01T12:00:00Z";' > "$root/crates/a/tests/it/pinned.rs"
    printf '%s\n' \
        'pub fn stamp() -> chrono::DateTime<chrono::Utc> { chrono::Utc::now() }' \
        '' \
        '#[cfg(test)]' \
        'mod tests {' \
        '    // Utc::now() in a comment is no read.' \
        '    fn at() -> u64 { 1 }' \
        '}' > "$root/crates/a/src/lib.rs"
    printf '%s\n' 'test("x", () => { expect(Date.now()).toBeGreaterThan(0); });' > "$root/app/src/lib/x.test.ts"
    git -C "$root" init -q
    printf '%s\n' "$root"
}

guard() { env -C "$1" python3 -I scripts/test-clock.py; }

root=$(new_root)
check "a tree with no wall-clock read in test code" pass guard "$root"

root=$(new_root)
printf '%s\n' 'fn t() { let now = chrono::Utc::now(); }' >> "$root/crates/a/tests/it/pinned.rs"
check "Utc::now in an integration test" fail guard "$root"

root=$(new_root)
printf '%s\n' '#[cfg(test)]' 'mod more {' '    fn t() { let _ = std::time::SystemTime::now(); }' '}' >> "$root/crates/a/src/lib.rs"
check "SystemTime::now in an inline test module" fail guard "$root"

root=$(new_root)
printf '%s\n' 'fn t() { let x = Some(1).map_or_else(Utc::now, |_| todo!()); }' >> "$root/crates/a/tests/it/pinned.rs"
check "Utc::now passed as a function" fail guard "$root"

root=$(new_root)
printf '%s\n' 'const t0 = performance.now();' >> "$root/app/src/lib/x.test.ts"
check "performance.now in a front test" fail guard "$root"

root=$(new_root)
printf '%s\n' 'fn t() { let now = chrono::Utc::now(); }' >> "$root/crates/a/tests/it/pinned.rs"
printf '%s\n' 'crates/a/tests/it/pinned.rs 1 the code under test stamps with the clock' > "$root/scripts/test-clock-allow.txt"
check "a listed read within its count" pass guard "$root"

root=$(new_root)
printf '%s\n' 'fn t() { let a = chrono::Utc::now(); let b = chrono::Utc::now(); }' 'fn u() { let c = chrono::Utc::now(); }' >> "$root/crates/a/tests/it/pinned.rs"
printf '%s\n' 'crates/a/tests/it/pinned.rs 1 the code under test stamps with the clock' > "$root/scripts/test-clock-allow.txt"
check "a listed file past its count" fail guard "$root"

root=$(new_root)
printf '%s\n' 'crates/a/tests/it/pinned.rs 1 a read that is gone' > "$root/scripts/test-clock-allow.txt"
check "an entry whose reads are gone" fail guard "$root"

root=$(new_root)
printf '%s\n' 'crates/a/tests/it/pinned.rs one' > "$root/scripts/test-clock-allow.txt"
check "an entry with no count or reason" fail guard "$root"

if [ "$failures" -gt 0 ]; then
    echo "test-clock-test: $failures of $checks checks failed" >&2
    exit 1
fi
echo "test-clock-test: ok ($checks checks)"
