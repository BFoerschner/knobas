#!/usr/bin/env python3
"""The PostgreSQL archive a release installer carries, made from upstream's.

`scripts/fetch-postgres.sh` downloads theseus's archive, checks it against
`crates/knobas-app/postgresql/archives.sha256`, and runs this on it: the same
archive less every path `crates/knobas-db/left-out.txt` names (psql, GNU
readline and the archives' other GPL and GNU files, and the Mac's JIT;
docs/decisions/2026-11-14-knobas-ships-its-postgresql.md, *No GPL or GNU file*).

The result is a function of upstream's bytes and the list alone: members keep
upstream's order, names, modes, owners and times, the tar is written in GNU
format, and the gzip header carries no time or name. Its SHA-256 is taken
over the tar inside the gzip, not the gzip itself, because zlib's output may
differ between builds of it (zlib-ng, Windows' Python), while the tar can't.
`crates/knobas-app/postgresql/bundled.sha256` pins that hash per target, and
`scripts/check-bundled-postgres.sh` checks each installer's copy against it.

A path that would be left dangling refuses the repack: a hard link or a
symlink kept in the archive whose target the list leaves out.

Usage:
  repack-postgres.py repack <upstream.tar.gz> <out.tar.gz> <left-out.txt>
      writes <out.tar.gz> and prints the SHA-256 of its tar
  repack-postgres.py hash <archive.tar.gz>
      prints the SHA-256 of the tar inside <archive.tar.gz>
  repack-postgres.py list <archive.tar.gz> <left-out.txt>
      prints each path in <archive.tar.gz> the list leaves out; exits 1 if any
"""

import gzip
import hashlib
import posixpath
import sys
import tarfile


def prefixes(path):
    with open(path, encoding="utf-8") as lines:
        return [
            line.strip()
            for line in lines
            if line.strip() and not line.strip().startswith("#")
        ]


def inside(name):
    """`top/a/b` as `a/b`: upstream's archives hold one top-level directory,
    which knobas's extractor strips. `None` for the top directory itself."""
    parts = name.rstrip("/").split("/", 1)
    return parts[1] if len(parts) == 2 and parts[1] else None


def left_out(name, out):
    rest = inside(name)
    return rest is not None and any(rest.startswith(prefix) for prefix in out)


class Hashing:
    """A writable file that hashes what goes through it."""

    def __init__(self, into):
        self.into = into
        self.sha = hashlib.sha256()

    def write(self, data):
        self.sha.update(data)
        return self.into.write(data)

    def flush(self):
        self.into.flush()


def repack(upstream, out_path, list_path):
    out = prefixes(list_path)
    with open(out_path, "wb") as raw:
        # No name and no time in the gzip header, so it doesn't vary by run.
        with gzip.GzipFile(filename="", mode="wb", fileobj=raw, mtime=0, compresslevel=9) as gz:
            hashing = Hashing(gz)
            with tarfile.open(upstream, "r:gz") as source, tarfile.open(
                fileobj=hashing, mode="w|", format=tarfile.GNU_FORMAT
            ) as target:
                dropped = 0
                for member in source:
                    if left_out(member.name, out):
                        dropped += 1
                        continue
                    if member.islnk() and left_out(member.linkname, out):
                        sys.exit(f"error: {member.name} is a hard link to {member.linkname}, which left-out.txt leaves out")
                    if member.issym():
                        to = posixpath.normpath(posixpath.join(posixpath.dirname(member.name), member.linkname))
                        if left_out(to, out):
                            sys.exit(f"error: {member.name} links to {member.linkname}, which left-out.txt leaves out")
                    data = source.extractfile(member) if member.isreg() else None
                    target.addfile(member, data)
    if dropped == 0:
        sys.exit(f"error: left-out.txt names nothing in {upstream}; is it an upstream archive?")
    print(hashing.sha.hexdigest())


def tar_hash(archive):
    sha = hashlib.sha256()
    with gzip.open(archive, "rb") as tar:
        while chunk := tar.read(1 << 20):
            sha.update(chunk)
    print(sha.hexdigest())


def list_left_out(archive, list_path):
    out = prefixes(list_path)
    found = 0
    with tarfile.open(archive, "r:gz") as source:
        for member in source:
            if left_out(member.name, out):
                print(member.name)
                found += 1
    sys.exit(1 if found else 0)


def main(argv):
    if len(argv) == 5 and argv[1] == "repack":
        repack(argv[2], argv[3], argv[4])
    elif len(argv) == 3 and argv[1] == "hash":
        tar_hash(argv[2])
    elif len(argv) == 4 and argv[1] == "list":
        list_left_out(argv[2], argv[3])
    else:
        sys.exit(__doc__.split("Usage:", 1)[1])


if __name__ == "__main__":
    main(sys.argv)
