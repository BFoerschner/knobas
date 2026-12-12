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
`scripts/test-clock-allow.txt` as `<path> <count> <kind> <reason>`: the
count is a ceiling, so a new read in a listed file fails too (a file listed
under two kinds has the sum). An entry whose file is gone or reads fewer
times than listed fails as well, so the list only shrinks with the reads.

The kind says why the read is kept (#2924), one of `KINDS`:

* `production`: the code under test reads the clock itself and takes no
  time, so the test has to agree with it. The reason starts with the
  evidence, `` `<path>: <fragment>` ``, a production file and a fragment of
  the line that reads the clock there (a fragment, not a line number, which
  drifts). The guard fails when the file is gone, the fragment is not in its
  production code, or no line holding it reads a clock (`now()`,
  `Utc::now`, `SystemTime::now`, `Date.now`, ...). So once the read moves
  behind a seam, the entry fails and the test passes its own time.
* `live`: a live suite against a real product, which stamps with its own
  clock.
* `token`: a unique name; no assertion reads it.
* `wait`: no result depends on it: it bounds a wait, times an operation, or
  ages a cache.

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
# What a `production` entry's cited line must hold: a clock read in Rust,
# SQL or TypeScript.
CITED_READ = re.compile(
    r"\b(?:Utc|Local|SystemTime)::now\b|\bOffsetDateTime::now_"
    # SQL's own clock: `now()` called as a function, not a method or a path
    # (`clock.now()`, `Clock::now()` is an injected clock, the seam itself).
    r"|(?<![\w.:])(?:now|clock_timestamp|statement_timestamp|transaction_timestamp)\(\)"
    r"|\b(?:current_timestamp|current_date|localtimestamp)\b"
    r"|\bDate\.now\(|\bnew Date\(\)|\bperformance\.now\(",
    re.IGNORECASE,
)
KINDS = ("production", "live", "token", "wait")
EVIDENCE = re.compile(r"`([^`:]+): ([^`]+)`")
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


def test_start(lines: list[str]) -> int | None:
    """The line a source file's tests start at: its first `#[cfg(test)]`
    that opens an inline `mod … {`, `None` with none."""
    marks = [
        n for n, line in enumerate(lines[:-1])
        if line.strip() == "#[cfg(test)]" and TEST_MOD.match(lines[n + 1])
    ]
    return marks[0] if marks else None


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
            mark = test_start(lines)
            if mark is None:
                return []
            start = mark
        for n in range(start, len(lines)):
            if RUST_READ.search(code(lines[n])):
                found.append((n + 1, lines[n].strip()))
        return found
    if front_test(path):
        for n, line in enumerate(lines):
            if FRONT_READ.search(code(line)):
                found.append((n + 1, line.strip()))
    return found


def evidence(top: Path, cited: str, fragment: str) -> str | None:
    """What is wrong with a `production` entry's evidence, `None` if the
    production code of `cited` reads a clock on a line holding `fragment`."""
    try:
        lines = (top / cited).read_text(encoding="utf-8").splitlines()
    except (OSError, UnicodeDecodeError):
        return f"cites {cited}, which is not there"
    if rust_kind(cited) == "whole" or front_test(cited):
        return f"cites {cited}, which is test code"
    end = len(lines)
    if rust_kind(cited) == "tail":
        mark = test_start(lines)
        end = len(lines) if mark is None else mark
    holding = [line for line in lines[:end] if fragment in line]
    if not holding:
        return f"cites `{fragment}`, which {cited}'s production code does not hold"
    if not any(CITED_READ.search(code(line)) for line in holding):
        return (
            f"cites `{fragment}` in {cited}, and no line holding it reads a clock: "
            "if the read moved behind a seam, the test passes its own time now"
        )
    return None


def allowed(top: Path) -> tuple[dict[str, int], list[str]]:
    listed: dict[str, int] = {}
    errors: list[str] = []
    path = top / "scripts" / "test-clock-allow.txt"
    for n, raw in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
        line = raw.split("#", 1)[0].strip()
        if not line:
            continue
        parts = line.split(None, 3)
        if len(parts) < 4 or not parts[1].isdigit():
            errors.append(
                f"test-clock-allow.txt:{n}: want `<path> <count> <kind> <reason>`: {raw}"
            )
            continue
        listed[parts[0]] = listed.get(parts[0], 0) + int(parts[1])
        kind, reason = parts[2], parts[3]
        if kind not in KINDS:
            errors.append(
                f"test-clock-allow.txt:{n}: kind `{kind}` is not one of {', '.join(KINDS)}: {raw}"
            )
        elif kind == "production":
            cite = EVIDENCE.match(reason)
            if cite is None:
                errors.append(
                    f"test-clock-allow.txt:{n}: a `production` entry starts its reason with "
                    f"where production reads the clock, `<path>: <fragment>`: {raw}"
                )
            elif (wrong := evidence(top, cite.group(1), cite.group(2))) is not None:
                errors.append(f"test-clock-allow.txt:{n}: {parts[0]} {wrong}")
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
            "read with its kind and reason in scripts/test-clock-allow.txt (a "
            "`production` one with where production reads the clock).",
            file=sys.stderr,
        )
        return 1
    print(f"test-clock: ok ({sum(counts.values())} listed reads in {len(counts)} files)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
