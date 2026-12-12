#!/usr/bin/env bash
# `scripts/gate-scope.sh`'s own test (#1543), run by `just witness-unit`: in a
# scratch repo, a head that changes only an app file a testenv script pins (or
# one a variable expands to, or one under a directory the script names bare) answers `full`; an unpinned app file (also one
# under a directory a variable holds and the script walks, #1577) and a
# prose file answer `front`. The unpinned case is the control: without it a
# script that answers `full` for everything would pass. `app/package.json`
# (#2301): a new dependency line answers `front` though `crates/` reads the
# file; a changed `@tauri-apps/plugin-*` line answers `full`, and so does any
# other app file `crates/` names. Also one it names on more lines than a pipe buffer
# holds (#2305): `grep -q` must not SIGPIPE its producer into a `front`. The `scripts` scope (#2334): a head that
# changes only `scripts/`, `testenv/` and prose answers `scripts`, unless one of
# its paths is named by `crates/` or `app/src` (a directory named pins its
# contents; a comment or a bare `testenv/` pins nothing), is one the full gate
# runs (`scripts/gate-slot.sh` and the rest of the list in gate-scope.sh), or
# the head also touches the justfile or an app file. A Markdown file there is
# prose unless a crate opens it (`join("…/README.md")`): naming it in a panic
# message reads nothing. `extension/` (#2545) answers `scripts` the same way, and
# `full` beside an app file or when `crates/` reads it. The comment scopes
# (Björn, 2026-12-12): a Rust or WIT file changed only in plain comments
# answers `comments`, in a doc comment `doc-comments`, and either combines with
# prose, app files or scripts; a `//` line inside a raw string, code after a
# nested block comment, a file a test reads as text and a frozen or released
# WIT world answer `full`. A doc comment beside a ts-rs `TS` derive is `doc-ts`
# to `comment-scope.py`, which sends `check-doc-comments` to the IPC mirror.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
scope=$here/gate-scope.sh

scratch=$(mktemp -d "${TMPDIR:-/tmp}/gate-scope-check.XXXXXX")
trap 'rm -rf "$scratch"' EXIT
# No excludes file: the machine's global one ignores `.claude/*`, which the repo tracks.
g() { git -C "$scratch" -c core.excludesFile=/dev/null -c user.name=t -c user.email=t@t "$@"; }
g init -q -b main
mkdir -p "$scratch/extension/firefox/src" "$scratch/scripts" "$scratch/testenv/specs" "$scratch/testenv/drivers" "$scratch/app/src/lib/shell" "$scratch/app/src/lib/tf/note" "$scratch/app/src/lib/tf/free" "$scratch/app/src/lib/other" "$scratch/app/src/lib/slash" "$scratch/crates" "$scratch/testenv" "$scratch/docs" "$scratch/.claude/commands"
echo a > "$scratch/app/src/lib/launcher.svelte"
echo a > "$scratch/app/src/lib/tf/note/TfNote.svelte"
echo a > "$scratch/app/src/lib/tf/free/Free.svelte"
echo a > "$scratch/app/src/lib/tf/tf.css"
echo a > "$scratch/app/src/lib/tf/Top.svelte"
echo a > "$scratch/app/src/lib/other/Plain.svelte"
echo a > "$scratch/app/src/lib/slash/S.svelte"
echo a > "$scratch/app/src/lib/read.ts"
echo a > "$scratch/app/src/lib/big.ts"
# #2305: more `crates/` lines naming one app file than a pipe buffer holds, so a
# `grep -q` reading them exits while the producer still writes.
for i in $(seq 4000); do echo "const BIG_$i: &str = include_str!(\"../app/src/lib/big.ts\");"; done > "$scratch/crates/big.rs"
echo a > "$scratch/docs/x.md"
cat > "$scratch/app/package.json" <<'EOS'
{
  "dependencies": {
    "@tauri-apps/api": "^2.0.0",
    "@tauri-apps/plugin-notification": "=2.3.1",
    "@tauri-apps/plugin-opener": "=2.5.4",
    "svelte": "^5.0.0"
  }
}
EOS
echo '{"lockfileVersion": 3}' > "$scratch/app/package-lock.json"
cat > "$scratch/crates/wiring.rs" <<'EOS'
const PACKAGE: &str = include_str!("../app/package.json");
const READ: &str = include_str!("../app/src/lib/read.ts");
EOS
for f in shot-test.sh rust-reads.sh commented.sh bash-guard.py gate-slot.sh; do echo a > "$scratch/scripts/$f"; done
for f in router.js protocol.js; do echo a > "$scratch/extension/firefox/src/$f"; done
echo a > "$scratch/testenv/specs/README.md"
echo a > "$scratch/testenv/README.md"
echo a > "$scratch/testenv/drivers/capture.sh"
echo a > "$scratch/justfile"
cat > "$scratch/crates/scripts.rs" <<'EOS'
// scripts/commented.sh is only mentioned here, which reads nothing.
const SEED: &str = include_str!("../scripts/rust-reads.sh");
fn specs() -> PathBuf { dir.join("../testenv/specs/README.md") }
fn hint() { panic!("run ./seed from testenv/ (testenv/README.md)") }
const PROTOCOL: &str = include_str!("../extension/firefox/src/protocol.js");
EOS
echo 'const drivers = import.meta.glob("../../../../testenv/drivers/*.sh");' > "$scratch/app/src/lib/shell/witness.ts"
echo '{}' > "$scratch/.claude/settings.json"
echo a > "$scratch/.claude/commands/loop.md"
# The comment scopes (Björn, 2026-12-12): a crate whose comments the cases edit.
mkdir -p "$scratch/crates/knobas-k/src" "$scratch/crates/knobas-k/tests/it" "$scratch/crates/knobas-site/src" \
  "$scratch/crates/knobas-site/tests" "$scratch/crates/knobas-wasm-host/wit" "$scratch/crates/knobas-adapter-sdk/wit-1.0.0" \
  "$scratch/docs/adapters" "$scratch/extension/firefox/test"
