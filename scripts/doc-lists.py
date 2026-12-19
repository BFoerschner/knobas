#!/usr/bin/env python3
"""Hold the hand-written tables that list a part of the tree to that tree (#1919).

Each table below names, in its first column, every member of something the
tree holds. Nothing else connects them: `members = ["crates/*"]` is a glob, a
lib directory or a `*-live` recipe is added without touching the doc, and three
crates went without a row for months. Each check runs both ways: a member with
no row, and a row naming no member.

  docs/development.md   Crates       every directory under crates/ with a Cargo.toml
  docs/development.md   Frontend     every directory under app/src/lib/; every
                                     `app/...` path a row names exists
  testenv/README.md     live suites  every public justfile recipe named `<x>-live[-<y>]`
  testenv/README.md     live-up      every product `_live_main` in testenv/live-lib.sh knows

The glossary's anchors are held here too (#2693), so that a link to a term
lands on the term: GitHub gives a bold line no anchor of its own.

  CONTEXT.md            every term   `<a id="external-adapter"></a>` on the line
                                     above `**External adapter**:`
  CONTEXT.md, README.md and docs/    every link to a term or heading of the
                                     glossary names one that is there

The id is the bold words in lower case, each run of other characters a hyphen.
Where two terms share the bold words, one that has a qualifier adds it:
`**Note** (on a card or a field):` is `note-on-a-card-or-a-field`. Further
anchors above the first are a term's second names. A heading has GitHub's own
id, and a link takes the first of two equal ones, so a term may share a
heading's only directly below it (`## Estate`, `**Estate**:`).

The tree is what git lists (tracked, or untracked and not ignored) and is still
on disk, so an ignored `target/` or a directory a branch switch left empty does
not count. Exit 1 naming each miss. Run with `python3 -I scripts/doc-lists.py`
(in `just docs-check`, `check` and `check-front`).
"""
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DEV_MD = "docs/development.md"
TESTENV_README = "testenv/README.md"
GLOSSARY = "CONTEXT.md"
ANCHOR = re.compile(r'<a id="([a-z0-9-]+)"></a>')


def tree_files():
    out = subprocess.run(
        ["git", "-C", str(ROOT), "ls-files", "-z", "--cached", "--others", "--exclude-standard"],
        check=True, capture_output=True, text=True,
    ).stdout
    return [f for f in out.split("\0") if f and (ROOT / f).is_file()]


def first_column(doc, header):
    """The backticked names in the first cell of each row of the table whose
    header row starts with `header`. Raises if there is not exactly one."""
    lines = (ROOT / doc).read_text().splitlines()
    starts = [i for i, l in enumerate(lines) if l.startswith(header)]
    if len(starts) != 1:
        raise LookupError(f"{doc}: {len(starts)} tables start `{header}`, wanted 1")
    rows = []
    for line in lines[starts[0] + 1 :]:
        if not line.startswith("|"):
            break
        cell = line.split("|")[1]
        if re.fullmatch(r"\s*:?-+:?\s*", cell):
            continue
        rows.append(re.findall(r"`([^`]+)`", cell))
    return rows


def expand(path):
    """`a/{b,c}/` -> [`a/b/`, `a/c/`]; one brace group is all the tables use."""
    m = re.search(r"\{([^{}]*)\}", path)
    if not m:
        return [path]
    return [path[: m.start()] + part + path[m.end() :] for part in m.group(1).split(",")]


def both_ways(where, have, named, what):
    """Misses between the members the tree has and the names the table gives."""
    misses = [f"{where}: `{n}` has no row ({what})" for n in sorted(have - named)]
    misses += [f"{where}: the row `{n}` names nothing that exists ({what})" for n in sorted(named - have)]
    return misses


def crates(files):
    have = {m.group(1) for f in files if (m := re.fullmatch(r"crates/([^/]+)/Cargo\.toml", f))}
    named = {n for row in first_column(DEV_MD, "| Crate | What it is |") for n in row}
    return both_ways(f"{DEV_MD}, Crates", have, named, "a directory under crates/ with a Cargo.toml")


def frontend(files):
    """Every lib directory has a row, and every path a row names exists (a
    row may name a file, or a directory outside lib/, as `App.svelte`'s does)."""
    named = {p for row in first_column(DEV_MD, "| Path | What lives there |") for n in row for p in expand(n)}
    exists = {p for p in named if (any(f.startswith(p) for f in files) if p.endswith("/") else p in files)}
    dirs = {m.group(1) for f in files if (m := re.match(r"(app/src/lib/[^/]+/)", f))}
    where = f"{DEV_MD}, Frontend"
    return both_ways(where, dirs, dirs & named, "a directory under app/src/lib/") + both_ways(
        where, exists, named, "a path under app/"
    )


