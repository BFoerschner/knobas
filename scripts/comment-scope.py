#!/usr/bin/env python3
"""What changed in each Rust or WIT file between a base commit and HEAD: code,
or only comments (Björn, 2026-12-12). `scripts/gate-scope.sh` asks it to pick
the `comments` and `doc-comments` scopes, and `just check-doc-comments` asks it
which crates to lint and doc-test.

Usage: scripts/comment-scope.py <base commit> <path>...   (run in the repo root)

Prints one line per path, `<verdict>\t<path>\t<why>`:

  code      tokens other than comments changed, or the file was added or removed
  read      only comments changed, but something reads the file as text
  frozen    a WIT world a release declared (CI's freeze check holds it byte for byte)
  doc-ts    a doc comment changed in a file that derives ts-rs's `TS`
  doc       a doc comment changed (`///`, `//!`, `/** */`, `/*! */`)
  plain     only plain comments (or whitespace between tokens) changed

The comparison is on tokens, not lines: a `//` inside a string literal (a
raw string holding a test's expected text, say) is part of the string, so
changing it is a code change. The tokenizer knows string, raw string, byte
and C string literals, char literals against lifetimes, and nested block
comments; whitespace between tokens is dropped (`cargo fmt --check` in the
comment scopes holds the layout).

A file read as text: a literal naming it (`include_str!("../src/x.rs")`,
`read("src/source.rs")`, a JS test's `"crates/.../protocol.rs"`) in crates/,
app/src, scripts/, testenv/ or extension/, resolved against the reader's
folder, its crate and the repo root, or, for a Rust reader, matched as a
path suffix when it resolves nowhere; or a folder that a Rust file which
walks folders (`read_dir`) joins to `CARGO_MANIFEST_DIR`. A reader that
strips `//` comments first (`scan.rs`, `wiring.rs`) does not count for a
change confined to `//` comments; a block comment still reaches it. Such tests compare text, comments
included (`loose_files.rs` holds the adapter guide's code blocks to the
fixture's source line for line), and only the full gate runs them. WIT files
are exempt: their readers are wit-parser, through the two crates' `bindgen!`
and `generate!`, and the SDK's package-line test, and none reads a plain
comment.
"""
import os
import re
import subprocess
import sys

DOC_TS = re.compile(r"#\[derive\([^\]]*\bTS\b|#\[ts\(")
CURRENT_WIT = "crates/knobas-wasm-host/wit/"


def tokens(text):
    """Every token of Rust or WIT source as (kind, text), kind `code`, `doc`
    or `plain`; whitespace is dropped. ValueError on an unterminated literal
    or comment."""
    out, i, n = [], 0, len(text)

    def string_end(j):  # j just past the opening quote
        while j < n:
            if text[j] == "\\":
                j += 2
            elif text[j] == '"':
                return j + 1
            else:
                j += 1
        raise ValueError("unterminated string")

    while i < n:
        c = text[i]
        if c.isspace():
            i += 1
        elif text.startswith("//", i):
            j = text.find("\n", i)
            j = n if j < 0 else j
            body = text[i:j]
            doc = (body.startswith("///") and not body.startswith("////")) or body.startswith("//!")
            out.append(("doc" if doc else "plain", body))
            i = j
        elif text.startswith("/*", i):
            depth, j = 1, i + 2
            while depth:
                if j >= n:
                    raise ValueError("unterminated block comment")
                if text.startswith("/*", j):
                    depth, j = depth + 1, j + 2
                elif text.startswith("*/", j):
                    depth, j = depth - 1, j + 2
                else:
                    j += 1
            body = text[i:j]
            doc = (body.startswith("/**") and not body.startswith("/***") and body != "/**/") or body.startswith("/*!")
            out.append(("doc" if doc else "plain", body))
            i = j
        elif c == '"':
            j = string_end(i + 1)
            out.append(("code", text[i:j]))
            i = j
        elif c == "'":
            if text.startswith("\\", i + 1):  # '\n', '\'', '\u{..}'
                j = text.find("'", i + 3)
                if j < 0:
                    raise ValueError("unterminated char literal")
                j += 1
            elif i + 2 < n and text[i + 2] == "'":  # 'x', '"'
                j = i + 3
            else:  # a lifetime or a label
                j = i + 1
                while j < n and (text[j].isalnum() or text[j] == "_"):
                    j += 1
            out.append(("code", text[i:j]))
            i = j
        elif c.isalnum() or c == "_":
            j = i
            while j < n and (text[j].isalnum() or text[j] == "_"):
                j += 1
            word = text[i:j]
            if word in ("r", "br", "cr") and j < n and text[j] in '#"':
                k = j
                while k < n and text[k] == "#":
                    k += 1
                if k < n and text[k] == '"':  # r"..", r#".."#
                    close = '"' + "#" * (k - j)
                    end = text.find(close, k + 1)
                    if end < 0:
                        raise ValueError("unterminated raw string")
                    j = end + len(close)
            elif word in ("b", "c") and j < n and text[j] == '"':
                j = string_end(j + 1)
            elif word == "b" and j < n and text[j] == "'":
                if text.startswith("\\", j + 1):
                    j = text.find("'", j + 3) + 1
                else:
                    j += 3
                if j <= 0:
                    raise ValueError("unterminated byte literal")
            out.append(("code", text[i:j]))
            i = j
        else:
            out.append(("code", c))
            i += 1
    return out


