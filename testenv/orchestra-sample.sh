#!/usr/bin/env bash
# The Orchestra adapter's mirror sample on the demo profile (#2930): what
# `just orchestra-demo` runs before `just demo`, so Orchestra's page, lists
# and items are drawn from data as long, as nested and as numerous as a real
# server's, with every name, text and id replaced (the sample's README).
#
#   testenv/orchestra-sample.sh [--data-dir <dir>]
#   testenv/orchestra-sample.sh --fetch
#
# 1. Fetches, once per pin, into target/orchestra-sample/ (gitignored): the
#    sample's files, `fixtures/mirror/` of BFoerschner/knobas-adapter-orchestra
#    at the pin below, and the adapter's release that the pin's Cargo.toml
#    names (its component and manifest). The repository is private, so the
#    fetch goes through `gh` and its sign-in; nothing is fetched again while
#    target/orchestra-sample/PIN names the pin, so later runs need no network.
#    The release must be the pin's own code: the run fails when anything but
#    the fixtures, tools and docs differs between the release's tag and the pin.
# 2. Runs `knobas-app live-sources apply --demo --install <the release's
#    manifest> --mirror-sample orchestra-sample <the sample>`: the component is
#    installed through the app's own install path (once), the source
#    `orchestra-sample` added through `crud::add`, and the sample written into
#    its mirror as one run of it, under the component's own descriptor. Run
#    again, it rewrites the same rows.
#
# --fetch fetches and prints the sample's folder, and does nothing else.
# --data-dir puts the profile under a scratch directory instead, as for a
# windowless backend (`examples/headless_ipc.rs`) that `just shot` draws from
# with `?fake-real=<port>`.
#
# The source has no server: `https://orchestra-sample.invalid` never answers,
# so its credential test fails, it syncs only by hand, and every read the
# component makes of a server fails as it would with the server down. What
# the component draws from the mirror (the page's rail and lists, a process's
# head, a message's view) is drawn; what only a read can say (a process's
# Trace, Messages, Variables, Diagram, a message's bytes) is not. The sample
# is demo data: it certifies no behaviour of Orchestra or of the adapter
# (ADR-0013), and only the demo profile takes it (P13).

set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/.." && pwd)

# The pin: the one place it is written. A commit of the adapter repository
# whose `fixtures/mirror/` is the sample; the component is the release its
# Cargo.toml version names. Moving the pin is changing this line.
ORCHESTRA_SAMPLE_COMMIT=bd291de1ef68ae27db002eda361098d1ad17768f

adapter_repo=BFoerschner/knobas-adapter-orchestra
cache=$repo/target/orchestra-sample
mirror=$cache/mirror
release=$cache/release

say() { echo "orchestra-sample: $*"; }
die() { echo "orchestra-sample: $*" >&2; exit 1; }

fetch_only='' data_dir=()
while [ $# -gt 0 ]; do
    case $1 in
        --fetch) fetch_only=1; shift ;;
        --data-dir) data_dir=(--data-dir "${2:?--data-dir needs a directory}"); shift 2 ;;
        '') shift ;;
        *) die "unknown argument '$1' (usage: testenv/orchestra-sample.sh [--data-dir <dir>] | --fetch)" ;;
    esac
done

raw() { # path at the pin, to stdout
    gh api "repos/$adapter_repo/contents/$1?ref=$ORCHESTRA_SAMPLE_COMMIT" -H "Accept: application/vnd.github.raw"
}

fetch() {
    command -v gh >/dev/null || die "gh is needed to fetch the sample from the private $adapter_repo"
    say "fetching the sample at $ORCHESTRA_SAMPLE_COMMIT"
    local next=$cache.next
    rm -rf "$next"
    mkdir -p "$next/mirror" "$next/release"
    local file
    for file in $(gh api "repos/$adapter_repo/contents/fixtures/mirror?ref=$ORCHESTRA_SAMPLE_COMMIT" --jq '.[].name'); do
        raw "fixtures/mirror/$file" >"$next/mirror/$file"
    done
    ls "$next/mirror"/*.jsonl >/dev/null 2>&1 || die "no .jsonl file under fixtures/mirror at $ORCHESTRA_SAMPLE_COMMIT"

    local version tag tagged files changed
    version=$(raw Cargo.toml | sed -n 's/^version = "\(.*\)"/\1/p' | head -1)
    [ -n "$version" ] || die "no version in the Cargo.toml at $ORCHESTRA_SAMPLE_COMMIT"
    tag=v$version
    tagged=$(gh api "repos/$adapter_repo/commits/$tag" --jq .sha) ||
        die "no release tag $tag for the version $version the pin's Cargo.toml names"
    # The release's component is the pin's only where the code between them is
    # the same. A three-dot compare lists what changed since the merge base on
    # one side only, so both sides are asked: a pin behind the tag, or beside
    # it, shows the release's own changes on the second. A compare lists at
    # most 300 files; one that full is refused rather than read in part.
    files=$({
        gh api "repos/$adapter_repo/compare/$tagged...$ORCHESTRA_SAMPLE_COMMIT" --jq '.files | length, .[].filename' &&
            gh api "repos/$adapter_repo/compare/$ORCHESTRA_SAMPLE_COMMIT...$tagged" --jq '.files | length, .[].filename'
    }) || die "could not compare the pin with release $tag"
    ! grep -qx '300' <<<"$(grep -E '^[0-9]+$' <<<"$files")" ||
        die "the pin and release $tag differ in 300 files or more: pin a commit a release was cut from"
    changed=$(grep -Ev '^[0-9]+$|^(fixtures|tools|docs)/|\.md$' <<<"$files" || true)
    [ -z "$changed" ] || die "the pin's code differs from release $tag's ($(echo "$changed" | sort -u | tr '\n' ' ')): pin a commit a release was cut from"
    say "the component: release $tag ($tagged)"
    gh release download "$tag" --repo "$adapter_repo" --dir "$next/release" \
        --pattern knobas-adapter.json --pattern '*.wasm'
    echo "$ORCHESTRA_SAMPLE_COMMIT" >"$next/PIN"
    rm -rf "$cache"
    mv "$next" "$cache"
}

if [ "$(cat "$cache/PIN" 2>/dev/null)" != "$ORCHESTRA_SAMPLE_COMMIT" ]; then
    fetch
fi
if [ -n "$fetch_only" ]; then
    echo "$mirror"
    exit 0
fi

say "building target/debug/knobas-app"
env -C "$repo" env -u RUSTUP_TOOLCHAIN cargo build -p knobas-app --bin knobas-app --quiet

jq -cn '[{id: "orchestra-sample", adapter_kind: "orchestra", display_name: "Orchestra sample",
          base_url: "https://orchestra-sample.invalid", auth_kind: "UserPassword",
          config: {username: "sample", messages_kept: "every_process"},
          secret: {value: "the sample has no server"},
          sync_interval_secs: 3600, sync_by_hand: true, enabled: true}]' |
    "$repo/target/debug/knobas-app" live-sources apply --demo "${data_dir[@]}" \
        --install "$release/knobas-adapter.json" --mirror-sample orchestra-sample "$mirror"
