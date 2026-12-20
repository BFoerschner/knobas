#!/usr/bin/env bash
# What the runner is, and room on its disk: a Rust target of this workspace takes 18 to 30 GB. Where less than 50 are
# free, the Xcodes not in use, the simulators and Android go. Then the two tools the image lacks: a bash of this century and the pinned shellcheck.
set -u
echo "== machine ($1)"
sw_vers; sysctl -n machdep.cpu.brand_string hw.ncpu hw.memsize kern.sysv.shmmni kern.sysv.shmall kern.sysv.shmmax | paste -sd' ' -
df -h / /System/Volumes/Data

# Only where room is short: the image had 96 GB free on 2026-12-19, and deleting the Xcodes took over ten minutes.
free=$(df -g /System/Volumes/Data | awk 'END { print $4 }'); echo "free: $free GB"
if [ "$free" -lt 50 ]; then
  used=$(xcode-select -p); used=$(cd "$used/../.." && pwd -P); echo "Xcode in use: $used"
  for x in /Applications/Xcode*.app; do
    [ -L "$x" ] && continue
    [ "$(cd "$x" && pwd -P)" = "$used" ] || sudo rm -rf "$x" &
  done
  sudo rm -rf "$HOME/Library/Android" &
  ( xcrun simctl delete all; sudo rm -rf /Library/Developer/CoreSimulator/Volumes /Library/Developer/CoreSimulator/Images ) > /dev/null 2>&1 &
  wait
  echo "== disk after"; df -h / /System/Volumes/Data
fi
# Spotlight reads every file a build writes.
sudo mdutil -a -i off > /dev/null 2>&1 || true

pinned=$(sed -n 's/^shellcheck_version := "\(.*\)"$/\1/p' justfile)
if [ "$1" = scripts ]; then
  mkdir -p "$HOME/shellcheck"
  curl -fsSL --retry 3 "https://github.com/koalaman/shellcheck/releases/download/v$pinned/shellcheck-v$pinned.darwin.aarch64.tar.xz" \
    | tar -xJ -C "$HOME/shellcheck" --strip-components 1 || { echo "no shellcheck $pinned"; exit 1; }
  echo "$HOME/shellcheck" >> "$GITHUB_PATH"
fi
HOMEBREW_NO_AUTO_UPDATE=1 HOMEBREW_NO_INSTALL_CLEANUP=1 brew install --quiet bash || exit 1
/opt/homebrew/bin/bash --version | head -1
