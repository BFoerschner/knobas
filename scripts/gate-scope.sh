#!/usr/bin/env bash
# Which gate a head needs: prints `front`, `scripts` or `full`, and on stderr why.
#
# `front` only when every path changed since the merge base with BASE is
# frontend or prose, and no Rust file names it: the crates `include_str!`
# several `app/src` files (the IPC mirrors, fake-tauri.ts, some views), so a
# change to one of those is a Rust change too. The match is on the path
# anywhere under `crates/` outside `//` comments: a doc comment naming a test
# file reads nothing, and TF tickets touch those files on every PR. Ruling: Björn, 2026-10-15.
#
# `app/src/lib/ipc/generated/` is Rust output, not frontend (#1325): only
# `check`'s `ipc-mirror` step regenerates it and compares, so a head that
# touches it takes the full gate even when nothing in `crates/` changed.
#
# The testenv scripts pin strings from app source too (#1543):
# `testenv/desktop-witness-test.sh` greps `app/src/lib/tf/`, `QueryBox.svelte`,
# `CaptureWindow.svelte` and others, and `witness-unit` runs only under the
# full `check`. So a path (or a directory holding one) that any `testenv/*.sh`
# names as `app/...` is not front-only either: moving a pinned constant under
# `check-front` merged green and turned `main` red twice on 2026-10-21. Picked
# over adding `witness-unit` to `check-front` because that changes what
# `just check-front` runs; this changes only which head earns the full gate.
#
# Under `.claude/` only Markdown is prose (#1982): `settings.json` wires the
# Bash guard's `PreToolUse` hook, which `bash-guard-test.sh` tests under the
# full `check`'s `witness-unit`, and `loop/stages.sh` is a script. The
# docs-only self-merge (`docs/agents/working-model.md`, *Process*) draws the
# same line.
#
# `app/package.json` is front unless a changed line names `@tauri-apps/plugin-`
# (#2301, Björn approved 2026-10-30). `crates/knobas-app/tests/it/wiring.rs`
# reads only those lines (the opener and notification pins match their crates,
# global-shortcut is absent), so a new npm dependency cannot fail it and cost a
# full gate it could not fail. Every other `app/...` path `crates/` names stays full.
#
# `scripts` (#2334) when every path is under `scripts/` or `testenv/`, or prose,
# and at least one is a script: `just gate` then runs the script checks and no
# cargo, since no Rust can fail on such a head. A path there stays `full` when
# - `crates/` or `app/src` names it, or a directory holding it, on a line that
#   is not a comment (`include_str!("../../testenv/estate.json")`, the mockd
#   tests' `testenv/specs`, test-witness.ts's `testenv/desktop-witness/drivers`).
#   A bare `testenv/` in a panic message names no file and pins nothing.
# - the full gate runs it in place: `bash-guard.py` (`.claude/settings.json`
#   wires it in), `gate-slot.sh` (sourced by `test`), `ipc-mirror-check.sh`
#   (`ipc-mirror`), `changed-crates.sh` (`pre-gate`) and this script, which
#   picks its own gate. Their unit tests are in `witness-unit`, but only the
#   full gate runs the scripts themselves where they are used.
# A Markdown file under them is prose unless a crate opens it
# (`.join("../../testenv/specs/README.md")` in teamcity_contract.rs); before
# #2334 `*.md` matched first and that README could change under `front`.
# `extension/` counts as a script (#2545): its only check is `extension-test`,
# which `check-scripts` runs as `check` does, and nothing in `crates/` or
# `app/src` reads it (one that names an `extension/` path still makes it full).
# A head that mixes a script with an app file is `full`: neither `front` nor
# `scripts` runs the other's half. Live recipes run in no gate at all, so a
# script only they use earns nothing from the full one.
#
# `comments` and `doc-comments` (Björn, 2026-12-12: a change that touches only
# comments inside Rust files should not cost the full gate) when every
# `crates/**/*.rs` and `.wit` path changed only in comments, as
# `scripts/comment-scope.py` decides on tokens, not lines: a `//` line inside
# a raw string literal is a test's expected text, and changing it is code. A
# plain comment reaches nothing, so `comments` runs `check-comments` (the docs
# checks and rustfmt, no build). A doc comment does reach something here:
# rustdoc runs its code blocks, clippy's doc lints read it, and ts-rs copies a
# type's into the IPC mirror. So `doc-comments` runs `check-doc-comments`:
# that, plus `just clippy`, `cargo test --doc` and, beside a `TS` derive, the
# mirror check, for the crates whose doc comments changed. Still `full`:
# - a file something reads as text (`include_str!`, `read_to_string`, a
#   `read_dir` walk from `CARGO_MANIFEST_DIR`, a JS test's path; the guide's
#   code blocks are held to the fixture's source line for line), unless the
#   change is confined to `//` comments and the reader strips them first;
# - a frozen `wit-1.*` copy, or the `wit/` world once a release tag declares
#   its version: CI's freeze check holds those byte for byte;
# - any other path under `crates/` (a manifest, a fixture, a migration).
# Beside app files or scripts it combines: `front+comments`,
# `scripts+doc-comments` and so on run both narrow gates, since neither half
# can fail on the other's paths. Beside both it is `full`, as before.
#
# A prose file a crate opens is not prose (found beside the ruling above):
# `knobas-wasm-host` tests `include_str!` `docs/adapters/pages.md`,
# `testing.md` and `checklist.md`, which `docs/*` let change under `front`.
#
# Usage: scripts/gate-scope.sh [BASE]   (default origin/main)
set -euo pipefail
base=${1:-origin/main}
root=$(git rev-parse --show-toplevel)
here=$(cd "$(dirname "$0")" && pwd)
mb=$(git -C "$root" merge-base "$base" HEAD)
changed=$(git -C "$root" diff --name-only "$mb" HEAD)
if [ -z "$changed" ]; then echo "gate-scope: nothing changed since $mb" >&2; echo full; exit 0; fi
# Every `app/...` path the testenv scripts pin; a directory pinned bare pins its contents.
# A shell variable assigned an `app/...` path (`tf=../app/src/lib/tf`) pins nothing by
# itself: a script that walks a directory is not reading every file in it (#1577).
# The paths it expands into do (`$tf/TfTopBar.svelte` pins that file); nested
# assignments (`notes=$tf/settings/N.svelte`) resolve; a bare `$tf` pins the directory.
# The leading class keeps `crates/knobas-app/src/...` from reading as `app/src/...`.
pinned=$(for s in "$root"/testenv/*.sh; do [ -f "$s" ] && awk '
  function path(str,   m) {  # first app/... path in str, after a non-name character
    if (match(str, /(^|[^A-Za-z0-9_-])app\/[A-Za-z0-9_.\/@+-]+/) == 0) return ""
    m = substr(str, RSTART, RLENGTH); sub(/^[^a]*/, "", m); return m
  }
  {
    line = $0
    if (match(line, /^[ \t]*[A-Za-z_][A-Za-z0-9_]*=/)) {
      name = line; sub(/^[ \t]*/, "", name); sub(/=.*/, "", name)
      val = substr(line, RSTART + RLENGTH); gsub(/["\047]/, "", val)
      if (match(val, /^\$\{?[A-Za-z_][A-Za-z0-9_]*\}?/)) {
        ref = substr(val, RSTART, RLENGTH); rest = substr(val, RLENGTH + 1)
        gsub(/[${}]/, "", ref); sub(/[^A-Za-z0-9_.\/@+-].*/, "", rest)
        if (ref in v) { v[name] = v[ref] rest; next }
      } else if ((p = path(val)) != "") { v[name] = p; next }
    }
    rest = line
    while (match(rest, /\$\{?[A-Za-z_][A-Za-z0-9_]*\}?/)) {
      ref = substr(rest, RSTART, RLENGTH); rest = substr(rest, RSTART + RLENGTH)
      gsub(/[${}]/, "", ref)
      if (ref in v) { tail = rest; sub(/[^A-Za-z0-9_.\/@+-].*/, "", tail); print v[ref] tail }
    }
    while ((p = path(line)) != "") { print p; line = substr(line, index(line, p) + length(p)) }
  }' "$s"; done 2>/dev/null | sed -E 's#/*$##' | sort -u || true)
# Every `scripts/...`, `testenv/...` or `extension/...` path named on a non-comment line of
# crates/ or app/src; a directory pins its contents.
named=$(grep -rhE --include='*.rs' --include='*.toml' --include='*.json' --include='*.ts' \
          --include='*.js' --include='*.mjs' --include='*.svelte' \
          '(^|[^A-Za-z0-9_-])(scripts|testenv|extension)/' "$root/crates" "$root/app/src" 2>/dev/null \
        | grep -vE '^[[:space:]]*(//|#[^[!]|\*|/\*)' \
        | grep -oE '(^|[^A-Za-z0-9_-])(scripts|testenv|extension)/[A-Za-z0-9_.@+/-]*' \
        | sed -E 's#^[^a-z]*##; s#[/.]+$##' | grep / | sort -u || true)
run_in_place=" scripts/bash-guard.py scripts/gate-slot.sh scripts/ipc-mirror-check.sh scripts/changed-crates.sh scripts/gate-scope.sh scripts/comment-scope.py "
# A prose file is inert unless a crate opens it (`include_str!("…/docs/adapters/pages.md")`).
opened() { grep -rqE --include='*.rs' "(include_str!|join|Path::new|read_to_string)\(\"[^\"]*$1\"" "$root/crates" 2>/dev/null; }
saw_app='' saw_script='' commented=()
while IFS= read -r f; do
  case $f in
    app/src/lib/ipc/generated/*)
      echo "gate-scope: full: $f is generated from the Rust types" >&2; echo full; exit 0 ;;
    app/*)
      saw_app=$f
      rel=${f#app/}
      if [ "$f" = app/package.json ]; then
        # Changed lines only, captured first so `grep -q` cannot SIGPIPE a pipefail pipeline.
        lines=$(git -C "$root" diff -U0 "$mb" HEAD -- "$f" | grep -E '^[-+]' | grep -vE '^(\+\+\+|---) ' || true)
        if grep -qF '@tauri-apps/plugin-' <<< "$lines"; then
          echo "gate-scope: full: $f changes a @tauri-apps/plugin- line, which crates/knobas-app/tests/it/wiring.rs reads" >&2; echo full; exit 0
        fi
      else
        # Captured first, as above: the hits can outgrow a pipe buffer (#2305).
        reads=$(grep -rhF --include='*.rs' --include='*.toml' --include='*.json' "app/$rel" "$root/crates" 2>/dev/null || true)
        if [ -n "$reads" ] && grep -qvE '^[[:space:]]*//' <<< "$reads"; then
          echo "gate-scope: full: crates/ reads $f" >&2; echo full; exit 0
        fi
      fi
      while IFS= read -r pin; do
        [ -n "$pin" ] || continue
        if [ "$f" = "$pin" ] || [ "${f#"$pin"/}" != "$f" ]; then
          echo "gate-scope: full: testenv/ pins $f (via $pin)" >&2; echo full; exit 0
        fi
      done <<< "$pinned" ;;
    crates/*.rs|crates/*.wit) commented+=("$f") ;;
    docs/*|mockups/*|*.md)
      if opened "$f"; then echo "gate-scope: full: crates/ opens $f" >&2; echo full; exit 0; fi ;;
    scripts/*|testenv/*|extension/*)
      if [ "${run_in_place#* "$f" }" != "$run_in_place" ]; then
        echo "gate-scope: full: the full gate runs $f" >&2; echo full; exit 0
      fi
      case $f in
        *.md)
          # Opened, not just named: a panic message citing a README reads nothing.
          if opened "$f"; then
            echo "gate-scope: full: crates/ opens $f" >&2; echo full; exit 0
          fi
          continue ;;
      esac
      while IFS= read -r pin; do
        [ -n "$pin" ] || continue
        if [ "$f" = "$pin" ] || [ "${f#"$pin"/}" != "$f" ]; then
          echo "gate-scope: full: crates/ or app/src names $f (as $pin)" >&2; echo full; exit 0
        fi
      done <<< "$named"
      saw_script=$f ;;
    *) echo "gate-scope: full: $f is outside app/, scripts/, testenv/ and the prose dirs" >&2; echo full; exit 0 ;;
  esac
done <<< "$changed"
if [ -n "$saw_script" ] && [ -n "$saw_app" ]; then
  echo "gate-scope: full: $saw_script is a script and $saw_app is frontend; no narrower gate runs both" >&2; echo full; exit 0
fi
rest=
if [ -n "$saw_script" ]; then rest=scripts; elif [ -n "$saw_app" ]; then rest=front; fi
if [ ${#commented[@]} -gt 0 ]; then
  verdicts=$(cd "$root" && python3 -I "$here/comment-scope.py" "$mb" "${commented[@]}")
  while IFS=$'\t' read -r verdict f why; do
    case $verdict in
      plain|doc|doc-ts) ;;
      *) echo "gate-scope: full: $f: $why" >&2; echo full; exit 0 ;;
    esac
  done <<< "$verdicts"
  comments=comments
  if grep -qE '^doc' <<< "$verdicts"; then comments=doc-comments; fi
  echo "gate-scope: ${rest:+$rest+}$comments: ${#commented[@]} Rust or WIT files changed only in comments, $(grep -c '^doc' <<< "$verdicts" || true) of them in doc comments; the rest ${rest:-prose}" >&2
  echo "${rest:+$rest+}$comments"; exit 0
fi
if [ "$rest" = scripts ]; then
  echo "gate-scope: scripts: $(wc -l <<< "$changed" | tr -d ' ') files, all scripts or prose, none read by crates/ or app/src or run by the full gate" >&2
  echo scripts; exit 0
fi
echo "gate-scope: front: $(wc -l <<< "$changed" | tr -d ' ') files, all frontend or prose, none read by crates/" >&2
echo front
