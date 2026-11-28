#!/usr/bin/env bash
# The corresponding-source list for the libraries a Linux AppImage carries
# (#2642; docs/decisions/2026-11-14-knobas-ships-its-postgresql.md, *LGPL
# libraries knobas keeps*). Björn's ruling of 2026-11-28 keeps the AppImage's
# GTK/WebKitGTK stack, mostly LGPL, on the condition that the exact source of
# each library is available next to the release. This prints that list as
# Markdown: every ELF file under the AppImage's `usr/lib`, the Ubuntu binary
# package it was copied from, that package's source package and version, and a
# link to the source on Launchpad, where the `.dsc`, the upstream tarball and
# the Debian changes stay published for every version Ubuntu ever shipped.
#
#   scripts/lgpl-sources.sh <AppImage> > LGPL-SOURCES.md
#
# Run it on the machine that built the AppImage, right after `tauri build`
# (`release.yml` does): linuxdeploy copies each library from that machine's
# installed packages, so dpkg there knows which package and version each one
# is. On any other machine the versions may differ, and the script says so
# for a file it cannot place rather than guessing.
set -euo pipefail

if [ $# -ne 1 ] || [ ! -f "$1" ]; then
  echo "usage: $0 <path to the .AppImage>" >&2
  exit 2
fi
command -v dpkg-query >/dev/null || { echo "lgpl-sources: needs dpkg (run it on the Ubuntu build machine)" >&2; exit 2; }

appimage="$(realpath "$1")"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
# `--appimage-extract` writes `squashfs-root` into the current directory.
(cd "$work" && "$appimage" --appimage-extract >/dev/null)
root="$work/squashfs-root"
[ -d "$root/usr/lib" ] || { echo "lgpl-sources: $appimage has no usr/lib" >&2; exit 1; }

arch="$(dpkg --print-architecture)"
multiarch="$(dpkg-architecture -qDEB_HOST_MULTIARCH 2>/dev/null || echo x86_64-linux-gnu)"
distro="$(sed -n 's/^PRETTY_NAME="\{0,1\}\([^"]*\)"\{0,1\}$/\1/p' /etc/os-release)"

rows="$work/rows"
unplaced="$work/unplaced"
: >"$rows"
: >"$unplaced"

# Where the host keeps the file the AppImage carries at `usr/lib/<rel>`:
# linuxdeploy flattens shared libraries into `usr/lib/`, and Tauri keeps
# WebKitGTK's helpers and GStreamer's plugins under their multiarch path.
host_path() {
  local rel="$1" base
  base="$(basename "$rel")"
  for c in "/usr/lib/$rel" "/usr/lib/$multiarch/$rel" "/usr/lib/$multiarch/$base" "/lib/$multiarch/$base" "/usr/lib/$base"; do
    if [ -e "$c" ]; then realpath "$c"; return 0; fi
  done
  # An unversioned `libfoo.so` is the `-dev` package's link; without that
  # package installed, the versioned file it points at is the same library.
  for c in "/usr/lib/$multiarch/$base".[0-9]*; do
    if [ -e "$c" ]; then realpath "$c"; return 0; fi
  done
  return 1
}

owner() {
  local p="$1" out
  for q in "$p" "${p/#\/usr\/lib\//\/lib\/}"; do
    if out="$(dpkg-query -S "$q" 2>/dev/null)"; then
      # `pkg:arch: /path`, or `pkg1, pkg2: /path` for a shared directory.
      echo "${out%%: *}" | cut -d, -f1 | sed 's/:.*//'
      return 0
    fi
  done
  return 1
}

while IFS= read -r -d '' f; do
  [ "$(head -c4 "$f" | od -An -c | tr -d ' ')" = '177ELF' ] || continue
  rel="${f#"$root/usr/lib/"}"
  if hp="$(host_path "$rel")" && pkg="$(owner "$hp")"; then
    IFS=$'\t' read -r src srcver binver < <(dpkg-query -W -f '${source:Package}\t${source:Version}\t${Version}\n' "$pkg:$arch" 2>/dev/null || dpkg-query -W -f '${source:Package}\t${source:Version}\t${Version}\n' "$pkg")
    lgpl=no
    if grep -qiE 'LGPL|Lesser General Public|Library General Public' "/usr/share/doc/$pkg/copyright" 2>/dev/null; then lgpl=yes; fi
    printf '%s\t%s\t%s\t%s\t%s\t%s\n' "$src" "$srcver" "$pkg" "$binver" "$lgpl" "$rel" >>"$rows"
  else
    echo "$rel" >>"$unplaced"
  fi
done < <(find "$root/usr/lib" -type f -print0 | sort -z)

cat <<EOF
# Sources of the libraries in the knobas AppImage

The Linux AppImage of this release (\`$(basename "$appimage")\`) carries the
libraries below, copied by linuxdeploy from the $distro ($arch) packages on
the machine that built it. Most are under the GNU Lesser General Public
License (LGPL) 2.1 or 3; their licence texts ship in the AppImage under
\`usr/lib/knobas/notices/\`, and each package's exact terms are in its
\`debian/copyright\`. knobas loads each one dynamically, and you may replace
any of them with your own build: unpack the AppImage
(\`./knobas_*.AppImage --appimage-extract\`), swap the file in
\`squashfs-root/usr/lib/\`, and run \`squashfs-root/AppRun\`.

The source of each library is its Ubuntu source package at the version below.
The link opens that version's Launchpad page, which serves the upstream
tarball, the Debian changes and the \`.dsc\`; \`apt-get source <package>=<version>\`
fetches the same from an Ubuntu machine with source repositories enabled.
"LGPL" says whether the package's \`debian/copyright\` names the LGPL; every
library is listed either way.

| source package | version | source | binary package | LGPL | files in \`usr/lib/\` |
|---|---|---|---|---|---|
EOF

# One row per source package and version, its binary packages and files joined.
sort -t$'\t' -k1,1 -k2,2 -k3,3 -k6,6 "$rows" | awk -F'\t' '
  function flush() {
    if (key == "") return
    printf "| %s | %s | [launchpad](https://launchpad.net/ubuntu/+source/%s/%s) | %s | %s | %s |\n", s, v, s, v, pkgs, l, files
  }
  {
    k = $1 "\t" $2
    if (k != key) { flush(); key = k; s = $1; v = $2; pkgs = ""; files = ""; l = "no"; seen_pkg[""] = 0; delete seen_pkg }
    if (!($3 in seen_pkg)) { seen_pkg[$3] = 1; pkgs = pkgs (pkgs == "" ? "" : ", ") "`" $3 "` " $4 }
    if ($5 == "yes") l = "yes"
    files = files (files == "" ? "" : ", ") "`" $6 "`"
  }
  END { flush() }'

if [ -s "$unplaced" ]; then
  echo
  echo "Not from an Ubuntu package on the build machine (knobas's own build, or linuxdeploy's):"
  echo
  while IFS= read -r f; do printf -- "- \`%s\`\n" "$f"; done <"$unplaced"
fi