cat > "$scratch/crates/knobas-k/src/lib.rs" <<'EOS'
//! The crate.

// A plain comment.
/* outer /* inner */ still outer */

/// A type the IPC mirror copies.
#[derive(Debug, TS)]
pub struct Mirrored {
    pub field: u32,
}

/// A plain function.
pub fn plain() -> &'static str {
    let _quote = '"'; // a char literal holding a quote
    let _path = r"C:\";
    // a plain comment after a raw string that ends in a backslash
    r#"
// a line of a raw string, which a test can pin
"#
}
EOS
echo '// a file a test reads as text' > "$scratch/crates/knobas-k/src/read.rs"
echo '// a file the extension test reads as text' > "$scratch/crates/knobas-k/src/proto.rs"
echo 'const OWN: &str = include_str!("../../src/read.rs");' > "$scratch/crates/knobas-k/tests/it/guard.rs"
echo 'const rust = readFileSync(join(repo, "crates/knobas-k/src/proto.rs"), "utf8");' > "$scratch/extension/firefox/test/wiring.test.js"
printf '// a file a source scan walks\n/* a block comment it does not strip */\n' > "$scratch/crates/knobas-site/src/view.rs"
cat > "$scratch/crates/knobas-site/tests/scan.rs" <<'EOS'
fn site_src() -> PathBuf { Path::new(env!("CARGO_MANIFEST_DIR")).join("src") }
fn walk(dir: &Path) { for entry in fs::read_dir(dir) {} }
fn code(line: &str) -> &str { line.split("//").next().unwrap() }
EOS
for d in crates/knobas-wasm-host/wit crates/knobas-adapter-sdk/wit-1.0.0; do
  printf '/// The interface.\n// A plain note.\npackage knobas:adapter@%s;\n' "$([ "$d" = crates/knobas-wasm-host/wit ] && echo 1.15.0 || echo 1.0.0)" > "$scratch/$d/adapter.wit"
done
echo a > "$scratch/docs/adapters/pages.md"
echo 'const GUIDE: &str = include_str!("../../../../docs/adapters/pages.md");' > "$scratch/crates/knobas-k/tests/it/guide.rs"
echo '[package]' > "$scratch/crates/knobas-k/Cargo.toml"
cat > "$scratch/testenv/w-test.sh" <<'EOS'
query_box=../app/src/lib/launcher.svelte
tf=../app/src/lib/tf
dir=../app/src/lib/slash/
note=$tf/note/TfNote.svelte
spare=$tf/free/Free.svelte
grep -q x "$query_box"
grep -q x $tf/Top.svelte
grep -q x "${tf}/tf.css"
grep -q x "$note"
ls "$dir"
EOS
g add -A
g commit -q -m base
base=$(g rev-parse HEAD)