def git(*args):
    return subprocess.run(["git", *args], capture_output=True, check=False)


def blob(rev, path):
    """The file's text at REV, or None when it does not exist there."""
    got = git("show", f"{rev}:{path}")
    return got.stdout.decode("utf-8", "surrogateescape") if got.returncode == 0 else None


def crate_of(path):
    parts = path.split("/")
    return "/".join(parts[:2]) if len(parts) > 2 and parts[0] == "crates" else parts[0]


# A path literal ending in .rs, and one that may be a folder.
RS_LITERAL = re.compile(r"""["'`]([A-Za-z0-9_.@+/-]*\.rs)["'`]""")
DIR_LITERAL = re.compile(r"""["'`]([A-Za-z0-9_.@+/-]+)["'`]""")
WALKS = re.compile(r"read_dir|walkdir")
# A whole stripper, or a cut at the first `//` of a line. `starts_with("//")`
# drops whole comment lines and keeps a trailing comment, so it is no stripper.
STRIPS = re.compile(r'fn strip_comments|\.(find|split|split_once)\("//"\)')
COMMENT_LINE = re.compile(r"^\s*(//|#(?![!\[])|\*|/\*)")
READER_DIRS = ("crates", "app/src", "scripts", "testenv", "extension")
READER_EXT = (".rs", ".ts", ".js", ".mjs", ".svelte", ".sh", ".py")


def text_readers(paths, line_only):
    """{path: why} for the paths something in the tree reads as text. A
    reader that strips `//` comments before it looks (it has a
    `strip_comments`, or cuts each line at its first `//`) does not read a
    path in LINE_ONLY, whose change is confined to `//` comments."""
    files = git("ls-files", "--", *READER_DIRS).stdout.decode().splitlines()
    wanted = set(paths)
    found = {}
    for reader in files:
        if not reader.endswith(READER_EXT) or not os.path.isfile(reader):
            continue
        with open(reader, encoding="utf-8", errors="replace") as f:
            text = f.read()
        walks = bool(WALKS.search(text))
        if ".rs" not in text and not walks:
            continue
        here, crate = os.path.dirname(reader), crate_of(reader)
        strips = bool(STRIPS.search(text))
        for line in text.splitlines():
            # `#[path = "x.rs"]` compiles a module; it reads no text.
            if COMMENT_LINE.match(line) or "#[path" in line:
                continue
            for lit in RS_LITERAL.findall(line):
                bases = (here, crate, ".")
                hits = {os.path.normpath(os.path.join(b, lit)) for b in bases} & wanted
                # Unresolved: a path built from a variable (`core_src.join(..)`). Only
                # a Rust reader's is matched by suffix; the app's and the scripts'
                # are fake repositories' paths (`src/lib.rs`) far more often.
                rust = reader.endswith(".rs")
                if rust and "/" in lit and not any(os.path.isfile(os.path.join(b, lit)) for b in bases):
                    tail = re.sub(r"^(\.\.?/)+", "", lit)
                    hits |= {p for p in wanted if p == tail or p.endswith("/" + tail)}
                for p in hits:
                    if not (strips and p in line_only):
                        found.setdefault(p, f"{reader} names it")
            if walks and "CARGO_MANIFEST_DIR" in line:
                for lit in DIR_LITERAL.findall(line):
                    d = os.path.normpath(os.path.join(crate, lit))
                    if os.path.isdir(d):
                        for p in wanted:
                            if p.startswith(d + "/") and not (strips and p in line_only):
                                found.setdefault(p, f"{reader} walks {d}")
    return found


