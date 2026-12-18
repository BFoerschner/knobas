#!/usr/bin/env python3
"""A released minor of `knobas:adapter` takes no further addition (#2968).

Usage: python3 -I scripts/interface-gates.py BASE [HEAD]   (HEAD: `HEAD`)

BASE is the newest release the branch carries (`scripts/release-base.sh`).
An addition that crosses only inside JSON changes no WIT file, so the freeze
check on the released worlds does not see it. What shows it is its version
gate: the `*_FROM: Version` constant under `crates/knobas-wasm-host/src/` that
keeps the addition from a component built before it. So, reading both
revisions from git and building nothing:

- a gate BASE does not have must name a minor above the one BASE's
  `wit/adapter.wit` declares. The patch does not count, as in
  `Version::before`.
- a gate BASE has keeps its name and its version. Moving it, up or down,
  changes what a component built for a released minor is given.

Gates are matched by name, not by file, so one may move between modules; two
of one name cannot be told apart and fail. A constant counts wherever its line
starts with `const` or `pub… const`, test code included, so a comment does not.

What it cannot see: an addition with no gate at all. That is a defect of its
own, which the review of a frozen-surface PR looks for (`interface.md`).

Exit 1 naming each constant, 2 when a revision cannot be read.
"""
import re
import subprocess
import sys

SRC = "crates/knobas-wasm-host/src"
WIT = "crates/knobas-wasm-host/wit/adapter.wit"
RULE = "docs/adapters/reference/interface.md, *A minor version only adds*"
GATE = re.compile(
    r"^[ \t]*(?:pub(?:\([^)]*\))?\s+)?const\s+(\w+_FROM)\s*:\s*(?:\w+::)*Version\s*=\s*([^;]*);",
    re.M,
)


class Unreadable(Exception):
    pass


def git(*args, ok=(0,)):
    # Every path here counts from the top of the repository, wherever this runs.
    run = subprocess.run(["git", *args], capture_output=True, text=True)
    if run.returncode not in ok:
        raise Unreadable(run.stderr.strip() or f"git {args[0]} failed")
    return run.stdout


def interface(rev):
    """The version `rev`'s world in development declares."""
    found = re.search(r"^package knobas:adapter@(\d+)\.(\d+)\.(\d+);", git("show", f"{rev}:{WIT}"), re.M)
    if not found:
        raise Unreadable(f"{rev}:{WIT} declares no knobas:adapter version")
    return tuple(map(int, found.groups()))


def version(value):
    """`Version { major: 1, minor: 20, patch: 0 }` as a tuple, else None."""
    parts = dict(re.findall(r"\b(major|minor|patch)\s*:\s*(\d+)\b", value))
    return tuple(int(parts[k]) for k in ("major", "minor", "patch")) if len(parts) == 3 else None


def gates(rev):
    """Every gate of `rev`: name -> [(file, version or None)]."""
    found = {}
    # 1: the revision has no such constant.
    files = git("grep", "-lzE", "--full-name", "_FROM", rev, "--", f":(top){SRC}/*.rs", ok=(0, 1)).split("\0")
    for path in (f.removeprefix(f"{rev}:") for f in files if f):
        for name, value in GATE.findall(git("show", f"{rev}:{path}")):
            found.setdefault(name, []).append((path, version(value)))
    return found


def spell(v):
    return ".".join(map(str, v)) if v else "a version this cannot read"


def problems(base, head):
    released = interface(base)
    was, now = gates(base), gates(head)
    if not now:
        raise Unreadable(f"{head} has no *_FROM: Version constant under {SRC}/; the pattern here no longer matches")
    for name, places in sorted(now.items()):
        path, v = places[0]
        if len(places) > 1:
            yield path, f"{name} is declared {len(places)} times ({', '.join(p for p, _ in places)}); give each gate its own name"
        elif v is None:
            yield path, f"{name} does not spell its version as Version {{ major, minor, patch }}, so it cannot be checked"
        elif name in was:
            old = was[name][0][1]
            if v != old:
                yield path, (
                    f"{name} names {spell(v)}, and {base} released it at {spell(old)}. A released gate does not "
                    f"move: put it back, and gate a new addition with a constant of its own"
                )
        elif v[:2] <= released[:2]:
            yield path, (
                f"{name} names {spell(v)}, and {base} released knobas:adapter@{spell(released)}, which takes no "
                f"further addition: name the next minor. A released gate under a new name keeps its old name"
            )
    for name in sorted(was.keys() - now.keys()):
        path, old = was[name][0]
        yield path, f"{name}, released in {base} at {spell(old)}, is gone: put it back under that name"


def main():
    if len(sys.argv) not in (2, 3):
        print(__doc__, file=sys.stderr)
        return 2
    base, head = sys.argv[1], (sys.argv[2:] or ["HEAD"])[0]
    try:
        found = list(problems(base, head))
        if not found:
            print(f"interface-gates: ok, {len(gates(head))} version gates, each as {base} released it or above {spell(interface(base))}")
            return 0
    except Unreadable as e:
        print(f"interface-gates: {e}", file=sys.stderr)
        return 2
    for path, what in found:
        print(f"::error file={path}::{path}: {what}")
    print(f"interface-gates: FAILED against {base}. The rule: {RULE}")
    return 1


if __name__ == "__main__":
    sys.exit(main())
