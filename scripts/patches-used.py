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
import sys
import tomllib

ROOT = sys.argv[1] if len(sys.argv) > 1 else os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def toml(*path):
    with open(os.path.join(ROOT, *path), "rb") as file:
        return tomllib.load(file)


patches = [(key, spec) for table in toml("Cargo.toml").get("patch", {}).values() for key, spec in table.items()]
locked = toml("Cargo.lock").get("package", [])
failures, used = [], []
for key, spec in patches:
    name = spec.get("package", key)
    if "path" not in spec:
        failures.append(f"the patch of {name} names no folder, and this check reads folders alone: teach it, or vendor the crate")
        continue
    folder = spec["path"]
    version = toml(folder, "Cargo.toml")["package"]["version"]
    copies = [(crate["version"], crate.get("source")) for crate in locked if crate["name"] == name]
    if copies == [(version, None)]:
        used.append(name)
        continue
    said = " and ".join(f"{at} from {source or 'a folder'}" for at, source in copies) or "none"
    failures.append(
        f"{folder} is {name} {version}, and Cargo.lock holds {said}, so knobas builds one without the patch. After an "
        f"upgrade, make {folder} again from the version the lockfile wants (its KNOBAS.md says how); otherwise move "
        f"the lockfile to {version}"
    )
if not patches:
    failures.append("Cargo.toml patches no crate: remove this check with the last patch")
for failure in failures:
    print(f"patches-used: {failure}", file=sys.stderr)
if failures:
    sys.exit(1)
print(f"patches-used: ok, {', '.join(used)} built from its folder")
