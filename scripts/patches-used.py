#!/usr/bin/env python3
"""Fail where a patched crate isn't the copy knobas builds (#3122).

`[patch.crates-io]` in `Cargo.toml` puts a folder of ours in a crate's place
(`vendor/sqlx-core`, the Windows socket). Cargo takes it only where its version
is the one `Cargo.lock` wants. Where it isn't, cargo warns, downloads the
published crate and goes on, so every test on a Mac or Linux passes without
the patch. This reads the files alone and runs no cargo: for each patch,
`Cargo.lock` has to name that crate once, at the folder's version, with no
`source` (cargo writes one for every crate it downloads).

Usage: patches-used.py [ROOT]      (default: this repository)
"""

import os
import re
import sys

ROOT = sys.argv[1] if len(sys.argv) > 1 else os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def read(*path):
    with open(os.path.join(ROOT, *path), encoding="utf-8") as file:
        return file.read()


def section(text, header):
    """The lines of `[header]`, up to the next table."""
    found = re.search(r"^\[%s\]\n(.*?)(?=^\[|\Z)" % re.escape(header), text, re.M | re.S)
    return found.group(1) if found else ""


def value(text, key):
    found = re.search(r'^%s = "([^"]*)"' % key, text, re.M)
    return found.group(1) if found else None


patches = re.findall(r'^([\w-]+) = \{[^}\n]*\bpath = "([^"]+)"', section(read("Cargo.toml"), "patch.crates-io"), re.M)
locked = [block.split("\n\n")[0] for block in read("Cargo.lock").split("[[package]]\n")[1:]]
failures = []
for name, folder in patches:
    version = value(section(read(folder, "Cargo.toml"), "package"), "version")
    copies = [(value(block, "version"), value(block, "source")) for block in locked if value(block, "name") == name]
    if copies != [(version, None)]:
        said = ", ".join(f"{at} from {source or 'a folder'}" for at, source in copies) or "none"
        failures.append(
            f"{folder} is {name} {version}, and Cargo.lock holds {said}: the patch isn't built. Move the crates "
            f"that ask for {name} to the version that wants {version} (`cargo update <crate> --precise <version>`)"
        )
if not patches:
    failures.append("Cargo.toml names no patched crate with a path: remove this check with the last patch")
for failure in failures:
    print(f"patches-used: {failure}", file=sys.stderr)
if failures:
    sys.exit(1)
print(f"patches-used: ok, {', '.join(name for name, _ in patches)} built from its folder")