failures=0
check() { # check <front|scripts|full> <label>: commit the worktree and ask gate-scope
    local want=$1 label=$2 got
    g commit -q -am change
    got=$(cd "$scratch" && "$scope" "$base" 2>"$scratch/.why") || true
    if [ "$got" != "$want" ]; then echo "FAIL: $label (wanted $want, got $got: $(cat "$scratch/.why"))" >&2; failures=$((failures + 1)); fi
}
expect() { # expect <front|scripts|full> <label> <path>...: append a line to each path
    local want=$1 label=$2 p
    shift 2
    g checkout -q -B work "$base"
    for p in "$@"; do echo b >> "$scratch/$p"; done
    check "$want" "$label"
}
edit_package() { # edit_package <front|full> <label> <perl -pi expression> [lock]
    g checkout -q -B work "$base"
    perl -pi -e "$3" "$scratch/app/package.json"
    if [ "${4:-}" = lock ]; then echo b >> "$scratch/app/package-lock.json"; fi
    check "$1" "$2"
}

expect full "a pinned app file" app/src/lib/launcher.svelte
expect full "a file reached through a nested variable" app/src/lib/tf/note/TfNote.svelte
expect full "a file named through a directory variable" app/src/lib/tf/Top.svelte
expect full "a file named through a braced directory variable" app/src/lib/tf/tf.css
expect front "a file under a directory the script only walks" app/src/lib/tf/free/Free.svelte
expect full "a file under a directory pinned with a trailing slash" app/src/lib/slash/S.svelte
expect front "an unpinned app file" app/src/lib/other/Plain.svelte
expect front "a prose file" docs/x.md
expect full "the hook wiring, which bash-guard-test.sh tests (#1982)" .claude/settings.json
expect front "a Markdown command under .claude/" .claude/commands/loop.md
expect full "an app file crates/ reads" app/src/lib/read.ts
expect full "an app file crates/ names on more lines than a pipe buffer holds (#2305)" app/src/lib/big.ts
expect scripts "a script nothing reads (#2334)" scripts/shot-test.sh
expect scripts "a testenv script and a prose file (#2334)" testenv/w-test.sh docs/x.md
expect scripts "a script only a crates/ comment names (#2334)" scripts/commented.sh
expect full "a script beside the justfile (#2334)" scripts/shot-test.sh justfile
expect full "a script beside an app file (#2334)" scripts/shot-test.sh app/src/lib/other/Plain.svelte
expect full "a script crates/ reads (#2334)" scripts/rust-reads.sh
expect full "a testenv file under a directory app/src names (#2334)" testenv/drivers/capture.sh
expect full "the Bash guard, which .claude/settings.json wires in (#2334)" scripts/bash-guard.py
expect full "a script the full gate's cargo half runs (#2334)" scripts/gate-slot.sh
expect full "a testenv Markdown file a crate opens (#2334)" testenv/specs/README.md
expect front "a testenv Markdown file a crate only names in a message (#2334)" testenv/README.md
expect scripts "an extension file nothing reads (#2545)" extension/firefox/src/router.js
expect full "an extension file beside an app file (#2545)" extension/firefox/src/router.js app/src/lib/other/Plain.svelte
expect full "an extension file crates/ reads (#2545)" extension/firefox/src/protocol.js
# The perl expressions are single-quoted on purpose: `$1` and `$_` are perl's.
# shellcheck disable=SC2016
edit_package front "a new npm dependency with its lockfile (#2301)" \
    's/^(    "svelte".*)$/    "shiki": "^3.0.0",\n$1/' lock
edit_package front "a bumped npm dependency that is not a Tauri plugin (#2301)" \
    's/"svelte": "\^5.0.0"/"svelte": "^5.1.0"/'
edit_package full "a bumped Tauri plugin pin (#2301)" \
    's/"=2.5.4"/"=2.5.5"/'
# shellcheck disable=SC2016
edit_package full "a new Tauri plugin, which wiring.rs forbids for global-shortcut (#2301)" \
    's/^(    "svelte".*)$/    "\@tauri-apps\/plugin-global-shortcut": "=2.0.0",\n$1/'
# shellcheck disable=SC2016
edit_package full "a removed Tauri plugin (#2301)" \
    '$_ = "" if /plugin-notification/'


