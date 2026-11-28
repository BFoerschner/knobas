#!/usr/bin/env bash
# Fail unless every bundle `tauri build` made on this machine carries the
# pinned PostgreSQL archive (docs/decisions/2026-11-14-knobas-ships-its-postgresql.md),
# and that archive holds no GPL or GNU file (#2642).
#
# A bundle without it still installs and still runs: it downloads PostgreSQL
# on a machine's first start, which is the 15 s and the need for a network the
# archive is there to remove. Nothing else would notice it missing, so
# `release.yml` runs this between `tauri build` and the upload.
#
# Each bundle is opened with its own format's tool, the tar inside the
# archive it carries is hashed against `crates/knobas-app/postgresql/bundled.sha256`
# (`scripts/fetch-postgres.sh` repacks upstream's archive without the paths
# `crates/knobas-db/left-out.txt` names), and the archive is listed for any
# of those paths (`scripts/repack-postgres.py list`), so a copy staged by
# hand fails by name, not only by hash:
#   macOS  the `.app`, and the `.app` inside the mounted `.dmg`; the `.app`'s
#          copy must also start with nothing from the host but macOS's own
#          libraries (`scripts/check-postgres-starts.sh`: theseus's 18.6.1
#          copies Homebrew's libraries into its Mac build)
#   Linux  the `.deb` (dpkg-deb), the `.rpm` (rpm2cpio) and the `.AppImage`
#          (its own `--appimage-extract`); a package's copy must also be
#          readable by every user, since root owns it once installed, and
#          must start with nothing but glibc from the host
#          (`scripts/check-postgres-starts.sh`; 18.6.0 needed the host's
#          libxml2.so.2, which Ubuntu 26.04 and Fedora 45 no longer ship).
#          The programs in each package's `usr/bin` must not link the
#          host's `libssl` or `libcrypto`, and the `.rpm` must not require
#          them: Fedora 45's own OpenSSL is 4, and `knobas-app` linked
#          `libssl.so.3` through native-tls until it took rustls on Linux
#          (#2512).
# Windows is `scripts/check-bundled-postgres.ps1`: `msiexec` and 7-Zip are at
# home in PowerShell, and a `/a` put through Git Bash arrives as a path.
#
# Usage: scripts/check-bundled-postgres.sh [bundle-dir]
#   bundle-dir  default: target/release/bundle
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
bundles=${1:-$root/target/release/bundle}
pins="$root/crates/knobas-app/postgresql/archives.sha256"
bundled_pins="$root/crates/knobas-app/postgresql/bundled.sha256"
left_out="$root/crates/knobas-db/left-out.txt"

case "$(uname -s)" in
  Darwin) target=aarch64-apple-darwin ;;
  Linux)  target=x86_64-unknown-linux-gnu ;;
  *) echo "error: no check for $(uname -s) here; Windows is scripts/check-bundled-postgres.ps1" >&2; exit 2 ;;
esac

line=$(grep -- "-$target\.tar\.gz\$" "$pins" || true)
if [ -z "$line" ] || [ "$(printf '%s\n' "$line" | wc -l)" -ne 1 ]; then
  echo "error: $pins pins no one archive for $target" >&2
  exit 2
