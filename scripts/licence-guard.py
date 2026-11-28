#!/usr/bin/env python3
"""Fail on a GPL, LGPL or AGPL licence among knobas's dependencies (#2642).

Björn, 2026-11-28: "I do not want gpl/gnu stuff in my codebase." This reads
every package in `Cargo.lock` (all targets, through `cargo metadata`) and in
`app/package-lock.json` (dependencies and devDependencies alike) and fails
on one whose licence leaves knobas no choice but a GPL-family one:

- an SPDX expression is evaluated: `A OR B` passes when either side does,
  `A AND B` when both do, `A WITH exception` as `A` (a GCC runtime exception
  is still GNU); Cargo's old `A/B` means `A OR B`;
- a licence is GPL-family when its identifier starts with `GPL`, `LGPL` or
  `AGPL` (any version, `-only`, `-or-later` or `+`);
- an expression that doesn't parse (`MIT GPL-3.0`, `(MIT`) fails;
- a package that names no licence fails too, until a line in
  `scripts/licence-allow.txt` says what its files say.

`scripts/licence-allow.txt` holds the exceptions, each with its reason:
`clarify <ecosystem> <name>@<version> <spdx>` gives the licence of a package
whose metadata names none, and `allow <ecosystem> <name>@<version>` accepts
a GPL-family package Björn ruled on. A version bump drops out of the list on
purpose, so the new version is read again. A line nothing matches fails too,
so the list can't go stale.

Usage: licence-guard.py [cargo|npm]...      (default: both)
Env:   KNOBAS_LICENCE_CARGO_METADATA  a `cargo metadata` JSON file to read
                                      instead of running cargo (the test)
       KNOBAS_LICENCE_NPM_LOCK        a package-lock.json to read instead
       KNOBAS_LICENCE_ALLOW           an allow file to read instead
"""

import json
import os
import re
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
GPL_FAMILY = re.compile(r"^(A|L)?GPL", re.IGNORECASE)


def tokens(expression):
    expression = expression.replace("/", " OR ")
    return re.findall(r"\(|\)|[^\s()]+", expression)


def acceptable(expression):
    """Whether the SPDX `expression` lets knobas take it under a licence
    outside the GPL family."""
    toks = tokens(expression)
    pos = 0

    def peek():
        return toks[pos].upper() if pos < len(toks) else None

    def take():
        nonlocal pos
        pos += 1
        return toks[pos - 1]

    def atom():
        if peek() == "(":
            take()
            ok = disjunction()
            if peek() != ")":
                raise ValueError("unbalanced parenthesis")
            take()
            return ok
        if peek() in (None, ")", "AND", "OR", "WITH"):
            raise ValueError("a licence is missing")
        licence = take()
        if peek() == "WITH":
            take()
            if peek() in (None, "(", ")", "AND", "OR", "WITH"):
                raise ValueError("an exception is missing")
            take()
        return not GPL_FAMILY.match(licence)

    def conjunction():
        ok = atom()
        while peek() == "AND":
            take()
            ok = atom() and ok
        return ok

    def disjunction():
        ok = conjunction()
        while peek() == "OR":
            take()
            ok = conjunction() or ok
        return ok

    # A malformed expression, such as two licences with no operator between
    # them or an unbalanced parenthesis, is not read as its first licence:
    # it fails, so the guard can't be passed by a typo.
    try:
        ok = disjunction()
    except ValueError:
        return False
    return ok and pos == len(toks)


def allow_list(path):
    clarify, allow = {}, set()
    with open(path, encoding="utf-8") as lines:
        for number, line in enumerate(lines, 1):
            line = line.split("#", 1)[0].strip()
            if not line:
                continue
            words = line.split()
            if words[0] == "clarify" and len(words) == 4:
                clarify[(words[1], words[2])] = words[3]
            elif words[0] == "allow" and len(words) == 3:
                allow.add((words[1], words[2]))
            else:
                sys.exit(f"error: {path}:{number}: neither `clarify <ecosystem> <name>@<version> <spdx>` nor `allow <ecosystem> <name>@<version>`")
    return clarify, allow


def cargo_packages():
    given = os.environ.get("KNOBAS_LICENCE_CARGO_METADATA")
    if given:
        with open(given, encoding="utf-8") as file:
            metadata = json.load(file)
    else:
        out = subprocess.run(
            ["cargo", "metadata", "--format-version", "1", "--locked",
             "--manifest-path", os.path.join(ROOT, "Cargo.toml")],
            check=True, capture_output=True, text=True,
        ).stdout
        metadata = json.loads(out)
    members = set(metadata.get("workspace_members", []))
    for package in metadata["packages"]:
        if package["id"] in members:
            continue
        yield f"{package['name']}@{package['version']}", package.get("license")


def npm_packages():
    path = os.environ.get("KNOBAS_LICENCE_NPM_LOCK") or os.path.join(ROOT, "app", "package-lock.json")
    with open(path, encoding="utf-8") as file:
        lock = json.load(file)
    for where, package in lock.get("packages", {}).items():
        if not where or package.get("link"):
            continue
        name = package.get("name") or where.rsplit("node_modules/", 1)[-1]
        licence = package.get("license")
        if isinstance(licence, dict):
            licence = licence.get("type")
        yield f"{name}@{package.get('version')}", licence


def main(argv):
    ecosystems = argv[1:] or ["cargo", "npm"]
    readers = {"cargo": cargo_packages, "npm": npm_packages}
    if any(e not in readers for e in ecosystems):
        sys.exit(__doc__.split("Usage:", 1)[1])
    allow_path = os.environ.get("KNOBAS_LICENCE_ALLOW") or os.path.join(ROOT, "scripts", "licence-allow.txt")
    clarify, allow = allow_list(allow_path)
    used = set()
    failures = []
    counted = {}
    for ecosystem in ecosystems:
        seen = set()
        for package, licence in readers[ecosystem]():
            key = (ecosystem, package)
            if key in seen:
                continue
            seen.add(key)
            if not licence and key in clarify:
                used.add(key)
                licence = clarify[key]
            if not licence:
                failures.append(f"{ecosystem} {package} names no licence: read its files and add `clarify {ecosystem} {package} <spdx>` to {os.path.relpath(allow_path, ROOT)}")
            elif not acceptable(licence):
                if key in allow:
                    used.add(key)
                else:
                    failures.append(f"{ecosystem} {package} is {licence}: GPL-family only, which knobas takes none of (#2642), or not an SPDX expression")
        counted[ecosystem] = len(seen)
    for ecosystem, package in sorted((set(clarify) | allow) - used):
        if ecosystem in ecosystems:
            failures.append(f"{os.path.relpath(allow_path, ROOT)} names {ecosystem} {package}, which no longer needs it: remove the line")
    summary = ", ".join(f"{n} {e} packages" for e, n in counted.items())
    if failures:
        for failure in failures:
            print(f"FAIL {failure}")
        print(f"licence-guard: {len(failures)} of {summary} failed", file=sys.stderr)
        return 1
    print(f"licence-guard: ok, no GPL, LGPL or AGPL licence among {summary}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
