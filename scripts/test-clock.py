#!/usr/bin/env python3
"""No new wall-clock read in test code (Björn, 2026-12-12).

A test uses only times it supplies itself, never the wall clock: a test
that starts a yard, a fake or a seed from the machine's clock passes or
fails by the minute it runs (#2921: two page write tests went red from the
40th to the 45th minute of each hour, and every full gate with them).

What counts as test code:

* Rust: every `.rs` under a crate's `tests/`, every `tests.rs` or file under
  a `tests/` directory inside `src/`, and in any other `src/` file the lines
  from its first `#[cfg(test)]` that opens an inline `mod … {` to the end.
* Front: every `app/src/**/*.test.ts` and `*.test.svelte.ts`, and the
  harness files beside them (`app/src/lib/shell/test-*.ts`,
  `app/src/lib/shell/dev/page-harness.ts`).

What counts as a wall-clock read:

* Rust: `Utc::now`, `Local::now`, `SystemTime::now`, `OffsetDateTime::now_*`.
  `Instant::now` is not one: it only bounds a wait or times an operation.
* Front: `performance.now()`. `Date.now()` and `new Date()` are not:
  `app/src/lib/shell/test-setup.ts` pins `Date` for every test
  (`SUITE_NOW`), a test's own `vi.useFakeTimers()` starts from that pin, and
  `test-clock.test.ts` fails if the pin goes.

A comment line is skipped. A file that keeps reads on purpose is listed in
`scripts/test-clock-allow.txt` as `<path> <count> <reason>`: the count is a
ceiling, so a new read in a listed file fails too. An entry whose file is
gone or reads fewer times than listed fails as well, so the list only
shrinks with the reads.

`python3 -I scripts/test-clock.py` checks the tree; `--list` prints every
read it finds, as `<path>:<line>: <text>`. Run by `just test-clock`, in
`check`'s script half, `check-scripts` and `check-front`.
"""

from __future__ import annotations

import re
import subprocess
import sys
from collections import Counter
from pathlib import Path

RUST_READ = re.compile(r"\b(?:Utc|Local|SystemTime)::now\b|\bOffsetDateTime::now_")
TEST_MOD = re.compile(r"\s*(?:pub(?:\([\w:]+\))?\s+)?mod\s+\w+\s*\{")
FRONT_READ = re.compile(r"\bperformance\.now\(")
FRONT_HARNESS = ("app/src/lib/shell/dev/page-harness.ts",)


def root() -> Path:
    out = subprocess.run(
        ["git", "rev-parse", "--show-toplevel"], capture_output=True, text=True, check=True
    )
    return Path(out.stdout.strip())


def files(top: Path) -> list[str]:
    out = subprocess.run(
        ["git", "-C", str(top), "ls-files", "--cached", "--others", "--exclude-standard",
         "crates", "app/src"],
        capture_output=True, text=True, check=True,
    )
    return [line for line in out.stdout.splitlines() if line]


def rust_kind(path: str) -> str | None:
    """`whole` for a test file, `tail` for a source file whose tests follow
    its first `#[cfg(test)]`, `None` for no Rust."""
    if not path.endswith(".rs") or not path.startswith("crates/"):
        return None
    parts = path.split("/")
    if len(parts) > 2 and parts[2] == "tests":
        return "whole"
    if "src" in parts and (parts[-1] == "tests.rs" or "tests" in parts[parts.index("src"):-1]):
        return "whole"
    return "tail"


def front_test(path: str) -> bool:
    if not path.startswith("app/src/"):
        return False
    name = path.rsplit("/", 1)[-1]
    return (
        name.endswith((".test.ts", ".test.svelte.ts"))
        or (path.startswith("app/src/lib/shell/test-") and name.endswith(".ts"))
        or path in FRONT_HARNESS
    )


def code(line: str) -> str:
    """The line without a trailing `//` comment, empty for a comment line."""
    stripped = line.lstrip()
    if stripped.startswith(("//", "*", "/*")):
        return ""
    return line.split(" // ", 1)[0]


def reads(top: Path, path: str) -> list[tuple[int, str]]:
    try:
        text = (top / path).read_text(encoding="utf-8")
    except (OSError, UnicodeDecodeError):
        return []
    lines = text.splitlines()
    found: list[tuple[int, str]] = []
    kind = rust_kind(path)
    if kind is not None:
        start = 0
        if kind == "tail":
            marks = [
                n for n, line in enumerate(lines[:-1])
                if line.strip() == "#[cfg(test)]" and TEST_MOD.match(lines[n + 1])
            ]
            if not marks:
                return []
            start = marks[0]
        for n in range(start, len(lines)):
            if RUST_READ.search(code(lines[n])):
                found.append((n + 1, lines[n].strip()))
        return found
    if front_test(path):
        for n, line in enumerate(lines):
            if FRONT_READ.search(code(line)):
                found.append((n + 1, line.strip()))
    return found


def allowed(top: Path) -> tuple[dict[str, int], list[str]]:
    listed: dict[str, int] = {}
    errors: list[str] = []
    path = top / "scripts" / "test-clock-allow.txt"
    for n, raw in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
        line = raw.split("#", 1)[0].strip()
        if not line:
            continue
        parts = line.split(None, 2)
        if len(parts) < 3 or not parts[1].isdigit():
            errors.append(f"test-clock-allow.txt:{n}: want `<path> <count> <reason>`: {raw}")
            continue
        listed[parts[0]] = int(parts[1])
    return listed, errors


def main() -> int:
    top = root()
    found = {path: hits for path in files(top) if (hits := reads(top, path))}
    if "--list" in sys.argv[1:]:
        for path in sorted(found):
            for n, text in found[path]:
                print(f"{path}:{n}: {text}")
        return 0
    listed, errors = allowed(top)
    counts = Counter({path: len(hits) for path, hits in found.items()})
    for path, hits in sorted(found.items()):
        ceiling = listed.get(path)
        if ceiling is None or len(hits) > ceiling:
            errors.append(
                f"{path}: {len(hits)} wall-clock read(s) in test code"
                + ("" if ceiling is None else f", {ceiling} allowed")
                + ":\n" + "\n".join(f"  {path}:{n}: {text}" for n, text in hits)
            )
    for path, ceiling in sorted(listed.items()):
        if counts[path] < ceiling:
            errors.append(
                f"test-clock-allow.txt: {path} allows {ceiling}, the file has {counts[path]}: "
                "lower the count, or drop the entry"
            )
    if errors:
        print("test-clock: FAILED", file=sys.stderr)
        for error in errors:
            print(error, file=sys.stderr)
        print(
            "test-clock: a test uses only times it supplies itself. Pin the instant "
            "(a constant, `vi.setSystemTime`), hand the code a clock, or list a kept "
            "read with its reason in scripts/test-clock-allow.txt.",
            file=sys.stderr,
        )
        return 1
    print(f"test-clock: ok ({sum(counts.values())} listed reads in {len(counts)} files)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
