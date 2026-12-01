#!/usr/bin/env bash
# Build the XWiki adapter at its pin and hold it to install's static checks
# under the host at this checkout (#2651; workflow `xwiki-adapter.yml`,
# recipe `just xwiki-adapter`).
#
# knobas builds no real external adapter of its own, so a host change that
# refuses the one readers have installed would otherwise show first at a
# reader's install. This builds `BFoerschner/knobas-adapter-xwiki` with its own
# build script, against its own SDK pin, and runs `knobas-adapter-check` over
# the manifest and component it wrote, then over the release's own two
# assets. That binary calls `knobas_wasm_host::manifest::check`, the function
# install calls, so every rule install holds is held here without a copy.
# Install's only other refusal, a kind a built-in or an installed adapter
# already has, needs a registry and is not run.
#
# Needs no XWiki and no secret: the repository is public, and nothing here
# reaches a wiki. The adapter's live checks against a real XWiki stay in its
# own repository.
#
# Usage: scripts/xwiki-adapter-check.sh
# Env:   XWIKI_ADAPTER_DIR  where the adapter is checked out and built
#                           (default: target/xwiki-adapter)
set -euo pipefail

# The pin: the one place it is written. The tag and the commit it named when
# the pin was set; a tag that has since moved fails the run rather than
# building something else. Move all three together.
XWIKI_ADAPTER_TAG=v0.2.3
XWIKI_ADAPTER_COMMIT=2e848c22fced7a43cd19a9b99fa2884df8e1f7aa
XWIKI_ADAPTER_PINNED=2026-12-01

repo=https://github.com/BFoerschner/knobas-adapter-xwiki
root=$(cd "$(dirname "$0")/.." && pwd)
dir=${XWIKI_ADAPTER_DIR:-$root/target/xwiki-adapter}
pin="XWiki adapter $XWIKI_ADAPTER_TAG ($XWIKI_ADAPTER_COMMIT, pinned $XWIKI_ADAPTER_PINNED)"

echo "== $pin"
if [ ! -d "$dir/.git" ]; then
    mkdir -p "$dir"
    git -C "$dir" init -q
fi
git -C "$dir" fetch -q --depth 1 --no-tags "$repo" "refs/tags/$XWIKI_ADAPTER_TAG"
fetched=$(git -C "$dir" rev-parse 'FETCH_HEAD^{commit}')
if [ "$fetched" != "$XWIKI_ADAPTER_COMMIT" ]; then
    echo "error: $repo tag $XWIKI_ADAPTER_TAG is $fetched now, and the pin in" \
         "scripts/xwiki-adapter-check.sh names $XWIKI_ADAPTER_COMMIT; read what moved and set the pin again" >&2
    exit 1
fi
git -C "$dir" checkout -q --detach --force "$XWIKI_ADAPTER_COMMIT"

# The adapter's build, as its release runs it. From its own folder, so rustup
# takes its `rust-toolchain.toml`; its `target/` is its own, since the script
# copies the component out of there.
echo "== building the component"
env -C "$dir" -u RUSTUP_TOOLCHAIN -u CARGO_TARGET_DIR scripts/build.sh

# The release's own two assets as well: the bytes readers installed. A build
# here is not byte-identical to the one the adapter's release run made
# (another machine, another path), so the release is held to the checks
# beside it rather than compared with it.
echo "== the release's assets"
mkdir -p "$dir/release"
for asset in knobas-adapter.json knobas_adapter_xwiki.wasm; do
    curl -fsSL --retry 3 -o "$dir/release/$asset" \
        "$repo/releases/download/$XWIKI_ADAPTER_TAG/$asset"
done

status=0
for what in "built at the pin:dist" "as released:release"; do
    echo "== install's checks under this host, ${what%%:*}"
    if ! env -C "$root" -u RUSTUP_TOOLCHAIN cargo run -q -p knobas-wasm-host \
            --bin knobas-adapter-check -- "$dir/${what##*:}/knobas-adapter.json"; then
        echo "error: this host refuses the $pin, ${what%%:*}, which readers have installed (reason above)" >&2
        status=1
    fi
done
exit "$status"
