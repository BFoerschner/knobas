# Working model

The orchestrator's reference: why the numbers and rules are what they are. Workers read their brief (`implementer-brief.md`, `merge-manager-brief.md`), not this file; `integration-branch.md` holds the mechanics of a `/implement-spec` run, the only orchestrator since `/ticket-loop` was retired (Björn, 2026-11-29). History and the measurements behind these numbers are in git history and `docs/archive/`.

## Process

- **Planning runs in one window; building runs in cleared ones.** Grilling, `to-spec` and `to-tickets` happen in one unbroken context window. Every implement run starts from a cleared window with a self-contained ticket. Facts are the agent's job in the interview; the decisions are Björn's.
- **What the other repository owes is filed there, not left open** (Björn, 2026-12-10). When planning here needs something of an external adapter (`BFoerschner/knobas-adapter-*`), the planning settles it, and the agent files it in that adapter's repository as a spec that asks the adapter to build it. Where only a server can confirm the answer, the spec settles on the best reading of the API and opens with a ticket that witnesses it on the development server. The same goes the other way: what an adapter needs of knobas is an issue here. A record never ends on "open, for the adapter".
- **A ticket is a `ready-for-agent` issue.** One implementer in its own worktree, branch `issue-<N>`, test-first, a draft PR. One merge-manager reviews both axes with a deep pass on frozen surfaces, fixes, gates once on the head it merges, and squash-merges under the merge-tail lock, one PR at a time. The implementer never runs the full gate and never merges, except on a *self-merge* dispatch.
- **Self-merge**: mechanical work or a small visible change a screenshot shows, no frozen surface, no live suite, about 300 lines or fewer. The implementer gates and merges itself. Docs-only work runs `just docs-check` in place of the gate and needs no `node_modules` and no disk reservation. Docs-only is `docs/**` plus Markdown anywhere outside `crates/` and `app/`, except a file a crate opens (`docs/adapters/pages.md`, `testing.md` and `checklist.md`, which `knobas-wasm-host`'s tests quote): that takes the gate; under `.claude/` only Markdown counts, since `scripts/gate-scope.sh` scopes `settings.json` and `loop/` `full` (#1982).
- **Rulings are the worker's.** Forks, steps reserved for Björn, review findings: the agent on the work rules them and records each in the PR under **Rulings** and as an issue comment. Milestone exits are approved by an independent Opus reviewer; frozen-contract changes are ruled by the agent that lands them.
- **Models and seats**: Opus for every role (Björn, 2026-10-23). No other model (Björn, 2026-10-29: not Sonnet for self-merge tickets either). The live ceiling is in `integration-branch.md`, *Ceiling*.
- **Where precedent lives.** `docs/adr/` holds ratified architecture decisions; `docs/decisions/` holds Björn's dated rulings; `docs/archive/` holds what no longer binds but is still cited. Before reopening a settled question, read the first two.

## Live runs

ADR-0013: the real system is the witness, a mock certifies nothing. A PR touching an adapter crate, a `WriteOp`, the descriptor or the sync engine carries its live run's output in its body, naming the head it ran on. The merge-manager re-runs it only if something that suite exercises changed since that head (its fixes or the rebase touching the adapter crate, `knobas-source`, `knobas-sync`, `knobas-http`, the seed and `testenv/` scripts it uses, the app code an app-level suite drives, or the search paths below). A transcript whose head is not named is re-run.

**What the search answers** owes a live run too (#2485): #2448 changed it under the rule above, owed none, and left two live tests red until a later PR met one by chance. The trigger is a diff that changes code, not comments or `#[cfg(test)]` modules, in `crates/knobas-search/src/{lib,query,sql,corpus,under,coverage,group,frames,vocab}.rs`, in `searcher` or `search_inner` in `crates/knobas-app/src/commands/search.rs`, or in a migration that changes `sync.item_parent` or a relation `corpus.rs` reads. Such a PR carries `just gitea-live` and `just gitea-live forgejo`, which run Gitea's `under:` test through `Searcher::search` and queue on no JVM. It carries a JVM suite only for what that test cannot see:

- `frames.rs`, or a changed line naming `pipeline`, `build_config` or `build`: `just teamcity-live-seeded`.
- A changed line naming `ticket` or `epic`: `just jira-live`.
- A changed line naming `page` or `ancestor`: `just confluence-live`.

The other files in `crates/knobas-search/src/` (`excerpt`, `favourites`, `home`, `keys`, `saved`, `snippet`, `suggest`, `testing`, `types`) owe nothing: no live test reads them, and a changed type fails to compile under `just check`, which builds the ignored tests. A new live test that goes through the search joins this rule in its own PR; `grep -ln 'searcher(\|search_inner\|Searcher\|live_under::' crates/*/tests/*live*.rs` finds them.

The recipes, kept current because a suite missing from this list is one nobody runs: `just gitea-live` (and `just gitea-live forgejo` once beside it), `just gitea-live-capped`, `just start-work-live`, `just teamcity-live`, `just teamcity-live-seeded`, `just jira-live`, `just confluence-live` (`just atlassian-live` runs both), `just kuma-live`, `just estate-live` (with `ESTATE_LIVE_HCLOUD_SERVERS=0`; a run at `=1` is Björn's, since no agent creates or deletes a server), and `just search-perf`. Every recipe refuses to start without its gate variables; "N passed" is read, not trusted.

`just search-perf` is the one non-live recipe: the launcher's perf gate, the `#[ignore]`d benchmarks in `crates/knobas-search/tests/perf.rs` and `tests/coverage.rs`, and the 300k Orchestra case in `tests/orchestra_perf.rs`, built in release. It runs beside `just check` and never inside it, because its budgets are wall-clock and inside a gate they would measure the machine. A PR carries its transcript for a change to the search statement, the board queries, `saved.rs` or `corpus.rs`. A transcript counts only under the #533 standard (`docs/archive/2026-09-v1-5-unattended-rulings.md`, `## #533`): nothing else on the machine for the whole run, load under the twelve cores at start and end, the whole transcript quoted.

## Concurrency is bounded by the machine

Disjoint files do not mean disjoint resources: five implementers at once drove the 12-core, 16 GB machine to a load of 79.7 and three died (2026-08-25). The limits were measured on 2026-09-05 (#422, #425) and re-measured in October.

- **Five Rust builders at once** (Björn, 2026-11-29; four from 2026-10-31, three before). An agent counts while its worktree touches `crates/` and has not landed. Machine load no longer caps seats (Björn, 2026-10-30): the orchestrator fills every seat whatever `scripts/machine-load.sh` says, and quotes its line when it is over. Seven seats, at most five of them on Rust work; seats 6 and 7 are frontend-only, whose gate (`check-front`, 25–90 s) and builds load the machine far less (Björn, 2026-10-31).
- **One gate test run at a time** (#1892). `just test` takes a slot under `$TMPDIR/knobas-gate-slots` (`KNOBAS_GATE_SLOTS`, default 1); a waiter gets 150 s then exit 75; a gate under `merge-tail-lock.sh hold` takes the next free slot first (#1866); a dead holder's slot is reclaimed.
- **The ceiling is SysV shared memory**: macOS allows 32 segments, every postmaster holds one, and one gate can hold 17 since #3172 (13 before: `knobas-sync`'s `marked_pages` tests and two of `expired_rows` start a server each, four at once). Five builders who all run those tests at two threads beside a gate need the other 15, so there is no room for anything else. Raising `shmmni` is not wanted (Björn, #425).
- **What one gate costs is bounded**: four libtest threads per binary (`KNOBAS_TEST_THREADS`), `CARGO_BUILD_JOBS` 4, agents' own `cargo test` at `RUST_TEST_THREADS=2`, nothing under `nice`. About 200 s with the slot free, 300 to 350 s when another gate's test run holds it.
- **The loop backs off on `scripts/machine-load.sh`** (five-minute load against the cores the kernel recommends; on battery macOS parks performance cores and load figures mean nothing).
- **JVM live runs take turns** on `$TMPDIR/knobas-live-jvm.lock` (one JVM product fits the 8 GB Docker VM; a `live-up` product holds it until `live-down`, #2121); **Gitea runs** on `$TMPDIR/knobas-live-gitea.lock` (#724). Tickets run side by side; only their live runs queue.
- **Each worktree carries its own `target/`** (a Rust worktree took 18–30 GB on spec #2638): remove the worktree when its PR merges; never a shared `CARGO_TARGET_DIR`, cargo locks it during a build.
- **Sweep before a wave**: `ps aux | grep -E 'postgres|cargo|rustc'` for orphans; `ipcs -m` and `ipcrm` for segments a killed gate left.

## The gate

- **No gate runs twice on the same code** (Björn, 2026-12-18). This binds every role: implementer, merge-manager, merger, side gate, reviewer, orchestrator and release. Before starting a gate, find the last green one that covers the code (a report, a PR body, a log) and compare its SHA `<g>` with the head:
  - **`git diff --quiet <g> HEAD` says nothing changed**, whatever the commits are called (a squash, a rebase, a no-op merge): run no gate. Quote the earlier one, its SHA and its counts. It stands in for the gate at `<lock> ready` too.
  - **Something changed and `<g>` is an ancestor of the head:** `just gate <g>` runs only what that difference needs, such as the script checks for a change to scripts.
  - **Only the version changed** (a release bump: `Cargo.toml`, `Cargo.lock`, `tauri.conf.json`) on code a gate passed: run no gate, and say so in the PR body.
  - **Anything else** is gated as the rest of this section says. A red, cut-off or partial run covers nothing, and a light CI run is no gate.

  The same holds for a whole live suite and a speed run: one that passed on the same code is quoted, not repeated. Why: on 2026-12-18 a release bump started an 11-minute gate on code that had passed the same gate that morning.
- `just gate` is local, always (Björn, 2026-10-15): the full `just check`, `just check-front` when `scripts/gate-scope.sh` finds the head frontend-only, or `just check-scripts` (no cargo) when it changes only scripts and prose nothing in `crates/` or `app/src` reads. A head whose Rust and WIT changed only in comments (Björn, 2026-12-12) runs `just check-comments` (docs checks and rustfmt, no build), or `just check-doc-comments` when a doc comment changed (that, plus clippy, `cargo test --doc` and the IPC mirror check for the crates it touched: rustdoc, clippy and ts-rs read doc comments), after `check-front` or `check-scripts` when the rest of the head needs one. A file a test reads as text, and a released WIT world, stay `full`; `scripts/gate-scope.sh`'s header has the cases. Once per ticket, by the merge-manager, on the rebased head it merges; once more under the lock only when `main` moved since. `just pre-gate` runs first and fixes what is mechanical.
- **The full gate never runs on its own** (Björn, 2026-09-05): `check.yml` and `testenv.yml` are disabled since 2026-10-24 (#2035, `docs/decisions/2026-10-24-bjorn-rulings.md`), and `release.yml` is dispatched by hand. A green check is never the gate.
- **Light CI runs on every push** to `ux-polish` and `main` and on pull requests (Björn, 2026-11-22; `.github/workflows/light.yml`, `docs/decisions/2026-11-22-light-ci-on-push.md`): released migrations and WIT worlds unchanged since the newest release tag, the migration checksum list, rustfmt, the doc lists, and the front end's svelte-check, whole vitest suite and vite build. No cargo build. A red `light` run is a real failure; a green one says nothing about clippy or the Rust tests. `windows.yml` runs on pull requests that touch what it covers.
- **Platform.** With `check.yml` off nothing runs the gate on Linux: a `#[cfg(target_os = "linux")]` path, a GNU-versus-BSD difference in a script, or a Linux-only test goes unchecked, and `release.yml`'s Linux leg builds a bundle but runs no test. A change touching one of those names the gap in the PR body. `gh workflow enable check.yml` brings the Linux run back.
- **No file is appended to by every PR.** The committed test inventory, the rulings file and the §10.8 ledger were retired on 2026-10-29; a frozen-surface change is announced in the PR body (`docs/contract.md` §10.8), and the generated IPC mirror is one file per barrel.
- **`main` always passes `just check`.** The implementer rebases at most once, at the end, if `git merge-tree` shows a conflict; the merge-manager's gate covers the rebased head.

## Review economics

1. A PR is a coherent deliverable, not a task: the boundary is "could a reviewer reject this half while approving the other?". Tickets that touch the same screen or files are bundled for one agent.
2. Scrutiny follows blast radius: the deep pass for frozen contracts, migrations, concurrency and secrets; the standard pass for the rest, escalating rather than stretching.
3. One review per PR, by the merge-manager, over both axes. The implementer does not review its own diff; it proves its load-bearing logic with three mutants (implementer brief, *Testing what you claim*). Nine assertions that could not fail were caught by mutation in one batch and none by review, and the instruments failed as often as the code: an unapplied mutant reads as a kill, a compile error reads as a kill, a tree-wide `git checkout --` destroys uncommitted work.
4. Reviews run concurrently; merges are serial.
5. Reports are at most about 15 lines; transcripts go in a `<details>` block.

## Loop rules

- The ticket rules on its foreseeable forks up front. Björn's own requests run beside the queue, never behind it, and every request gets a measurable "done".
- A performance ticket is diagnosed before it is filed (up to 20 minutes on `EXPLAIN (ANALYZE, BUFFERS)` on the probe database, both statistics states); a performance agent iterates on a 2 to 3k-item corpus and runs the full 22k probe once at the end.
- Follow-ups are split by who would notice: user-visible ones are `ready-for-agent`, internal ones `backlog`. At an empty ready frontier the loop stops and reports what `backlog` holds; nothing is promoted and no researcher is dispatched without Björn (2026-10-29).
- A live test that writes reuses the shared cleanup guard (`Litter` for Gitea) or hands its cleanup to `knobas_live_cleanup::Cleanup` from its `Drop` (#1913).
- A daily check-in at the start of each of Björn's sessions: what merged, what runs, the one question that needs him.

## Test strategy by layer

- Unit tests per crate; one integration-test binary per crate (ADR-0017).
- The trait-level mock, `knobas-source-mock`, is what the UI, the sync engine and the contract battery test against. The mock source is the frontend's backend: every UI stream runs `--demo` and needs no credentials.
- `knobas-mockd` (HTTP mocks of Jira and TeamCity) is deprecated since 2026-09-03: frozen, nothing new, deleted once the live suites assert what its tests assert.
- Real products started on demand by the live recipes (`testenv/README.md`): Gitea and Uptime Kuma v2, `jetbrains/teamcity-server`, and Jira 10.3.24 with Confluence 9.2.21 on the published timebomb licences (10 users, 3 hours, fetched by `testenv/fetch-timebomb-keys.sh`). `testenv/seed` populates them with the Tidewater fixtures. The vendored vendor specs in `testenv/specs/` are reference material, not a witness.
- Frontend QA runs in headless Chrome against the vite dev server with `?fake-ipc`, never `vite preview`, per-agent port. It certifies layout and interaction, never the bridge, whose witness is the IPC-seam suite over a scratch database.
- A milestone exit is an independent review on current `main` plus every live suite green.
