# Development

Working notes for building, testing and releasing knobas. The README has the
quickstart. `testenv/README.md` covers the live suites against real products.

## Toolchain

- `rust-toolchain.toml` pins Rust 1.99. The `just` recipes run cargo with
  `RUSTUP_TOOLCHAIN` unset, so an exported override cannot beat the pin. Raw
  `cargo` commands need `env -u RUSTUP_TOOLCHAIN` for the same effect.
- Node 20.19+ or 22.12+, which Vite 8 requires. `just deps` runs `npm ci` in
  `app/` when `node_modules` is missing or older than the lockfile.
- Nothing in the repo installs `just`: `brew install just` or
  `cargo install just`.

The first test run or `just dev` downloads PostgreSQL 18.6 once into the shared
`~/.theseus/postgresql/<version>` and runs `initdb`. Later runs reuse it. A
release installer does not download: it carries the archive (see *Releases*).

## The gate

`just check` is the quality gate. The merge-manager runs it once, on the head
it merges (`just gate`, below). It first fails on a table below that lost step
with the tree (`scripts/doc-lists.py`), then
runs three halves side by side:

- `front`: `svelte-check`, the Vitest suite and `vite build`.
- the scripts: `shell`, `test-layout`, `witness-unit`, `conflict-markers`
  and `extension-test` (the Firefox extension's node tests).
- the cargo chain: `fmt`, `clippy`, `clippy-libs`, `test-build`, `ipc-mirror`
  and `test`. `test` takes a slot under `$TMPDIR/knobas-gate-slots` (one test
  run at a time since #1892, four libtest threads per binary) and starts its
  tests against one shared test server, not a Postgres per test.

Each half's output is captured and printed when it finishes. A failing half
prints its whole log. A passing one prints each recipe's wall time, and the
cargo half adds `test`'s build and run times and its ten slowest test binaries.

`just gate` runs `check-front` instead on a frontend-only head: the
doc-list check, the conflict-marker scan, `svelte-check`, the Vitest files the change can reach
(`just front-changed`) and `vite build`. On a head that changes only scripts
under `scripts/` or `testenv/` (and prose) it runs `check-scripts`: the
doc-list check and `check`'s script half (`shell`, `test-layout`,
`witness-unit`, `conflict-markers`, `extension-test`), no cargo. A change
under `extension/` counts as a script: `extension-test` is its only check.
`scripts/gate-scope.sh` says which, and why.

`just front` alone is the fast loop for frontend work. `just pre-gate` formats,
refreshes the IPC mirror and the contract index, and runs a few quick checks.
It does not replace the gate. `just docs-check` is the three cheap checks alone
(contract index, doc lists, conflict markers) for a docs-only change.

`scripts/doc-lists.py` holds four hand-written tables to the tree, both ways:
*Crates* and *Frontend* below (every directory under `crates/` and
`app/src/lib/`, and every path a row names), and in `testenv/README.md` the
live-suite recipes (every `<x>-live` recipe) and the `live-up` products (every
product `testenv/live-lib.sh`'s `_live_main` knows). A crate added without its
row fails the gate. The script also fails on a glossary term in `CONTEXT.md`
without its anchor, and on a link to the glossary, from itself, `README.md` or
`docs/`, that names no term or heading (`docs/agents/domain.md`).

Clippy runs twice on purpose. `clippy` uses `--all-targets`, which pulls in
every crate's dev-dependencies. Cargo unifies features across one invocation,
and `knobas-db` dev-depends on itself with `test-util` on, so that pass lints
the library with a feature nothing ships. `clippy-libs` uses `--lib`, which
drops the dev-dependencies and checks each library the way a dependent builds
it.

Under `just test` (and so `just check`) every test binary shares one throwaway
Postgres, `knobas-test-server`, and gets a database of its own on it; a
`cargo test -p <crate>` by hand, with `KNOBAS_TEST_DB_URL` unset, starts one per
binary. The tests of `knobas-sync`'s `marked_pages.rs` and two of its
`expired_rows.rs` start a server each in both cases (`test_util::OwnServer`): what a
vacuum may mark or free depends on every transaction of its server. `KNOBAS_DB_URL` points the
app at a server you manage. It has no effect on the tests.

## CI

The local `just check` is the gate. `docs/agents/working-model.md` says who
runs it and when. Two workflows run on their own, and neither is the gate:

- `light.yml`, on every push to `ux-polish` and `main` and on pull requests
  (Björn, 2026-11-22): the checks that need no cargo build. Released
  migrations and WIT worlds unchanged since the newest release tag, no
  addition to a released interface minor (`just interface-gates`), the
  migration checksum list, `cargo fmt --check`, `just docs-check`'s two
  checks, and svelte-check, the whole vitest suite and `vite build`. Its
  header says why the full gate stays manual.
- `windows.yml`, on pull requests that touch what its Windows-only tests
  cover.

Everything else runs on `workflow_dispatch` only:

- `check.yml` runs the same `just check` on Linux. It does not restate the
  gate, so the two cannot drift.
- `testenv.yml` lints the test environment's scripts and compose file without
  starting containers.

Both are disabled since 2026-10-24 (Björn: the runner is too slow; the
checks run on the Mac; `docs/decisions/2026-10-24-bjorn-rulings.md`, #2035).
Until he enables them again, a step that says to dispatch one runs this
instead:

- for `check.yml`: `just check`. Nothing then runs the gate on Linux;
  `docs/agents/working-model.md` (*Platform*) says what that leaves open.
- for `testenv.yml`, after touching `testenv/`: `just check` covers its
  `just shell` step. It does not cover the compose and port steps; run those
  from `testenv/`: the three `docker compose ... config -q` commands in
  `.github/workflows/testenv.yml`, then `./check-ports.sh`.

`gh workflow enable check.yml` and `gh workflow enable testenv.yml` bring them
back. Dispatching is then:

```bash
gh workflow run check.yml --ref <branch>
gh workflow run testenv.yml --ref <branch>
```

## Releases

`release.yml` bundles the app on each platform's own runner. A Tauri bundle
links the platform's webview, so a Mac cannot cross-compile the others. Tag
first, then dispatch the tag:

```bash
git tag -a v1.2.0 -m "..." && git push origin v1.2.0
gh workflow run release.yml --ref main -f tag=v1.2.0 -f platforms=all
```

**The full timing run (`testenv/perf/README.md`) and `just moves` over every
place come before a full release, not before a pre-release** (Björn,
2026-12-11). A full pass took the Mac 8.8 hours in November. The version
bump runs no `just gate` of its own when one passed on the code it bumps (Björn,
2026-12-18; `docs/agents/working-model.md`, *The gate*): the PR names that gate.
Say in the notes that the full timing run hasn't been done, with the open speed
misses. A spec still times the
pages it adds or changes. For `v3.4.0` the run waits for slice 5 of the
adapter's page (#2896).

| `platforms` | runner | artifacts | billed at |
|---|---|---|---|
| `macos` | `macos-latest` | `.dmg` (arm64 only) | 10x |
| `windows` | `windows-latest` | `.exe` (NSIS), `.msi` (WiX) | 2x |
| `linux` | `ubuntu-latest` | `.deb`, `.rpm`, `.AppImage` | 1x |

Name one platform when only one is in question. macOS minutes cost ten times
Linux minutes.

Each installer carries PostgreSQL, so a first start needs no network
(`docs/decisions/2026-11-14-knobas-ships-its-postgresql.md`). Before
`tauri build`, `scripts/fetch-postgres.sh` downloads the upstream archive for
the runner's platform, checks it against
`crates/knobas-app/postgresql/archives.sha256` and puts it in that folder,
which `tauri.conf.json` bundles whole. After the build,
`scripts/check-bundled-postgres.sh` (`.ps1` on Windows) opens every bundle and
fails the run if one lacks the archive. To build a bundle by hand, run the
fetch script first; without it the bundle still works and downloads on a
machine's first start. Moving to another PostgreSQL version is
`PG_VERSION_REQ` in `knobas-db` plus the three lines of `archives.sha256`.

On Windows `scripts/check-main-stack.ps1` then reads the built executable's
header and fails the run unless its main thread gets 8 MB of stack
(`docs/decisions/2026-11-19-a-search-fits-the-windows-main-thread.md`).

Each platform runs as an independent leg (`bundle-macos` → `publish-macos`,
`bundle-windows` → `publish-windows`, `bundle-linux` → `publish-linux`), each
needing only `draft`, so a stalled or failing runner on one platform never holds
back the others. When a leg succeeds, its `publish-*` job (serialized per tag in
`release-publish.yml`) regenerates `latest.json` from everything the release
then holds.

`draft` creates the release as a draft (or reuses an existing release untouched)
whose body is only the note on unsigned bundles; the patch notes are written by
hand. Put a `## What's new in vX.Y.Z` section above that note, with a `---`
between them: one bold heading per spec or theme that shipped since the last
tag, with bullets saying what changed for the user and the PR or spec numbers,
then **Fixes**. `git log <last tag>..<tag> --oneline` lists what shipped, and
the last release's body (`gh release view <last tag>`) shows the form. Write
them with `gh release edit <tag> --notes-file <file>`.

- **Pre-releases** (tags containing `-`, such as `v3.4.0-rc11`): each
  `publish-*` leg publishes the release immediately
  (`gh release edit <tag> --draft=false --prerelease --latest=false`), so users
  on *Pre-release builds* receive whichever platforms succeeded without waiting
  on a stalled or failed leg. Patch notes are still written by hand and may come
  after the pre-release is already public. Re-running a missing platform
  (`-f platforms=macos`) uploads its files into the published pre-release and
  rewrites `latest.json` while keeping the other platforms' entries.
- **Full releases** (no `-` in the tag): the release stays a draft with
  `latest.json` updated per leg inside it. Write the patch notes, then publish
  by hand (`--draft=false --latest`) once the legs you wanted have finished.

Nothing is signed. macOS reports the app as damaged until you run
`xattr -dr com.apple.quarantine /Applications/knobas.app`, and Windows shows a
SmartScreen warning. The Linux artifacts carry the runner's glibc floor.

### Update signing

knobas updates itself from its releases (ADR-0052, `docs/decisions/2026-11-21-knobas-updates-itself.md`). A release
it offers carries one minisign `.sig` beside each artifact, the Mac bundle as `knobas_<version>_aarch64.app.tar.gz`,
and a `latest.json`, all written by `release.yml` (`release-bundle.yml` and `release-publish.yml`):
`scripts/pack-mac-update.sh`, `scripts/sign-update-artifacts.sh` (the Tauri CLI's signer, then `knobas-update-verify`
against the two committed public keys) and each leg's `publish-*` job (`scripts/update-manifest.sh`). Those steps run
only when the repository has the secrets `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`; without
them a release builds and publishes as before and is never offered as an update.

Publishing is what offers an update: a draft's files answer 404 without a token. For a pre-release, `publish-*` writes
`latest.json` and publishes (`--draft=false --prerelease --latest=false`) as soon as the first leg finishes, offering
that platform to everyone on *Pre-release builds* right away; later legs and single-platform re-runs rewrite
`latest.json` from all uploaded assets, keeping earlier platforms' entries. A full release stays a draft until
published by hand (`--draft=false --latest`) to reach everyone on *Releases*. A release published without `latest.json`
is never offered.

The two key pairs are Björn's, made by hand (`node app/node_modules/@tauri-apps/cli/tauri.js signer generate -w
<file>`); the primary's private half and password are the two secrets, the spare's stays in his password manager, and
both public halves are `crates/knobas-update/keys/primary.pub` and `spare.pub`. Until both are committed a build
trusts no key and says updates aren't set up. A leaked or lost primary: put the spare into the two secrets, cut a
release, and make a new spare for the next one.

A release build started by hand or by an agent with a scratch `HOME` runs with `KNOBAS_UPDATE=off`, so it never spends
the address's GitHub API allowance. `KNOBAS_UPDATE_WEB` and `KNOBAS_UPDATE_API` point the client at a local feed
(https, or http to a loopback address), and `KNOBAS_UPDATE_EXTRA_PUBKEY` at compile time adds a test key to a local
build; the release run refuses a build that trusts any key but the two committed ones.

## README screenshots

Every picture in the README is generated. `docs/screenshots/shots.txt` lists
them, one line per picture: a name, then a route and steps in the words of
`scripts/shot-steps.mjs`. Each line becomes `<name>.webp`, in light mode.

```bash
just readme-shots   # about 90 seconds, into docs/screenshots
```

A re-run on the same kind of machine draws the same bytes, so between two runs a
diff means the app changed. `scripts/readme-shots.sh` says how: the page's clock,
timezone and locale are pinned, each shot gets an empty Chrome profile, and the
fixture is asked for its calm state (`?fake-sources-healthy&fake-timer`). The
pictures only ever show that fixture, the fictional Tidewater, never a live source.

A Mac and the Linux runner rasterize text differently, so a Mac run rewrites every
file against what a release committed, by a few pixels of text edge. Use a Mac run
to look at a change, then `git restore docs/screenshots` and let the next release
commit it. Commit a Mac run only when the README cannot wait for a release, and
expect that release to rewrite every picture again.

`release.yml`'s `readme` job runs the same script on the tag once the bundles
are built, and `scripts/readme-shots-publish.sh` commits the result to `main`
with the tag in the README's stamp. It runs before the publish click, so the
README is right when the release goes out. A release that drew nothing new
commits nothing. A full set is about 1.5 MB, and only the pictures that changed
reach the history.

To add a picture, add a line to `shots.txt` and an `<img>` to the README, then
run the recipe. Every line ends on `see:` and words from the fixture only that page
shows, because an address with nothing behind it still draws a page. The script
refuses a line with no `see:`, a line the README does not show and a picture the
README asks for that no line makes.

A step that finds nothing fails the run and names the step, and nothing is
replaced. So a PR that removes a page a line shows, or a control it clicks, should
edit the line and the README's section with it. One that does not fails the next
release's `readme` job, with the installers already uploaded. Fix the line, run
`just readme-shots` and commit the pictures.

The diagrams in `docs/how-it-works.md` are `docs/diagrams/*.d2`, laid out by
TALA, which ships inside d2 since v0.9.0 with no plugin and no key. They follow the
reader's theme, so `just readme-diagrams` renders each to `<name>-light.svg` and
`<name>-dark.svg`. Nothing runs it for you: edit the source and render when the code
a diagram shows changes, and look at the result, because TALA can move a whole
layout after a small edit. It refuses a d2 without TALA rather than lay them out
with another engine. They were last checked against the code at `e3938462`.
`suggestion-pass-*.svg` is the older hand-written kind, and nothing shows it now.

## Profiles

`just dev` runs the default profile: the real data directory, database and
keychain service. `just demo` runs the same app with `--demo`. The demo profile
has its own data directory, its own embedded server on its own port and its own
keychain service, so fixture data never mixes with a real corpus and a demo run
never sees real credentials. Spec §14a has the reasoning.

Only the demo profile can load demo data. The load registers the compiled-in
`mock` source, syncs the Tidewater Freight fixture
(`fixtures/tidewater/work.json`) and imports `testenv/estate.json`. Loading
again rewrites the same rows. Outside the demo profile the command refuses and
says to start knobas with `--demo`.

`just fixture-demo` starts the demo profile with the fixture adapter installed
and a source of it: the way an adapter's page is shown (`testenv/README.md`,
*The fixture as a source*). `just live-demo` does the same with the live
products as sources.

`just orchestra-demo` starts the demo profile with Orchestra drawn from the
Orchestra adapter's mirror sample, the UI's data for Orchestra (#2930): the
sample and the adapter release that wrote it are fetched once into
`target/orchestra-sample/`, the component is installed, and the source
`orchestra-sample` is filled from the sample as one run of it, drawn as the
component declares. The pin is the one line `ORCHESTRA_SAMPLE_COMMIT` in
`testenv/orchestra-sample.sh`; a newer sample is a new commit of the adapter
repository, and moving the pin is changing that line. The sample has no
server, so what only a server's read can say is not drawn. It is demo data and
a witness for nothing (ADR-0013): it shows lengths, nesting and volume, and
certifies no behaviour of Orchestra or of the adapter. `testenv/README.md`,
*Orchestra from its mirror sample*, has the fetch, the screenshots and the way
off again.

`KNOBAS_SECRET_STORE=memory` keeps credentials out of the OS keychain for a
throwaway run. They then last as long as the process, and a source's page
says *Stored for this session only* instead of naming the keychain.

## Sync

Each source syncs on an interval measured from the end of its previous run.
The default is five minutes. *Sync now* returns as soon as the run is recorded.

Every run holds its own database connection, outside the pools the window
uses, and at most five runs go at once. A slow source cannot take a
connection the UI needs. A failure backs the source off 1, 2, 5, 15, then 60
minutes. A 401 does not retry at all: only a new credential fixes it, and
retrying a rejected credential on a timer can lock the account.

Queued writes follow the same rules. A write to a source that did not answer
is tried again on the same ladder. A write whose credential was rejected
waits until a credential is saved for that source, its address or
configuration is edited, or the reader presses *Retry waiting writes*.

## Shutting down

Quitting the app (Cmd-Q, or closing the last window) stops a running clone and
removes its half-made folder, stops the sync scheduler, cancels in-flight runs
and stops the embedded server, also while the boot screen is still up. Every
step is bounded, so a quit does not wait out a slow remote call.

A write knobas is sending when you quit gets up to three seconds to finish, so
it is marked sent. This includes the write you wait on after *Retry waiting writes*, *Send
mine anyway* or *Edit and send*. A write you make after the quit began is
queued and not sent; the next start sends it. If a send is still going after
three seconds, knobas abandons it and holds the write, because the source may
already have it. You check the source, then choose *Send again* or *Discard*;
the next start does not send it again on its own. A write that a second send
cannot duplicate, such as pausing or resuming a monitor, stays pending and goes
at the next start. A start-work flow works the same way: the step being sent
gets the three seconds, the flow stops before its next step, and a *Run*
pressed after the quit began starts nothing. *Run* at the next start carries
the flow on.

On macOS and Linux a `SIGTERM`, `SIGINT` or `SIGHUP` is a quit: a logout, a
service or package manager stopping knobas, a plain `kill`, Ctrl-C under `just
dev` or a closed terminal runs the same steps and stops the server. A second
signal during that quit ends knobas at once. However knobas ends without its
quit (that second signal, a `SIGKILL`, a crash, or on Linux the display going
away at a logout), the server's supervisor stops it: a `/bin/sh` named
`knobas-db-supervisor` beside each server (`knobas_db::supervisor`). Only a
power cut, or a `SIGKILL` to the supervisor too, leaves the postmaster running.
Start knobas again. The next start adopts the running server and takes
ownership of it, so the next clean quit stops it.

A second launch on the default profile focuses the running instance and exits
before it touches the database. A second `--demo` launch is not caught that
way, because the guard would also keep a demo from running beside a real
instance. It opens a window, and the boot screen says the demo profile is in
use and names the knobas process to quit. It touches nothing on the way. Any
other second launch that gets past the guard on a live profile ends the same
way.

If the postmaster dies while knobas runs (a crash, a `pg_ctl stop` by hand),
the window notices within a few seconds and shows the boot screen with
*Retry*. *Retry* starts the server again on the same port and data directory.
The window keeps the profile meanwhile, so a second launch is still refused.

To stop an orphaned server by hand, use its own `pg_ctl`. It is not on `PATH`:

```bash
~/.theseus/postgresql/18.6.1/bin/pg_ctl \
  -D "$HOME/Library/Application Support/dev.knobas.desktop/db/data" stop
```

The demo profile keeps its server under `dev.knobas.desktop/demo/db/data`.

## Frozen surfaces

The `Source` trait, the migration baseline and the IPC schema are frozen.
A change to one is announced in the PR body under **Frozen surface**, as
`docs/contract.md` §10.8 says; the merge-manager reviews it against the ADRs.

## Crates

| Crate | What it is |
| --- | --- |
| `knobas-core` | The domain: entity addressing (`<namespace>:<key>`), links, the activity stream and their stores. |
| `knobas-db` | Embedded PostgreSQL lifecycle (start, adopt, stop), the connection pool and the migrations. |
| `knobas-source` | The adapter SPI: the `Source` trait, the contract battery and the serde data adapters exchange. It has no database dependency. |
| `knobas-spi-types` | The types the adapter SPI shares with the core: payload declarations, entity references, tones and how a write is delivered. No database, no async runtime: it and `knobas-source` build for `wasm32-wasip2`, so an external adapter can depend on them. `knobas-core` re-exports it under the old paths (#1234). |
| `knobas-files` | The files index *Everything* finds a repository by (ADR-0050): one tantivy document a file of each mirrored repository's default branch, its path's and its text's words from `knobas_core::code_text`, asked by a word's start and counted by repository. No other crate names a tantivy type. |
| `knobas-git` | A clone read in knobas's own process (gitoxide): a commit, a tree, a file, a merge base, a log and a diff, each as the bytes the `git` command prints, or "ask git" (ADR-0043). Also the stamp that says nothing in a working tree changed. |
| `knobas-http` | The HTTP stack the adapters share: one reqwest client, retry classes, rate limiting and the status to `SourceError` mapping. The write queue in `knobas-sync` also reads its local-quota mark (#1729). |
| `knobas-jar` | A Java archive read for the Code page's JAR view, without Java: a zip listed from its central directory and read an entry at a time (zip bombs and names that leave the archive refused), the manifest and Maven files, nested JARs, and a class file outlined as `javap` would. |
| `knobas-source-jira` | Jira Data Center adapter, with status, comment and create writes. |
| `knobas-source-confluence` | Confluence Data Center adapter, with page writes. |
| `knobas-source-gitea` | Gitea adapter: repositories, branches, pull requests, commits. |
| `knobas-source-teamcity` | TeamCity adapter: build configurations and builds, with trigger and re-run. |
| `knobas-source-kuma` | Uptime Kuma adapter: monitors from `/metrics`; pause, resume and create over socket.io with an account. |
| `knobas-source-mock` | The reference adapter. It serves the Tidewater fixture and talks to nothing. UI and engine tests use it. |
| `knobas-source-pleasant` | Pleasant Password Server adapter for the Passwords role: entries and folders mirrored, a password read live on a press (ADR-0056). Witnessed against `testenv/pleasant/`. |
| `knobas-wasm-host` | The WASM host (ADR-0028): loads an external adapter, a component built against `wit/adapter.wit`, runs it under wasmtime with a deadline and memory cap on every call and `wasi:http` held to its manifest's hosts, and hands it to the rest of knobas as a `dyn Source` (#1198). `docs_contract::check` is the docs contract `knobas adapter check` would run on a component that claims the wiki role (#2444). |
| `knobas-adapter-sdk` | The Rust SDK of the adapter standard (#2028): the `knobas:adapter` bindings, the SPI types re-exported from `knobas-source`, and the `Adapter` trait an external adapter implements, with the WIT conversions and the `export!` macro inside. Its version is the interface version it binds (1.22.0, opened by #3145, which adds `Sink::position_refused`, a sync's word that it cannot go on from its cursor; 1.21.0, opened by #2855, which adds a kind's `leaves_with_parent` inside the descriptor's JSON, extended by #3020, which adds a kind's `unread` there and a rail count's `unread` inside a rail's JSON, and by #2966 the descriptor's `compares_read`, the source actions that compare the values as read, and by #3002 and #3014 a view's `zone`, a table column's `align` and a call tree row's quiet `length` inside a view's; 1.20.0, opened by #3050, which adds a kind's `searchable` inside the descriptor's JSON, and extended by #3060, which adds `Adapter::page_draw_with_counts`, a list address's draw handed the mirror's counts; 1.19.0, opened by #3039 and extended by #3041, which adds a call tree row's and a table `state` cell's `below` state inside a view's, row read's and branch read's JSON; 1.18.0, opened by #3019, which adds a form's `proposal` and each editable field's `proposed` value inside a view's JSON; 1.17.0, opened by #2935, which adds a queued form *Save*'s values as read, `knobas:read` inside a source action's `fields`, then a values by step block's `earlier` and `later` and a column's `runs` inside a view's JSON, #2959, #2964, and `Adapter::page_branch`, a call tree's branch read when the reader opens it, with the `call_tree` block inside a view's JSON, #2982; 1.16.0, opened by #2937, which adds `Adapter::page_view_with_items`, a page view handed the shown item's children, and a kind's `opens_at.with`, then spec #2939's *Step by step*, chip and span cells and picture dialog and spec #2879's direct-only form with its loose-file field, all inside a view's or the descriptor's JSON; 1.15.0, opened by #2871 for spec #2870, which adds the `form` block inside a view's JSON, #2872, and `Adapter::direct_action`, a source action sent directly, with the descriptor's `direct_actions`, #2874; 1.14.0, opened by #2858 for spec #2857's blocks and fields inside a view's JSON, the `values_by_step` block first, #2862; 1.13.0, opened by #2839 for spec #2838's loose file, which adds `Adapter::loose_bytes`, a loose file's bytes into the host's sink, and the `file_list` block inside a view's JSON, #2842, with a short list's `opens` and a `problem` block's `links`, #2847; 1.12.0, opened by #2825, which adds `Adapter::sync_anew`, a backfill handed the cursor it discards, #2821, a search's choice of field inside a view's JSON, #2824, and `Adapter::rail_draw_with_counts`, a rail drawn from the mirror's counts, #2826; 1.11.0, which spec #2784 opened for blocks and action fields inside a view's JSON; 1.10.0 opened the payloads family, #2778; 1.9.0 opened the pages family, spec #2719; 1.8.0 added the families of spec #2638; 1.7.0's host reads the descriptor's `web_sign_in`, ADR-0050; 1.6.0 added `Adapter::ticket_fields` and `Adapter::field_options`, a ticket's fields, ADR-0054; 1.5.0 added `Adapter::project`, the docs projection, #2442, and the docs writes, #2443), not the workspace's. The features `v1_0`, `v1_3`, `v1_5`, `v1_6`, `v1_7`, `v1_8`, `v1_9`, `v1_10`, `v1_11`, `v1_12`, `v1_13`, `v1_14`, `v1_15`, `v1_16`, `v1_17`, `v1_18`, `v1_19`, `v1_20` and `v1_21` bind the frozen worlds beside it (`wit-1.0.0/`, `wit-1.3.0/`, `wit-1.5.0/`, `wit-1.6.0/`, `wit-1.7.0/`, `wit-1.8.0/`, `wit-1.9.0/`, `wit-1.10.0/`, `wit-1.11.0/`, `wit-1.12.0/`, `wit-1.13.0/`, `wit-1.14.0/`, `wit-1.15.0/`, `wit-1.16.0/`, `wit-1.17.0/`, `wit-1.18.0/`, `wit-1.19.0/`, `wit-1.20.0/`, `wit-1.21.0/`), for the host's tests of older components. Its `build.rs`, which the fixture builds with too, turns the feature on into the cfgs the code gates on: `since_1_M` (the world is 1.M or newer), `world = "1.M"` and `frozen_world` (#2787). It re-exports `WebSignInPages`, the descriptor's `web_sign_in`, which the host reads from a 1.7.0 component on (ADR-0050, ux30), and the shared HTML reader with its hook (`html`, `Hook`, #2444), and its default new page body is the text as escaped plain HTML (`html_from_text`). How to build an adapter on it is `docs/adapters/`. |
| `knobas-wasm-fixture` | Test only. The fixture external adapter the WASM host is tested with: a fixed corpus with a cursor, built to a component by `just wasm-fixture` (#1198), on `knobas-adapter-sdk`, and again against the frozen 1.0.0, 1.3.0, 1.5.0, 1.6.0, 1.7.0, 1.8.0, 1.9.0, 1.10.0, 1.11.0, 1.12.0, 1.13.0, 1.14.0, 1.15.0, 1.16.0, 1.17.0, 1.18.0, 1.19.0, 1.20.0 and 1.21.0 worlds. With `"tickets": true` it syncs two berth tickets: the 1.5.0 build moves them and offers no edits, the 1.6.0 build edits them too (ADR-0054). Every build declares its site's sign-in page `/login`, which the host reads from the 1.7.0 build on (ADR-0050), and its custom role's page *Survey desk*, which the host reads from the 1.9.0 build on (#2725). Its yard answers a transfer it let go from the payload the mirror holds, `removed`, in the 1.10.0 build on (#2778). A row action that lands is kept with its instant, and the transfer walks on by the clock from there to rest; a transfer's address answers its trace, derived from the clock, in the 1.11.0 build on; there, its head has the tabs *Overview* and *Trace* (`tab=trace`) and a *Steps* block, a step opening *Trace* at its entry (`entry`, a view-state key from 1.11.0), and a stopped one's *Overview* opens with a *Problem* block, then its facts (#2792, #2793); `"kept_script"`'s `set yard-ahead <seconds>` moves the yard's clock on (#2790). From the 1.12.0 build on, its yard's search offers a choice of field, *Key* (unset) or *Container*, on the view-state key `in` (#2824), and its backfill is handed the cursor it discards and also hands what that cursor followed and a full sync no longer keeps, walking without a cursor it cannot read (#2821); its rail drawn from the mirror counts from the counts it is handed (#2826). From the 1.13.0 build on, a transfer's head has a *Messages* tab (`tab=messages`) whose file list names its messages as loose files, picked by `message`, and answers their bytes through `loose-files.loose-bytes` (#2842); a step's heading in its trace carries a chip for each message the step wrote, a stopped one's *Problem* block links the message its step read and the answer it got, and its *Overview* lists the first four messages short and says how many there are (#2847, #2869); its fifth message is the first, `statusIn`, written again at the same path, and `follows` it, so its viewer offers *Compare with before* (#2848); a failed transfer lists three more, one past the yard's own limit, one gone from it that its sync keeps as an item of the kind `message`, and one gone and never kept (#2843); no message's path has an ending, and the invoice's content type and size are named only once its bytes were read (#2891); a transfer's row of the yard links its *Messages* tab, and one the yard let go draws none (#2869). In the 1.14.0 build, two more flows loop, each run by a fixed few of the rail lane's transfers (`lanes::LOOPED`): a *Count*, three steps over twelve bays (`B01` to `B12`), one of which stops in pass 3, and a *Tally*, two steps over 130 boxes, whose trace has 527 entries; every trace entry knows which variables it changed (`variables.rs`), a *Load* keeps a start state (#2859), and a transfer's *Variables* tab (`tab=variables`) draws them as a *values by step* block, a pass one column and of a longer trace its newest 500 entries (#2862). From the 1.16.0 build on, with `"traces": true`, a run keeps each ended transfer's trace as an item of the kind `trace` under it, which the transfer's `opens_at` names in `with`, and an ended transfer handed it is drawn from its record and that trace, on the read and on the draw, with no read of the yard (#2937). Every build from 1.15.0 on declares that it compares the values a lane's *Save* was read as (`compares_read`), which the host reads from the 1.21.0 build and drops from the older ones (#2966). From the 1.21.0 build, with `"slips": true`, a run hands each ended transfer's slip, an item of the kind `slip` under it that declares `leaves_with_parent`, so it leaves the mirror with its transfer (#2855); with `"zone": "UTC"`, every view of its page names that zone, read or drawn (#3002); and its call trees say lengths to the millisecond and its lane's table the step at the row's end (#3014). From the 1.22.0 build on, a sync that cannot go on from its cursor says so before it fails, and `"refuses_position"` has every sync handed one do it (#3145). From the 1.20.0 build on, its yard's list counts its state pills from the mirror's counts where it is handed them (#3060), and `"draw_handed": true` lists those counts in the section `handed` beside the records' ids. Its own unit tests hold that data (`cargo test -p knobas-wasm-fixture`). No external adapter ships with knobas. |
| `knobas-mockd` | Deprecated and frozen (ADR-0013). An HTTP mock of Jira and TeamCity, kept as a dev-dependency for older tests until the live suites cover them. |
| `knobas-live-cleanup` | Dev-dependency only. The one runner every live suite's `Drop` guard hands its cleanup to: a thread and runtime of its own, a bound on the whole sequence, and a report that cannot abort a test that is already unwinding (#1913). |
| `knobas-secrets` | The OS-keychain credential store behind a trait, with an in-memory store for tests. No secret reaches Postgres or crosses the bridge. |
| `knobas-site` | A source's own website shown inside knobas (ADR-0050): which addresses a site may show, the keys knobas takes from it and Esc twice, a site's states and lifetime, its session's place, the one script knobas runs in it, and the native view itself, made with raw wry as a child of the main window and given no IPC, scheme or script. Pure parts tested everywhere; the view on macOS and Windows. |
| `knobas-search` | The launcher's read side: full-text search over the mirror in the `SearchQuery` to `SearchResponse` shape. |
| `knobas-update` | knobas updates itself (ADR-0052): its own order of versions, the official updater's `latest.json`, the two compiled-in public keys and the minisign check, the *Releases* and *Pre-release builds* channels over `knobas-http`, the schedule, the download, the two files beside the profile and the Windows, Mac and AppImage installers. No Tauri; `knobas-app`'s `update.rs` wires it. Its bin `knobas-update-verify` is the release run's check. |
| `knobas-sync` | The sync engine and scheduler: one run per transaction, cursors, backoff, credential health, the run log, and the write queue. |
| `knobas-app` | The Tauri shell: window, app state, database lifecycle, profiles and the IPC commands. |

## Frontend

`app/` is Svelte 5 runes on plain Vite (no SvelteKit), TypeScript strict with
`exactOptionalPropertyTypes` and `noUncheckedIndexedAccess`.

| Path | What lives there |
| --- | --- |
| `app/src/App.svelte` | The root: the boot gate, then the shell (no first-run screen since ux31: a fresh profile opens on Tickets' zero-source state). |
| `app/src/lib/tf/tf.css`, `app/src/lib/tf/css/tokens.css` | The global stylesheet and the design tokens (`tf/css/` holds one stylesheet per page). |
| `app/src/lib/tf/` | The shell since #881: `TfShell.svelte`, and one folder per page. Routes are `tf/route.ts` (`parseTfHash`, old addresses rewritten in `tf/address.ts`), each folder's `page.ts` registers its page, `tf/pages.ts` collects them. The sections, built-in and added at run time, are the one list in `tf/sections.svelte.ts`, which every place that enumerates them reads. `tf/adapter-page/` is an adapter's page (ADR-0066): its reads, watch, rail and the switches kept per source. |
| `app/src/lib/shell/` | Lifecycle, keyboard, toasts, the write queue and shared primitives. Its `router.ts` is the pre-#881 parser, still used by the asset tree and notification clicks; new routes go in `tf/route.ts`. |
| `app/src/lib/detail/` | Link helpers and dialogs for an item's detail (`LinksPanel`, `LinkDialog`, `links.ts`, `relations.ts`) and the `view/` folder; there is no slide-over component. |
| `app/src/lib/sources/` | The helpers behind *Add a source* and a source's page: account, connection, diagnostics, schema-form, a run's walk and fixtures. There is no sources view, and no first-run wizard since ux31. |
| `app/src/lib/launcher/` | The ⌘K overlay. It binds its own hotkey and handles its own `Esc`. |
| `app/src/lib/render/` | The renderer registry (`registry.ts`: what each renderer declares, which accept a file or a fence) and the renderer port (`port.ts`) over the engines; code is highlighted in a worker (`highlight.worker.ts`, `highlight-core.ts`) by the highlighter Settings › Appearance › Code colours chooses, Pierre Highlights, TanStack Highlight or Shiki, each in `engines/` and imported when a job needs it, by `engines.ts`'s order over `languages.ts` (generated by `scripts/gen-languages.mjs`); a token carries a role (`roles.ts`, ADR-0051). `markdown.ts` is the Markdown component's engine (markdown-it, DOMPurify, links, fences to the registry; drawn by `tf/markdown/TfMarkdown.svelte`); `image.ts` turns a relative image's bytes into a blob, an SVG sanitized first; `defaults.ts` decides which renderer a file opens with from the default per file pattern (stored backend-side, `defaults.svelte.ts` holds the copy; the switcher is `tf/render/TfRendererSwitch.svelte`). The user's command renderers are `command.ts` (ADR-0033), run on the backend (`crates/knobas-app/src/renderers.rs`) and drawn sanitized in a sandboxed frame (`tf/render/TfCommandOutput.svelte`). Diagrams go through `diagram.ts` into the same frame (`frame.ts`): Mermaid (`mermaid.ts`) on the main thread; Graphviz (`graphviz.ts`, WASM) in `diagram.worker.ts`, because Tauri sends the CSP with `.html` assets only, so WASM runs there without loosening the document's `script-src`; D2 (`d2.ts`), whose Go WASM overflows a WebKit worker's stack, on the main thread of a hidden `sandbox="allow-scripts"` frame of its own (`d2-frame.html`, `d2-frame.ts`, held by `port.ts`'s `frameWorker`), served on the `knobas-render` scheme under `renderers::ENGINE_CSP` (#2381). PDFs are `pdf-core.ts` (pdf.js with scripting and form actions off; links by the Markdown rules) bound to pdf.js's own worker in `pdf.ts`, drawn page by page into canvases in the document by `tf/render/TfPdf.svelte`; a binary image is `tf/render/TfBytesImage.svelte`. |
| `app/src/lib/ipc/` | Hand-written mirrors of the command surface, one file per Rust command module in `crates/knobas-app/src/commands/`. |
| `app/src/lib/{assets,capture,inbox,standup,start-work,time}/` | Feature views. Notes and settings are pages under `tf/` (`tf/note/`, `tf/settings/`). |

Three module-level runes hold state several trees read:
`shell/health.svelte.ts` (live credential health), `shell/kind-registry.svelte.ts`
(what installed adapters declare about their kinds) and
`shell/toasts.svelte.ts`. Each exports a `create…` factory so a test can build
its own without a Tauri bridge.

### House rules

`lib/shell/house-rules.test.ts` enforces the first two by scanning the
sources on disk, so it covers code no test mounts. Each one
breaks only in a bundled build: `tauri dev` loads the Vite server over
`http://`, which gets no CSP header.

- No inline styles: no `style="…"`, no `style:` directive, no
  `setAttribute("style", …)`. `style-src 'self'` blocks them in a bundle. Use a
  class. A long wait's bar is `TfProgress` (the design system's Controls
  section), never a `<progress>`, which WKWebView draws as a tall block.
- No `{@html}`. All displayed text comes from source systems, and
  `ts_headline` output is not XSS-safe.
- No network at runtime from the app's own document. `default-src 'self'`,
  and fonts are bundled from npm. Loopback and the RFC 2606 reserved names are
  the only exemptions. A page's embed is the one thing that reaches the
  network (spec #2432): the app's `frame-src` allows `http:` and `https:` so a
  URL embed can be framed (#2441), and an HTML embed runs from the
  `knobas-render` scheme under its own policy, `EMBED_CSP` in
  `crates/knobas-app/src/renderers.rs`, which lets its scripts load and
  connect over `http(s)` (#2440). Both frames are sandboxed
  (`app/src/lib/render/embed.ts`): an HTML embed has no origin of its own, and
  a URL embed keeps its page's origin, which is never the app's (#2460).
  The app's own documents load in no frame (`frame-ancestors 'none'`, and
  `app/src/lib/shell/own-frame.ts` for the dev server, #2461), so neither
  reaches the app.
- Every `listen()` is cleaned up, including when the component unmounts before
  the promise resolves.
- No data call before `db.state === "ready"`. Commands that need `AppState`
  reject with `not_ready` during start-up, and the shell gates on the
  lifecycle.
- Secrets are never displayed, logged or read back. No command returns one.
- Contrast is at least 4.5:1 and reduced motion is respected (spec §14).

### QA without Tauri

Any screen runs in a browser with a fake behind `invoke`. `just shot` starts
the dev server on its own port (`5300 + slot`) and captures a route under
`?fake-ipc`:

```bash
just shot 3 /tmp/shots '#/tickets'
```

`?fake-ipc` turns the fake on. It only exists in the dev server: a production
build drops it, and `vite preview` then sits on "Starting the local database".
`?fake-db=starting|migrating|failed` holds the boot screen on one state
(`app/src/lib/shell/dev/fake/boot.ts` lists the others).
`?fake-sources-healthy` leaves no source that needs the reader, so no err tone
draws in the status bar. This checks layout and interaction. `just dev` or
`just demo` checks the bridge.

### Mockups

`mockups/ticket-first/` holds the clickable HTML mockups, `prototype-1.html`
to `prototype-6.html`, with the brief in `requirements.md`; `mockups/shared/`
holds the shared notes (`assets.md`, `capabilities.md`, `dataset.md`).
They are historical since 2026-10-31 (#2238) and decide nothing: UI work is
held to `docs/specs/2026-10-15-ticket-first-design-system.md` (its Controls
section for buttons and their placement), the dev-only `#/controls` specimen,
and before/after screenshots. Prototype-6's CSS became the global stylesheet.
Its rendering approach (string templates and one `innerHTML` swap per frame)
did not carry over.
