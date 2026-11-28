#!/usr/bin/env bash
# Fail unless the PostgreSQL archive knobas carries starts on this machine
# with nothing but the operating system's own libraries from the host: glibc
# and GCC's runtime and libkeyutils on Linux, `/usr/lib` and `/System` on
# macOS (docs/decisions/2026-11-23-linux-postgresql-carries-its-libraries.md;
# the GCC runtime and libkeyutils since #2642).
#
# theseus's 18.6.0 Linux build linked the host's libxml2.so.2, which Ubuntu
# 26.04 and Fedora 45 no longer ship (they have libxml2.so.16): knobas could
# not start its database there at all, and nothing in CI noticed, because the
# archive is only hashed and every Linux runner we used still had the library.
# So this checks two things:
#
#   1. Every shared library a program or library in the archive needs is in
#      the archive's own `lib/`, or is part of glibc itself, or is one of the
#      three GNU libraries knobas leaves to the host (`crates/knobas-db/left-out.txt`).
#      That holds on any host, so it fails on a runner that happens to have
#      the library too.
#      On macOS: every library is named relative to the archive (`@rpath`,
#      `@loader_path`, `@executable_path`) or lives in `/usr/lib` or
#      `/System`. theseus's 18.6.1 Mac build copies Homebrew's libraries in;
#      one left pointing at `/opt/homebrew` would start on its build machine
#      and on no user's Mac.
#   2. The server starts: initdb, a query that goes through libxml2 (in
#      single-user mode: the archive carries no psql since #2642), a start,
#      pg_dump (what the nightly backup runs), and a stop.
#
# `light.yml` runs it on the pinned Linux archive at every push, and
# `scripts/check-bundled-postgres.sh` on the copy inside each Linux and macOS
# bundle `release.yml` makes. Run it as a user other than root (initdb refuses
# root).
#
# Usage: scripts/check-postgres-starts.sh <postgresql-*.tar.gz>
set -euo pipefail

archive=${1:?usage: check-postgres-starts.sh <postgresql-*.tar.gz>}
[ -f "$archive" ] || { echo "error: no archive at $archive" >&2; exit 2; }
os=$(uname -s)
case "$os" in
  Linux | Darwin) ;;
  *) echo "error: no check for $os here; the Linux archive is checked on Linux, the Mac's on macOS" >&2; exit 2 ;;
esac

# glibc's own libraries: every Linux knobas runs on has them, and an archive
# that carried them would be wrong. Then the three GPL/LGPL libraries the
# bundled archive leaves out (#2642), which every host that runs knobas has:
# knobas-app links libgcc_s itself, its WebKitGTK pulls in libstdc++ and
# (through libsoup and krb5) libkeyutils, and the .deb and .rpm name all three.
# Anything else must come with the archive.
host_ok=" ld-linux-x86-64.so.2 libc.so.6 libm.so.6 libdl.so.2 libpthread.so.0 librt.so.1 libresolv.so.2 libutil.so.1 libanl.so.1 libgcc_s.so.1 libstdc++.so.6 libkeyutils.so.1 "

scratch=$(mktemp -d)
pg=""
cleanup() {
  if [ -n "$pg" ] && [ -f "$scratch/data/postmaster.pid" ]; then
    "$pg/bin/pg_ctl" -D "$scratch/data" -m immediate -w stop >/dev/null 2>&1 || true
  fi
  rm -rf "$scratch"
}
trap cleanup EXIT

pg="$scratch/pg"
mkdir -p "$pg"
# Upstream's layout: one top-level directory, which the app's extractor strips.
tar -xzf "$archive" -C "$pg" --strip-components=1

# 1. What the archive's binaries need, against what it carries.
missing=0
if [ "$os" = Linux ]; then
  while IFS= read -r -d '' file; do
    # Not an ELF file (a script, a header, data): nothing to load.
    needed=$(readelf -d "$file" 2>/dev/null | sed -n 's/.*(NEEDED).*\[\(.*\)\]$/\1/p') || continue
    for lib in $needed; do
      case "$host_ok" in *" $lib "*) continue ;; esac
      if [ ! -e "$pg/lib/$lib" ]; then
        echo "FAIL ${file#"$pg"/} needs $lib, which the archive does not carry and the host is not counted on for"
        missing=$((missing + 1))
      fi
    done
  done < <(find "$pg/bin" "$pg/lib" -type f -print0)
  from_host="glibc, libgcc_s, libstdc++ and libkeyutils"
else
  while IFS= read -r -d '' file; do
    # The libraries its load commands name (`otool -L` would add a
    # library's own install name, which loads nothing). Not Mach-O: otool
    # fails, and there is nothing to load.
    needed=$(otool -l "$file" 2>/dev/null | awk '
      $1 == "cmd" { load = ($2 ~ /^LC_(LOAD|LOAD_WEAK|REEXPORT|LAZY_LOAD|LOAD_UPWARD)_DYLIB$/) }
      $1 == "name" && load { print $2; load = 0 }') || continue
    for lib in $needed; do
      case "$lib" in
        @rpath/* | @loader_path/* | @executable_path/* | /usr/lib/* | /System/*) continue ;;
      esac
      echo "FAIL ${file#"$pg"/} needs $lib, which is neither in the archive nor part of macOS"
      missing=$((missing + 1))
    done
  done < <(find "$pg/bin" "$pg/lib" -type f \( -perm -u+x -o -name '*.dylib' -o -name '*.so' \) -print0)
  from_host="macOS"
fi
if [ "$missing" -ne 0 ]; then
  echo "error: $(basename "$archive") leans on $missing host libraries a fresh $os machine may not have" >&2
  exit 1
fi
echo "ok   every library the archive's programs need is in it or in $from_host"

# 2. A server from it, the way the app runs one: a data directory of its own,
# a socket in the scratch folder and no TCP.
"$pg/bin/initdb" -D "$scratch/data" -U postgres -A trust --no-sync >"$scratch/initdb.log" 2>&1 ||
  { cat "$scratch/initdb.log" >&2; echo "error: initdb failed" >&2; exit 1; }
# The XML query through the server's own single-user mode, which needs no
# client: it prints the row as `1: xml = "<knobas>ok</knobas>"`.
xml=$(echo "select xmlparse(document '<knobas>ok</knobas>')::text as xml" |
  "$pg/bin/postgres" --single -D "$scratch/data" postgres 2>&1) ||
  { printf '%s\n' "$xml" >&2; echo "error: the XML query failed" >&2; exit 1; }
case "$xml" in
  *'xml = "<knobas>ok</knobas>"'*) ;;
  *) printf '%s\n' "$xml" >&2; echo "error: the XML query did not answer <knobas>ok</knobas>" >&2; exit 1 ;;
esac
"$pg/bin/pg_ctl" -D "$scratch/data" -l "$scratch/server.log" -w \
  -o "-c listen_addresses= -k $scratch -p 5433" start >/dev/null ||
  { cat "$scratch/server.log" >&2; echo "error: the server did not start" >&2; exit 1; }
"$pg/bin/pg_dump" -h "$scratch" -p 5433 -U postgres -d postgres --schema-only >/dev/null ||
  { echo "error: pg_dump failed" >&2; exit 1; }
"$pg/bin/pg_ctl" -D "$scratch/data" -m fast -w stop >/dev/null
echo "ok   $("$pg/bin/postgres" -V) ran initdb, started, parsed XML, dumped and stopped"