fi
asset=${line##* }
version=${asset#postgresql-}
version=${version%-"$target".tar.gz}
name="postgresql-$version.tar.gz"
bundled_line=$(grep -- "  postgresql-$version-$target\.tar\$" "$bundled_pins" || true)
if [ -z "$bundled_line" ] || [ "$(printf '%s\n' "$bundled_line" | wc -l)" -ne 1 ]; then
  echo "error: $bundled_pins pins no one repacked archive of $version for $target" >&2
  exit 2
fi
want=${bundled_line%% *}

sha256() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum | cut -d' ' -f1
  else
    shasum -a 256 | cut -d' ' -f1
  fi
}

scratch=$(mktemp -d)
mounted=""
cleanup() {
  [ -z "$mounted" ] || hdiutil detach -quiet "$mounted" >/dev/null 2>&1 || true
  rm -rf "$scratch"
}
trap cleanup EXIT

checked=0
failed=0
# verdict <bundle> <sha256 of the tar in the archive in it, or empty> [ls-style mode of it]
# A package's copy is root's once installed, so every user must be able to
# read it: the mode is given for a `.deb` and an `.rpm`. Returns non-zero on a
# FAIL, so a caller starts only an archive that matched the pin.
verdict() {
  local mode=${3:-}
  checked=$((checked + 1))
  if [ -z "$2" ]; then
    echo "FAIL $1: no postgresql/$name in it"
  elif [ "$2" != "$want" ]; then
    echo "FAIL $1: the tar in its postgresql/$name has sha256 $2, and bundled.sha256 pins $want (scripts/fetch-postgres.sh stages it)"
  elif [ -n "$mode" ] && [[ $mode != ?r??r??r??* ]]; then
    echo "FAIL $1: its postgresql/$name is $mode, which not every user can read"
  else
    echo "ok   $1: carries $asset without left-out.txt's paths"
    return 0
  fi
  failed=$((failed + 1))
  return 1
}
# of_file <path>: the sha256 of the tar in the `.tar.gz` at path, empty when
# it is not there or not a gzip.
of_file() {
  if [ -f "$1" ]; then gzip -dc < "$1" 2>/dev/null | sha256; fi
}
# clean <bundle> <the archive taken out of it>: none of the paths
# `left-out.txt` names (psql, GNU readline, every other GPL or GNU file) is in
# it. Run on every archive found, matching the pin or not.
clean() {
  local found
  checked=$((checked + 1))
  if found=$(python3 -I "$root/scripts/repack-postgres.py" list "$2" "$left_out"); then
    echo "ok   $1: its PostgreSQL holds no GPL or GNU file"
  else
    echo "FAIL $1: its PostgreSQL holds what crates/knobas-db/left-out.txt leaves out: $(printf '%s\n' "$found" | head -5 | tr '\n' ' ')"
    failed=$((failed + 1))
  fi
}
# no_openssl <bundle> <dir the package's files were unpacked into>: no ELF
# file under its `usr/bin` names `libssl` or `libcrypto` as NEEDED. `readelf`
# is binutils', on every runner that builds a bundle.
no_openssl() {
  local bins=() bin needed bad=""
  checked=$((checked + 1))
  while IFS= read -r bin; do bins+=("$bin"); done < <(find "$2" -path '*/usr/bin/*' -type f)
  if [ "${#bins[@]}" -eq 0 ]; then
    echo "FAIL $1: no program under usr/bin to check"
    failed=$((failed + 1))
    return
  fi
  for bin in "${bins[@]}"; do
    needed=$(readelf -d "$bin" 2>/dev/null | grep 'NEEDED' | grep -oE '\[lib(ssl|crypto)\.so[^]]*\]' | tr '\n' ' ' || true)
    [ -z "$needed" ] || bad+="${bin##*/usr/bin/}: $needed"
  done
  if [ -z "$bad" ]; then
    echo "ok   $1: links no libssl or libcrypto (${#bins[@]} programs)"
  else
    echo "FAIL $1: links the host's OpenSSL: $bad"
    failed=$((failed + 1))
  fi
}
# starts <bundle> <the archive taken out of it>: the PostgreSQL in it starts
# on this machine with only the OS's own libraries from the host. Run once the
# hash matched.
starts() {
  checked=$((checked + 1))
  if "$root/scripts/check-postgres-starts.sh" "$2"; then
    echo "ok   $1: its PostgreSQL starts"
  else
    echo "FAIL $1: its PostgreSQL does not start on its own libraries"
    failed=$((failed + 1))
  fi
}

shopt -s nullglob
case "$target" in
  aarch64-apple-darwin)
    for app in "$bundles"/macos/*.app; do
      carried="$app/Contents/Resources/postgresql/$name"
      [ ! -f "$carried" ] || clean "$app" "$carried"
      if verdict "$app" "$(of_file "$carried")"; then starts "$app" "$carried"; fi
    done
    for dmg in "$bundles"/dmg/*.dmg; do
      mounted="$scratch/dmg"
      mkdir -p "$mounted"
      hdiutil attach -quiet -nobrowse -readonly -mountpoint "$mounted" "$dmg"
      inside=""
      for app in "$mounted"/*.app; do
        inside=$(of_file "$app/Contents/Resources/postgresql/$name")
        [ ! -f "$app/Contents/Resources/postgresql/$name" ] || clean "$dmg" "$app/Contents/Resources/postgresql/$name"
      done
      hdiutil detach -quiet "$mounted"
      mounted=""
      verdict "$dmg" "$inside" || true
    done
    ;;
  x86_64-unknown-linux-gnu)
    for deb in "$bundles"/deb/*.deb; do
      # `-rw-r--r-- root/root 12184736 2026-11-14 12:00 ./usr/lib/knobas/postgresql/<name>`
      entry=$(dpkg-deb --fsys-tarfile "$deb" | tar -tvf - | grep -- "/postgresql/$name\$" || true)
      inside=""
      if [ -n "$entry" ]; then
        member=${entry##* }
        dpkg-deb --fsys-tarfile "$deb" | tar -xOf - "$member" > "$scratch/deb-$name"
        inside=$(of_file "$scratch/deb-$name")
        [ ! -f "$scratch/deb-$name" ] || clean "$deb" "$scratch/deb-$name"
      fi
      if verdict "$deb" "$inside" "${entry%% *}"; then starts "$deb" "$scratch/deb-$name"; fi
      rm -f "$scratch/deb-$name"
      mkdir -p "$scratch/deb"
      dpkg-deb --fsys-tarfile "$deb" | tar -xf - -C "$scratch/deb" --wildcards '*usr/bin/*'
      no_openssl "$deb" "$scratch/deb"
      rm -rf "$scratch/deb"
    done
    for rpm in "$bundles"/rpm/*.rpm; do
      entry=$(rpm -qlvp "$rpm" 2>/dev/null | grep -- "/postgresql/$name\$" || true)
      inside=""
      if [ -n "$entry" ]; then
        mkdir -p "$scratch/rpm"
        (cd "$scratch/rpm" && rpm2cpio "$rpm" | cpio --quiet -idm "*/postgresql/$name" "*usr/bin/*")
        found=$(find "$scratch/rpm" -type f -name "$name" | sed -n 1p)
        inside=$(of_file "$found")
        [ -z "$found" ] || clean "$rpm" "$found"
        if verdict "$rpm" "$inside" "${entry%% *}"; then starts "$rpm" "$found"; fi
        no_openssl "$rpm" "$scratch/rpm"
        checked=$((checked + 1))
        requires=$(rpm -qpR "$rpm" 2>/dev/null | grep -E '^lib(ssl|crypto)\.so' || true)
        if [ -z "$requires" ]; then
          echo "ok   $rpm: requires no libssl or libcrypto"
        else
          echo "FAIL $rpm: requires $(printf '%s\n' "$requires" | tr '\n' ' ')(tauri.conf.json bundle.linux.rpm.depends)"
          failed=$((failed + 1))
        fi
        rm -rf "$scratch/rpm"
      else
        verdict "$rpm" "" "${entry%% *}" || true
      fi
    done
    for appimage in "$bundles"/appimage/*.AppImage; do
      mkdir -p "$scratch/appimage"
      chmod +x "$appimage"
      # Unpacks into `squashfs-root/` where it is run; needs no FUSE.
      (cd "$scratch/appimage" && "$appimage" --appimage-extract "usr/lib/*/postgresql/$name" >/dev/null 2>&1) || true
      found=$(find "$scratch/appimage" -type f -name "$name" | sed -n 1p)
      inside=$(of_file "$found")
      [ -z "$found" ] || clean "$appimage" "$found"
      if verdict "$appimage" "$inside"; then starts "$appimage" "$found"; fi
      # Only its programs: what the AppImage's own `usr/lib` carries is for
      # those libraries' sake, not knobas's.
      (cd "$scratch/appimage" && "$appimage" --appimage-extract "usr/bin/*" >/dev/null 2>&1) || true
      no_openssl "$appimage" "$scratch/appimage"
      rm -rf "$scratch/appimage"
    done
    ;;
esac

if [ "$checked" -eq 0 ]; then
  echo "error: no bundle under $bundles to check" >&2
  exit 1
fi
if [ "$failed" -ne 0 ]; then
  echo "error: $failed of the checks above failed. A missing or wrong archive, or one holding a GPL file: run scripts/fetch-postgres.sh before tauri build. A program linking OpenSSL: cargo tree -i openssl-sys --target x86_64-unknown-linux-gnu names the crate." >&2
  exit 1
fi
echo "check-bundled-postgres: $checked checks passed: every bundle carries $asset without left-out.txt's paths"
