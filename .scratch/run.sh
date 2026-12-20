#!/usr/bin/env bash
# #3216: the lint pass for Windows, which alone sees the code behind cfg(windows).
set -uo pipefail
echo "== commit"; git --no-pager log -1 --format='%H %P %s'; export CARGO_TERM_COLOR=never XWIN_ACCEPT_LICENSE=1
{ sudo apt-get update -qq && sudo apt-get install -y -qq clang lld llvm ninja-build; rustup target add x86_64-pc-windows-msvc; pip install --break-system-packages -q cargo-xwin || cargo install --locked cargo-xwin; } > /tmp/setup.log 2>&1 || { echo "== setup failed"; tail -30 /tmp/setup.log; exit 1; }
export PATH="$HOME/.local/bin:$PATH"; cargo xwin --version
just clippy-windows -p knobas-app > /tmp/w.log 2>&1; code=$?
grep -vE '^ *(Compiling|Checking|Downloading|Downloaded) ' /tmp/w.log | tail -80 | cut -c1-220; echo "== clippy for Windows: exit $code"; exit $code
