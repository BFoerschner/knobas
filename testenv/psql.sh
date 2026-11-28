#!/usr/bin/env bash
# A psql for the testenv scripts that query a knobas database by hand
# (`scale-sync.sh`, `scale-db-restore.sh`). knobas carries no psql: theseus's
# builds link it against GNU readline (GPL-3.0), and knobas leaves both out of
# what it ships and unpacks (#2642, `crates/knobas-db/left-out.txt`). So the
# client comes from the machine, the first of:
#
#   1. $KNOBAS_PSQL, a psql named outright;
#   2. `psql` on PATH;
#   3. Homebrew's keg-only clients: `brew install libpq` puts one in
#      $(brew --prefix)/opt/libpq/bin, or a postgresql@18/@17 formula's;
#   4. Docker: the pinned `ATLASSIAN_DB_IMAGE` from `testenv/images.env`
#      (postgres 15's psql, which runs plain queries against 18), with
#      `-h 127.0.0.1`/`localhost` rewritten to `host.docker.internal` and
#      PGPASSWORD and PGCLIENTENCODING passed in. Docker Desktop forwards that
#      name to the Mac's loopback, where knobas's server listens.
#
# Usage: testenv/psql.sh <psql arguments>     (as psql; stdin is passed on)
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)

if [ -n "${KNOBAS_PSQL:-}" ]; then
  exec "$KNOBAS_PSQL" "$@"
fi
if command -v psql >/dev/null 2>&1; then
  exec psql "$@"
fi
for prefix in /opt/homebrew /usr/local; do
  for keg in libpq postgresql@18 postgresql@17; do
    if [ -x "$prefix/opt/$keg/bin/psql" ]; then
      exec "$prefix/opt/$keg/bin/psql" "$@"
    fi
  done
done
if command -v docker >/dev/null 2>&1 && docker info >/dev/null 2>&1; then
  image=$(sed -n 's/^ATLASSIAN_DB_IMAGE=//p' "$here/images.env")
  [ -n "$image" ] || { echo "psql.sh: no ATLASSIAN_DB_IMAGE in $here/images.env" >&2; exit 2; }
  args=()
  for arg in "$@"; do
    case $arg in
      127.0.0.1 | localhost) args+=(host.docker.internal) ;;
      *) args+=("$arg") ;;
    esac
  done
  exec docker run --rm -i -e PGPASSWORD -e PGCLIENTENCODING "$image" psql "${args[@]}"
fi
echo "psql.sh: no psql on this machine: set KNOBAS_PSQL, put one on PATH (brew install libpq), or start Docker" >&2
exit 2