def released_wit_versions():
    """Every `knobas:adapter` version a `v*` tag's development world declares."""
    tags = git("tag", "-l", "v*").stdout.decode().split()
    if not tags:
        return set()
    query = "".join(f"{t}:{CURRENT_WIT}adapter.wit\n" for t in tags).encode()
    out = subprocess.run(["git", "cat-file", "--batch"], input=query, capture_output=True, check=False).stdout
    return set(re.findall(rb"^package knobas:adapter@([^;\s]+);", out, re.M))


def main(base, paths):
    verdicts, line_only = {}, set()
    for path in paths:
        old, new = blob(base, path), blob("HEAD", path)
        if path.endswith(".wit") and not path.startswith(CURRENT_WIT):
            verdicts[path] = ("frozen", "a WIT world a release declared, frozen byte for byte")
            continue
        if old is None or new is None:
            verdicts[path] = ("code", "added or removed")
            continue
        try:
            a, b = tokens(old), tokens(new)
        except ValueError as e:
            verdicts[path] = ("code", f"does not tokenize: {e}")
            continue
        def keep(toks, kinds):
            return [t for t in toks if t[0] in kinds]
        if [t for t in a if not t[1].startswith("//")] == [t for t in b if not t[1].startswith("//")]:
            line_only.add(path)
        if keep(a, ("code",)) != keep(b, ("code",)):
            verdicts[path] = ("code", "tokens other than comments changed")
        elif keep(a, ("code", "doc")) != keep(b, ("code", "doc")):
            ts = path.endswith(".rs") and DOC_TS.search(new)
            verdicts[path] = ("doc-ts" if ts else "doc", "a doc comment changed" + (" beside a ts-rs `TS` derive" if ts else ""))
        else:
            verdicts[path] = ("plain", "only plain comments, or whitespace between tokens, changed")
    commented = [p for p, (v, _) in verdicts.items() if v in ("plain", "doc", "doc-ts")]
    wit = [p for p in commented if p.endswith(".wit")]
    if wit:
        head_wit = blob("HEAD", CURRENT_WIT + "adapter.wit") or ""
        version = re.search(r"^package knobas:adapter@([^;\s]+);", head_wit, re.M)
        if version and version.group(1).encode() in released_wit_versions():
            for p in wit:
                verdicts[p] = ("frozen", f"knobas:adapter@{version.group(1)} is declared by a release tag, frozen byte for byte")
    rust = [p for p in commented if p.endswith(".rs")]
    if rust:
        for p, why in text_readers(rust, line_only).items():
            verdicts[p] = ("read", f"read as text: {why}")
    for path in paths:
        verdict, why = verdicts[path]
        print(f"{verdict}\t{path}\t{why}")


if __name__ == "__main__":
    if len(sys.argv) < 3:
        sys.exit("usage: scripts/comment-scope.py <base commit> <path>...")
    main(sys.argv[1], sys.argv[2:])