def live_suites(_files):
    # A recipe header at column 0: `name:`, `name param="x":`, quiet `@name:`;
    # not `name := value`. Private `_x-live-y` helpers start with `_` and are
    # skipped on purpose: they are not suites.
    recipes = set()
    for line in (ROOT / "justfile").read_text().splitlines():
        m = re.match(r"@?([a-z][a-z0-9_-]*)(\s[^:]*)?:(?!=)", line)
        if m and re.search(r".-live(-|$)", m.group(1)):
            recipes.add(m.group(1))
    named = set()
    for row in first_column(TESTENV_README, "| Recipe | Suite |"):
        named |= {n.removeprefix("just ") for n in row if n.startswith("just ")}
    return both_ways(f"{TESTENV_README}, live suites", recipes, named, "a justfile recipe named <x>-live")


def live_products(_files):
    text = (ROOT / "testenv/live-lib.sh").read_text()
    body = re.search(r"^_live_main\(\) \{\n(.*?)^\}", text, re.M | re.S)
    if not body:
        raise LookupError("testenv/live-lib.sh: no `_live_main() {` to read the products from")
    have = set(re.findall(r"^\s+([a-z0-9-]+)\) echo ", body.group(1), re.M))
    if not have:
        raise LookupError("testenv/live-lib.sh: `_live_main` names no product")
    named = {n for row in first_column(TESTENV_README, "| Product | `live-up` starts |") for n in row}
    return both_ways(f"{TESTENV_README}, live-up", have, named, "a product testenv/live-lib.sh's _live_main knows")


def slug(words):
    return re.sub(r"[^a-z0-9]+", "-", words.lower()).strip("-")


def glossary(files):
    if GLOSSARY not in files:
        raise LookupError(f"{GLOSSARY}: no such file")
    lines = (ROOT / GLOSSARY).read_text().splitlines()
    misses, terms, anchors, headings = [], [], [], {}
    for at, line in enumerate(lines):
        if m := re.fullmatch(r"\*\*([^*]+)\*\*(?: \((.+)\))?:", line):
            terms.append((at, slug(m.group(1)), slug(m.group(2) or "")))
        elif line.startswith("**"):
            misses.append(f"{GLOSSARY}:{at + 1}: starts in bold and is no term line, `**Term**:` or `**Term** (qualifier):`: {line[:60]}")
        elif m := ANCHOR.fullmatch(line):
            anchors.append((at, m.group(1)))
        elif m := re.fullmatch(r"#+ (.+)", line):
            # GitHub's own id for a heading: punctuation dropped, each space a hyphen.
            headings[re.sub(r"[^\w\- ]", "", m.group(1).lower()).replace(" ", "-")] = at
    if not terms:
        raise LookupError(f"{GLOSSARY}: no term line `**Term**:`")

    names = [name for _, name, _ in terms]
    for at, name, qualifier in terms:
        want = f"{name}-{qualifier}" if qualifier and names.count(name) > 1 else name
        if at == 0 or lines[at - 1] != f'<a id="{want}"></a>':
            misses.append(f'{GLOSSARY}:{at + 1}: no <a id="{want}"></a> on the line above {lines[at]}')
    ids = [i for _, i in anchors]
    misses += [f"{GLOSSARY}: `{i}` is the id of {ids.count(i)} anchors; drop the stray one, or give one of two terms a qualifier" for i in sorted(set(ids)) if ids.count(i) > 1]
    term_lines = {at for at, _, _ in terms}
    for at, i in anchors:
        below = at + 1
        while below < len(lines) and ANCHOR.fullmatch(lines[below]):
            below += 1
        if below not in term_lines:
            misses.append(f"{GLOSSARY}:{at + 1}: the anchor `{i}` stands above no term")
        if i in headings and (headings[i] > at or any(l and not ANCHOR.fullmatch(l) for l in lines[headings[i] + 1 : at])):
            misses.append(f"{GLOSSARY}:{at + 1}: the anchor `{i}` is also the heading `{lines[headings[i]]}`, and a link reaches only the first of them; move the term directly below it, or rename one")
    return misses + glossary_links(files, {*headings, *ids})


def glossary_links(files, targets):
    """Every link to the glossary, in it, in README.md and under docs/, that
    names none of TARGETS."""
    misses = []
    for doc in [GLOSSARY] + [f for f in files if f == "README.md" or re.fullmatch(r"docs/.*\.md", f)]:
        for at, line in enumerate((ROOT / doc).read_text().splitlines()):
            found = re.findall(r"(CONTEXT\.md)#([^\s)\]`\"'<>,;]*)", line)
            if doc == GLOSSARY:
                found += re.findall(r"\]\(()#([^\s)]*)", line)
            misses += [f"{doc}:{at + 1}: links {prefix}#{i}, which no term or heading of {GLOSSARY} has" for prefix, i in found if i.rstrip(".:") not in targets]
    return misses


def main():
    files = tree_files()
    misses = []
    for check in (crates, frontend, live_suites, live_products, glossary):
        try:
            misses += check(files)
        except LookupError as e:
            misses.append(str(e))
    if misses:
        print("doc-lists: FAILED, a table and the tree disagree, or a glossary anchor or link is wrong:", file=sys.stderr)
        for m in misses:
            print(f"  {m}", file=sys.stderr)
        print("doc-lists: add or remove the row (or fix the table's header the check finds it by), or correct the anchor or the link", file=sys.stderr)
        return 1
    print("doc-lists: ok")
    return 0


if __name__ == "__main__":
    sys.exit(main())