edit() { # edit <scope> <label> <path> <perl -pi expression> [<path> <expression>]...: edit files, ask gate-scope
    local want=$1 label=$2
    shift 2
    g checkout -q -B work "$base"
    while [ $# -gt 0 ]; do perl -0pi -e "$2" "$scratch/$1"; shift 2; done
    check "$want" "$label"
}
lib=crates/knobas-k/src/lib.rs
edit comments "a plain comment reworded" $lib 's/A plain comment\./A plain comment, reworded./'
# shellcheck disable=SC2016 # `$1` is perl's
edit comments "a comment added on a line of its own" $lib 's/(pub fn plain)/\/\/ Added.\n$1/'
edit comments "a nested block comment, inner part reworded" $lib 's/inner \*\//inner, reworded *\//'
edit comments "a nested block comment, the part after the inner end reworded" $lib 's/still outer/still the outer one/'
edit comments "a comment after a raw string that ends in a backslash" $lib 's/ends in a backslash/ends in a backslash, reworded/'
edit full "the code after a nested block comment's inner end" $lib 's/still outer \*\//still outer *\/\nfn more() {}/'
edit full "a // line inside a raw string literal" $lib 's/a line of a raw string/a line of a raw string, changed/'
edit full "a code change beside a comment" $lib 's/pub field: u32/pub field: u64/'
edit comments "a comment after a char literal holding a quote" $lib 's/holding a quote/holding a double quote/'
edit doc-comments "a doc comment reworded" $lib 's/A plain function\./A plain function, reworded./'
edit doc-comments "an inner doc comment reworded" $lib 's/The crate\./The crate, reworded./'
edit doc-comments "a doc comment on a ts-rs type" $lib 's/the IPC mirror copies/the IPC mirror copies, reworded/'
verdict=$(cd "$scratch" && python3 -I "$here/comment-scope.py" "$base" $lib 2>/dev/null || true)
[ "${verdict%%$'\t'*}" = doc-ts ] || { echo "FAIL: a doc comment on a ts-rs type answers doc-ts (got: $verdict)" >&2; failures=$((failures + 1)); }
edit doc-comments "a plain comment becoming a doc comment" $lib 's/\/\/ A plain comment\./\/\/\/ A plain comment./'
edit full "a comment in a file a crate test reads as text" crates/knobas-k/src/read.rs 's/reads as text/reads as text, reworded/'
edit full "a comment in a file the extension test reads as text" crates/knobas-k/src/proto.rs 's/reads as text/reads as text, reworded/'
edit comments "a // comment under a directory a scan walks after stripping // comments" crates/knobas-site/src/view.rs 's/walks/walks, reworded/'
edit full "a block comment under a directory a scan walks after stripping // comments" crates/knobas-site/src/view.rs 's/does not strip/does not strip, reworded/'
edit comments "a plain comment and a prose file" $lib 's/A plain comment\./A plain note./' docs/x.md 's/$/b/'
edit front+comments "a plain comment and an app file" $lib 's/A plain comment\./A plain note./' app/src/lib/other/Plain.svelte 's/$/b/'
edit scripts+doc-comments "a doc comment and a script" $lib 's/The crate\./The crate, reworded./' scripts/shot-test.sh 's/$/b/'
edit full "a plain comment and a crate manifest" $lib 's/A plain comment\./A plain note./' crates/knobas-k/Cargo.toml 's/$/\nname = "k"/'
edit full "a plain comment and a script the full gate runs" $lib 's/A plain comment\./A plain note./' scripts/gate-slot.sh 's/$/b/'
edit comments "a plain comment in the unreleased WIT world" crates/knobas-wasm-host/wit/adapter.wit 's/A plain note/A plain note, reworded/'
edit doc-comments "a doc comment in the unreleased WIT world" crates/knobas-wasm-host/wit/adapter.wit 's/The interface\./The interface, reworded./'
edit full "a plain comment in a frozen WIT copy" crates/knobas-adapter-sdk/wit-1.0.0/adapter.wit 's/A plain note/A plain note, reworded/'
edit full "a prose file a crate opens (docs/adapters/)" docs/adapters/pages.md 's/$/b/'
g tag v0.0.1 "$base"
edit full "a plain comment in a WIT world a release tag declares" crates/knobas-wasm-host/wit/adapter.wit 's/A plain note/A plain note, reworded/'

[ "$failures" -eq 0 ] && echo "gate-scope-test: ok"
exit "$failures"
