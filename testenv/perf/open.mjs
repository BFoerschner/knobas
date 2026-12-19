// How long opening a page takes, from the press to its first useful content and to settled (the instant-open pass of
// PR #2479, 2026-11-12, `docs/decisions/2026-11-12-opening-a-page-draws-what-the-mirror-holds.md`). Each place is
// pressed with real input (a mouse press over the DevTools protocol), on its first visit after the app started and
// again on its return, at each CPU throttle. `open-probe.js` is the page half.
//
//   node testenv/perf/open.mjs --app <url> --out <file.json> [--throttle 1,4] [--only a,b] [--rounds first,return]
//                               [--attach <debug port>] [--check budget-open.json --lines real] [--set nav|inner|orchestra [--standin <url>]] [--items inner-items.json]
//                               [--no-big-folders] [--set extremes [--no-seed] [--keep-extremes]] [--trace <dir> [--trace-places a,b] [--trace-cpu]]
//
// --set   `nav` (the default): the nav pages and the detail pages their rows open; `inner` (the inner-pages pass,
//         2026-11-12): a repository's landing and tabs, files, a commit, Compare, *New pull request*, a pull request's
//         tabs and a run's tabs, at the items `--items` names for each throttle, so each throttle's first open is a
//         read knobas has never made; and big folders (`big-folders.mjs`, the big-folder pass, 2026-11-13): two scratch
//         repositories on the live Gitea, one cloned by knobas and one read from the forge, made for the run and
//         removed after it (`--no-big-folders` leaves them out); and big compares (`big-compare.mjs`, the compare pass,
//         2026-11-13): branches of 300, 3,000 and 10,000 changed files in a repository knobas cloned and in one it did
//         not, made for the run and removed after it (`--no-big-compares` leaves them out)
//         `extremes` (the extremes pass, 2026-11-13; `extremes.mjs`): the worst shapes a real team's data has, seeded
//         on the live products for the run (`testenv/seed-extremes.sh`, idempotent), synced through the profile's own
//         sources, and removed after it; `--no-seed` takes them as already seeded and synced, `--keep-extremes` leaves
//         them on the products
//         `orchestra` (spec #3047, #3048; `orchestra-budget.sh`): the Orchestra places on the multiplied mirror sample,
//         with `--standin <url>`, the stand-in that holds every read of the source: each open then says how many
//         requests reached it before the useful frame and before settled
// --app   a built app, `?fake-ipc&fake-real=<port>` on the saved scale database (examples/headless_ipc.rs), as
//         `just frame-budget --real` runs it
// --check fail (exit 1) when a place's useful or settled time, or rows moved after its first useful frame, is over
//         its line in that file
//
// Rounds: `first` (the first press after the app started and was up `--first-after` ms, 6 s by default), `return` (left for one other page and pressed again),
// `late` (left for every other section first, so the kept pages have turned over) and `synced` (left, then every
// source ends a run that changed something, `?fake-hooks`'s `__fake.emit`, then pressed again).
//
// Per place and round it prints and saves: the first frame, the first frame with useful content (the place's rows,
// nothing waiting), settled (the page's DOM quiet 700 ms after that), the rows that moved after the first useful
// frame, and every IPC call between the press and settled with its start and end.
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { attach, failedLine, isStalled, launch, runCase, sizeFrom, tracer, unlessStalled, viewport, sleep, withParams } from "./cdp.mjs";
import * as bigFolders from "./big-folders.mjs";
import * as bigCompare from "./big-compare.mjs";
import * as extremes from "./extremes.mjs";
import { longTransfer, pickValuesView } from "./long-transfer.mjs";
import { looseDrawn } from "./loose-drawn.mjs";
import { judge } from "./open-check.mjs";

const args = process.argv.slice(2);
/** `--size WxH@scale`: the page's CSS pixels and device scale (cdp.mjs; 1440x868@1 by default). */
const size = sizeFrom(args);
const opt = (name, fallback = null) => { const i = args.indexOf(name); return i >= 0 ? args[i + 1] : fallback; };
const app = opt("--app");
const out = opt("--out") ?? "open.json";
const throttles = (opt("--throttle") ?? "1").split(",").map(Number);
const only = opt("--only")?.split(",") ?? null;
const rounds = (opt("--rounds") ?? "first,return,late,synced").split(",");
const check = opt("--check");
/** How long the app has been up before a first visit's press: a person starts it and looks a moment later. */
const firstAfter = Number(opt("--first-after", "6000"));
const lines = opt("--lines") ?? "real";
const set = opt("--set") ?? "nav";
/** `--standin <url>`: the stand-in every read of the Orchestra source goes to, whose record each open counts from. */
const standin = opt("--standin");
/** `--trace <dir>`: each round of the places `--trace-places` names (every place without it) under a Chrome trace (`measure`). */
const traceDir = opt("--trace");
const tracePlaces = opt("--trace-places")?.split(",") ?? null;
/** `--trace-cpu`: the traces sample the JavaScript too (V8's CPU profiler), which costs the open some time. */
const traceCpu = args.includes("--trace-cpu");
if (traceDir) mkdirSync(traceDir, { recursive: true });
const items = JSON.parse(readFileSync(opt("--items") ?? new URL("./inner-items.json", import.meta.url), "utf8"));
if (!app) { console.log("open.mjs: --app <url> is required"); process.exit(2); }
// Taken away in the reverse of the order they were made: each puts back the Gitea source's owners and the clones root it
// found, and the big compares found the big folders' (the WSL block, 2026-11-13: both at once could leave the source
// owning a deleted org). One handler for a signal, so a stopped run takes them away once, in that order.
const downAll = async () => {
  await bigCompare.down();
  await bigFolders.down();
  await extremes.down();
};
for (const signal of ["SIGINT", "SIGTERM"]) process.on(signal, () => void downAll().finally(() => process.exit(130)));
setTimeout(() => { console.log("watchdog: gave up"); void downAll().finally(() => process.exit(3)); }, Number(opt("--max-minutes", set === "extremes" ? "180" : "45")) * 60000).unref();
const withBig = set === "inner" && !args.includes("--no-big-folders");
// The big compares (the compare pass, 2026-11-13): branches of 300, 3,000 and 10,000 changed files, with a clone and without.
const withCompares = set === "inner" && !args.includes("--no-big-compares");

const base = app.replace(/#.*$/, "");
/**
 * A section's nav entry, by its section: its link names the place last shown in it, which from another section is any
 * page of it (`#/page/<id>`, `#/build/<pipeline>/<run>`, 2026-11-13). A build from before that has no `data-section`.
 */
const nav = (section) => `.tf-nav a[data-section="${section}"], .tf-nav a[href="#/${section}"], .tf-nav a[href^="#/${section}/"]`;
/** The cog, by its name: its link too names the place last shown in Settings. */
const GEAR = `a.tf-iconbtn[aria-label="Settings"]`;
const shown = ".tf-kept:not([hidden])";
/** The fixture's page, its nav entry's section (#2727), and its yard on the source `fixture-page.mjs` adds (#2755). */
const PAGE = "wasm-fixture.survey-desk";
const YARD = `#/${PAGE}/perf-yard`;
/** A loose file drawn in a file list's viewer. */
const MESSAGE_DRAWN = looseDrawn(shown);
/** A *Trace* tab's own entry: the log panel on *Overview* (#2991) holds entries too, drawn before the tab is pressed. */
const TRACE_DRAWN = `${shown} .tf-tl:not(.tf-tl-panelled) .tf-tl-e`;
/** The yard's transfer of 527 trace entries (#2868). */
const LONG = `${YARD}/transfer/${longTransfer()}`;
/** Its *Variables* tab pressed on its *Overview*: in the view `view`, picked on the page before, or as the fixture fixes it. */
const variables = (name, view, useful) => ({ name, rounds: ["first", "return"], start: LONG, ...(view === null ? {} : { view, params: "fake-page-views" }), press: `${shown} .tf-tabs a[href*="tab=variables"]`, hash: `${YARD}/`, useful: `${shown} ${useful}`, min: 1, back: `${shown} .tf-tabs a:first-child` });

/**
 * The places. `start`: the address the app is opened at for a first visit; `press`: what is pressed (a selector,
 * the first visible match in the shown page or the nav); `useful`: the selector whose `min` visible matches are the
 * place's useful content; `away`: the nav entry pressed to leave before a return; `back`: for a place opened from a
 * row, the press that shows the row again before the return's press; `backGo`: the address that does, where `Esc` goes
 * elsewhere (up the page's own section, #2576); `params`: what the app is loaded with beside `--app`'s own; `view`: the
 * view of *Variables* picked on the backend before.
 */
const PLACES = [
  { name: "inbox", start: "#/time", press: nav("inbox"), hash: "#/inbox", useful: ".tf-ib", min: 5, away: "time" },
  { name: "tickets-board", start: "#/time", press: nav("tickets"), hash: "#/tickets", useful: ".tf-tcard", min: 5, away: "time" },
  // A view of every ticket that shows them all on opening (ux18), by its address from Time, so no other view's cards are
  // on the page when it opens: fifty a column, its pages as it scrolls; its list, sorted on the server, a page of 200.
  { name: "tickets-all-view", start: "#/time", go: "#/tickets/perf-every-ticket", hash: "#/tickets/perf-every-ticket", useful: ".tf-tcard", min: 5, away: "time" },
  // The same view with the setting off: eight a column, the line it is held to beside the setting's cost.
  { name: "tickets-all-off", start: "#/time", go: "#/tickets/perf-every-ticket-off", hash: "#/tickets/perf-every-ticket-off", useful: ".tf-tcard", min: 5, away: "time" },
  { name: "tickets-all-list", start: "#/time", go: "#/tickets/perf-every-ticket-list", hash: "#/tickets/perf-every-ticket-list", useful: ".tf-tbl tbody tr[data-entity]", min: 5, away: "time" },
  { name: "ticket", parent: "tickets", start: "#/tickets", press: `${shown} .tf-tcard`, hash: "#/ticket/", useful: ".tf-ticketpage .tf-tkhead, .tf-ticketpage .tf-facts", min: 2, marks: { held: [[".tf-ticketpage .tf-tkacts", 1]] }, back: "Escape" },
  { name: "code", start: "#/time", press: nav("code"), hash: "#/code", useful: `a[href^="#/repo/"], a[href^="#/pr/"]`, min: 5, away: "time" },
  { name: "repo", parent: "code", start: "#/code", press: `${shown} a[href^="#/repo/"]`, hash: "#/repo/", useful: ".tf-repohead, .tf-tabs", min: 2, back: "Escape" },
  // Its return leaves by the list's address: `Esc` goes up to the pull request's repository (#2576), which lists none (#2602).
  { name: "pull-request", parent: "code", start: "#/code/prs", press: `${shown} a[href^="#/pr/"]`, hash: "#/pr/", useful: ".tf-pr .tf-side, .tf-pr .tf-md, .tf-pr .tf-cfail", min: 1, marks: { held: [[".tf-fhead.tf-holds", 1]] }, backGo: "#/code/prs" },
  { name: "docs", start: "#/time", press: nav("docs"), hash: "#/docs", useful: ".tf-dh-row", min: 5, away: "time" },
  { name: "docs-space", parent: "docs", start: "#/docs", press: `${shown} a.tf-dh-spacelink[href="#/docs/space/SCLENG"]`, hash: "#/docs/space/", useful: ".tf-dh-row", min: 10, back: "Escape" },
  { name: "docs-page", parent: "docs", start: "#/docs/space/SCLENG", press: `${shown} a.tf-dh-rowt[href^="#/page/"]`, hash: "#/page/", useful: ".tf-rd-main h1", min: 1, titled: true, back: "Escape" },
  // A page opened from another page (Björn, 2026-11-25: the old page stayed until the new one was read), SCLENG's *API
  // reference* to its *Architecture*: useful once the new page is drawn, not its frame, which waits (`aria-busy`, bars).
  { name: "docs-page-next", start: "#/page/live-confluence%3A360519", go: "#/page/live-confluence%3A360508", hash: "#/page/live-confluence%3A360508", useful: ".tf-rd-main .tf-rd-page:not([aria-busy]) h1", min: 1, rounds: ["first"], away: "time" },
  // A page come back to by Docs' entry from another section (2026-11-13): `before` opens it once, and it has no first visit.
  { name: "docs-page-back", start: "#/docs/space/SCLENG", before: `${shown} a.tf-dh-rowt[href^="#/page/"]`, returnsOnly: true, press: nav("docs"), hash: "#/page/", useful: ".tf-rd-main h1", min: 1, marks: { held: [[".tf-rd-head .tf-acts", 1]] }, away: "time" },
  { name: "builds", start: "#/time", press: nav("builds"), hash: "#/builds", useful: ".tf-row", min: 5, away: "time" },
  { name: "pipeline", parent: "builds", start: "#/builds", press: `${shown} a[href^="#/builds/live-teamcity%3AbuildType%3AScale"]`, hash: "#/builds/", useful: ".tf-row", min: 5, back: "Escape" },
  { name: "run", parent: "builds", start: "#/builds", press: `${shown} a[href^="#/build/"]`, hash: "#/build/", useful: ".tf-bhead, .tf-runbody", min: 2, back: "Escape" },
  // A run pressed on a pipeline's page (#2571): the path `run` measured before #2570 made a bare `#/builds` *All pipelines*.
  // The run page waits for its pipeline's row of the rail's read, already read for the pipeline's page.
  { name: "pipeline-run", parent: "builds", start: "#/builds/live-teamcity%3AbuildType%3AScale_Platform_Terraform_Build", press: `${shown} .tf-runs a[href^="#/build/"]`, hash: "#/build/", useful: ".tf-bhead, .tf-runbody", min: 2, back: "Escape" },
  // Builds' *All pipelines* (*Recent* until #2570): every pipeline's runs newest first, by its address from Time, and a run
  // opened from it. A bare `#/builds` draws it too (the `builds` place) until another place of Builds was stood on.
  { name: "builds-recent", start: "#/time", go: "#/builds/recent", hash: "#/builds/recent", useful: ".tf-recent tr.tf-row", min: 5, away: "time" },
  // *Recent* opened the moment the app has drawn its nav, the shell's start-up reads still out and the throttle on from
  // the press (#2569, `docs/decisions/2026-11-27-builds-first-open.md`): a person who starts knobas to look at the runs. Its
  // first read is the window's rows; `drawn` is the line to read at 4x and 6x, where a frame's timestamp predates it.
  { name: "builds-recent-start", rounds: ["first"], start: "#/time", soon: { drawn: ".tf-nav", ms: 0 }, go: "#/builds/recent", hash: "#/builds/recent", useful: ".tf-recent tr.tf-row", min: 5 },
  // A folder's runs (#2570): the scale estate's *Scale test › Payments*, twelve of its 91 pipelines, by its address from
  // Time. Its table waits for the pipeline list, which names the folder's pipelines.
  { name: "builds-folder", start: "#/time", go: "#/builds/folder/live-teamcity/Scale%20test/Payments", hash: "#/builds/folder/", useful: ".tf-recent tr.tf-row", min: 5, away: "time" },
  { name: "recent-run", parent: "builds", start: "#/builds/recent", press: `${shown} .tf-recent a.tf-run-pno, ${shown} .tf-runs a[href^="#/build/"]`, hash: "#/build/", useful: ".tf-bhead, .tf-runbody", min: 2, backGo: "#/builds/recent" },
  // A run pressed on a repository's Builds tab (Björn, 2026-11-16: "click on the run … and open the build itself immediately"):
  // its cell is a link to the run on Builds. A repository three pipelines built. Back on the tab by its address: since
  // #2559 `Esc` on a run goes up to its pipeline, which holds no `.tf-rbt` table (#2620, as `recent-run`).
  { name: "repo-builds-run", parent: "code", start: "#/repo/live-gitea%3Ascale-data%2Fbi-dashboards/builds", press: `${shown} .tf-rbt a.tf-rbt-cell`, hash: "#/build/", useful: ".tf-bhead, .tf-runbody", min: 2, backGo: "#/repo/live-gitea%3Ascale-data%2Fbi-dashboards/builds" },
  { name: "monitors", start: "#/time", press: nav("monitors"), hash: "#/monitors", useful: ".tf-mon-state", min: 5, away: "time" },
  // Assets by its nav entry (2026-11-19, Björn: "can you enable assets again in ux21?"): the estate's first column drawn,
  // and an asset pressed in it, usable once the level it holds is drawn beside it (the perf estate's root, its eight
  // hypervisors under it, which `perf-estate.mjs` imports, #2763, beside a second root, so `#/assets` opens none by itself).
  { name: "assets", start: "#/time", press: nav("assets"), hash: "#/asset", useful: "ol.col button.row", min: 1, away: "time" },
  // A VM holding 300 containers (the perf estate's first): its column drawn whole, since a 300-row column that windowed
  // dropped to 48 fps scrolling at CPU 6x.
  { name: "asset-long", rounds: ["first", "return"], start: "#/asset/asset%3Aperf-hv01", press: `${shown} ol.col[data-col="2"] button.row[data-asset="asset:perf-hv01-vm001"]`, hash: "#/asset/asset:perf-hv01-vm001", useful: `ol.col[data-col="3"] button.row`, min: 5, back: "Escape" },
  { name: "asset", parent: "assets", start: "#/assets", press: `${shown} ol.col[data-col="0"] button.row[data-asset="asset:perf-site"]`, hash: "#/asset/", useful: `ol.col[data-col="1"] button.row`, min: 5, back: "Escape" },
  { name: "standup", parent: "time", start: "#/time", press: `${shown} a[href="#/time/standup"]`, hash: "#/time/standup", useful: ".tf-su-h, .tf-su-body", min: 2, back: `${shown} a[href="#/time"]` },
  { name: "time", start: "#/docs", press: nav("time"), hash: "#/time", useful: ".tf-tm-wrap", min: 1, away: "docs" },
  // An adapter page (spec #2719, #2755): the fixture's yard on its source `perf-yard`, which `fixture-page.mjs` installs
  // into the backend's copy, opened by its nav entry (#2727; the copy's one source of the page), drawn from the mirror and
  // then read; and a row's press, a transfer's address. Useful when its table's rows are drawn, then its head. Its table is
  // watched: new transfers join at its top while nobody points (ADR-0067, #2745), which is `joined`, not moved (#2767).
  { name: "adapter-page", start: "#/time", press: nav(PAGE), hash: `#/${PAGE}`, useful: `${shown} .tf-vt-body [role=row]`, min: 5, joins: ".tf-vt-body", away: "time" },
  { name: "adapter-row", rounds: ["first", "return"], start: YARD, press: `${shown} .tf-vt-body [role=row].tf-row`, hash: `${YARD}/`, useful: `${shown} .tf-pv h1`, min: 1, back: "Escape" },
  // A transfer's *Trace* (spec #2784, #2806): its tab pressed on the address a row opened (`before`), useful once the
  // timeline's first entry is drawn; *Overview* shows the address again before the return.
  { name: "adapter-trace", rounds: ["first", "return"], start: YARD, before: `${shown} .tf-vt-body [role=row].tf-row`, press: `${shown} .tf-tabs a[href*="tab=trace"]`, hash: `${YARD}/`, useful: TRACE_DRAWN, min: 1, back: `${shown} .tf-tabs a:first-child` },
  // A transfer's *Messages* (spec #2838, #2853): its tab pressed on the address a row opened (`before`), useful once the
  // first message is read and the viewer beside the list says what it is: a gzip, so its offer and that it is not drawn.
  // The bytes are read live on the first press (a person's read, ADR-0069), the list from the address's held read.
  // *Overview* shows the address again before the return.
  { name: "adapter-messages", rounds: ["first", "return"], start: YARD, before: `${shown} .tf-vt-body [role=row].tf-row`, press: `${shown} .tf-tabs a[href*="tab=messages"]`, hash: `${YARD}/`, useful: MESSAGE_DRAWN, min: 1, back: `${shown} .tf-tabs a:first-child` },
  // The same tab opened on a message that is drawn: the invoice's row in *Overview*'s short list (#2847), useful once the
  // XML view shows its lines, as the Code page does a file's.
  { name: "adapter-message-xml", rounds: ["first", "return"], start: YARD, before: `${shown} .tf-vt-body [role=row].tf-row`, press: `${shown} a[href*="-m3"][href*="tab=messages"]`, hash: `${YARD}/`, useful: `${shown} .tf-loose[data-shows=xml] .tf-code > div`, min: 4, back: `${shown} .tf-tabs a:first-child` },
  // The transfer of 527 trace entries over 130 passes (spec #2857, #2868), opened by its address: its *Trace* tab, whose
  // timeline holds the newest 500; a tick of its steps bar in the middle of them, useful once the entry it leads to is
  // drawn and marked; and its *Variables* tab in each view. The fixture fixes *Step by step* (#2942), so the other three
  // load the app with `?fake-page-views` and pick their view on the backend first.
  { name: "adapter-long-trace", rounds: ["first", "return"], start: LONG, press: `${shown} .tf-tabs a[href*="tab=trace"]`, hash: `${YARD}/`, useful: TRACE_DRAWN, min: 1, back: `${shown} .tf-tabs a:first-child` },
  { name: "adapter-long-tick", rounds: ["first", "return"], start: LONG, press: `${shown} [aria-label="Steps"] a[href*="entry=272&"]`, hash: `${YARD}/`, useful: `${shown} .tf-tl-e[aria-current="true"]`, min: 1, back: `${shown} .tf-tabs a:first-child` },
  variables("adapter-values-grid", "grid", ".tf-vbs-grid .tf-vbs-c"),
  variables("adapter-values-at-step", "at_step", ".tf-vbs-tbl tbody td"),
  variables("adapter-values-changes", "changes", ".tf-chg-row"),
  variables("adapter-values-steps", null, ".tf-sbs-row"),
  // A failed transfer's *Overview* (spec #2784, story 79, #2817): a row of the yard narrowed to *Failed* pressed, useful
  // once its problem block is drawn. Back by the narrowed yard's address, so the return presses a failed row again.
  { name: "adapter-problem", rounds: ["first", "return"], start: `${YARD}?state=failed`, press: `${shown} .tf-vt-body [role=row].tf-row`, hash: `${YARD}/`, useful: `${shown} .tf-problem`, min: 1, backGo: `${YARD}?state=failed` },
  { name: "settings", start: "#/time", press: GEAR, hash: "#/settings", useful: ".tf-stg-src", min: 3, back: "Escape" },
  // The parts held unseen until their reads answer (the nothing-moves pass, 2026-11-17): usable once they show, as
  // `open-probe.js` counts no box held unseen. A Settings section is pressed from the rail and comes back from Sources;
  // the list is pressed on Tickets and comes back from Board. They have no round from another section.
  { name: "settings-backup", rounds: ["first", "return"], start: "#/settings/sources", press: `${shown} a[href="#/settings/backup"]`, hash: "#/settings/backup", useful: ".tf-stg-checks .tf-ck", min: 3, back: `${shown} a[href="#/settings/sources"]` },
  { name: "settings-renderers", rounds: ["first", "return"], start: "#/settings/sources", press: `${shown} a[href="#/settings/renderers"]`, hash: "#/settings/renderers", useful: ".tf-stg-sec h2", min: 2, back: `${shown} a[href="#/settings/sources"]` },
  { name: "sets", start: "#/time", press: nav("sets"), hash: "#/sets", useful: ".tf-sets .tf-row, .tf-sets .tf-empty", min: 1, away: "time" },
  { name: "tickets-list-switch", rounds: ["first", "return"], start: "#/tickets", press: `${shown} .tf-seg[aria-label="Layout"] button:last-child`, hash: "#/tickets", useful: ".tf-tbl tbody tr[data-entity]", min: 5, back: `${shown} .tf-seg[aria-label="Layout"] button:first-child` },
  { name: "launcher", start: "#/tickets", key: { key: "k", code: "KeyK", modifiers: 4, windowsVirtualKeyCode: 75 }, hash: "#/", useful: "[role=dialog] [role=option], .tf-launch li, .tf-lr", min: 3, back: "Escape", anywhere: true },
];
/**
 * The Orchestra places (spec #3047, #3048; `just open-budget --orchestra`, `orchestra-budget.sh`): the Orchestra page on
 * the source `orchestra-sample`, a mirror of the adapter's sample at a real server's counts, every read of it held by
 * the stand-in, so each is useful only from what the mirror holds. Useful when its rows, or a process's head and steps,
 * are drawn. The ids and the addresses are the sample's and the adapter's at the pin `testenv/orchestra-sample.sh`
 * names (a pin move checks them): BOLT_Mudguard, its busiest scenario (some 3,100 processes multiplied); BOLT_PA_Wheel,
 * one with channels; the group *Bearing*; and a completed process the server still has, with its trace and three
 * messages kept. Every process stands at `processes` (since adapter 0.17.0 the nav entry opens the server's page, whose
 * events only a read can say). A place is opened as a reader would: an address (a rail row's or a link's, `go`), a tab, or J on a process opened from its scenario's list. A tab place
 * and the J press are `fresh`: what the page drew before the press does not count.
 */
const ORC_PAGE = "orchestra.server";
const ORC = `#/${ORC_PAGE}/orchestra-sample`;
const ORC_SCENARIO = `${ORC}/scenario/41ba78d4-dad1-6307-acba-f29b77a13a37`;
const ORC_ENDED = `${ORC}/process/${encodeURIComponent("ORC:P:000000000000001020/0345")}`;
/** A scenario with channels: the one above has none. */
const ORC_WIRED = `${ORC}/scenario/9282a88e-920c-2bc5-91d1-260652933ce8`;
/** Rows that open on a press, a list of processes; and any row, since a channel, a timer and a health check open nothing. */
const ORC_ROWS = `${shown} .tf-vt-body [role=row].tf-row`;
const ORC_ANY_ROWS = `${shown} .tf-vt-body [role=row]`;
const ORC_TAB = (tab) => `${shown} .tf-tabs a[href$="?tab=${tab}"]`;
const ORC_FIRST_TAB = `${shown} .tf-tabs a:first-child`;
/** The process's identifier, the last crumb: what says which process is drawn. */
const ORC_WHICH = `${shown} .tf-crumbs strong`;
/** A process's *Overview* from its kept trace: its head, and its run's steps. */
const ORC_PROCESS = [[`${shown} h1`, 1], [ORC_WHICH, 1], [ORC_ANY_ROWS, 1]];
const ORCHESTRA = [
  { name: "orc-every", start: "#/time", go: `${ORC}/processes`, hash: `${ORC}/processes`, useful: ORC_ROWS, min: 5, joins: ".tf-vt-body", away: "time" },
  { name: "orc-scenario", start: "#/time", go: ORC_SCENARIO, hash: ORC_SCENARIO, useful: ORC_ROWS, min: 5, joins: ".tf-vt-body", away: "time" },
  { name: "orc-group", start: "#/time", go: `${ORC}/group/1`, hash: `${ORC}/group/1`, useful: ORC_ROWS, min: 5, joins: ".tf-vt-body", away: "time" },
  { name: "orc-channels", rounds: ["first", "return"], start: ORC_WIRED, press: ORC_TAB("channels"), hash: `${ORC_WIRED}?tab=channels`, useful: ORC_ANY_ROWS, min: 5, fresh: "nodes", back: ORC_FIRST_TAB },
  { name: "orc-landscape", rounds: ["first", "return"], start: ORC_SCENARIO, press: ORC_TAB("landscape"), hash: `${ORC_SCENARIO}?tab=landscape`, useful: ORC_ANY_ROWS, min: 1, fresh: "nodes", back: ORC_FIRST_TAB },
  { name: "orc-timers", rounds: ["first", "return"], start: ORC_SCENARIO, press: ORC_TAB("timers"), hash: `${ORC_SCENARIO}?tab=timers`, useful: ORC_ANY_ROWS, min: 1, fresh: "nodes", back: ORC_FIRST_TAB },
  { name: "orc-health", start: "#/time", go: `${ORC}/server?tab=checks`, hash: `${ORC}/server?tab=checks`, useful: ORC_ANY_ROWS, min: 5, away: "time" },
  { name: "orc-overview", start: "#/time", go: ORC_ENDED, hash: ORC_ENDED, useful: ORC_PROCESS, away: "time" },
  { name: "orc-trace", rounds: ["first", "return"], start: ORC_ENDED, press: ORC_TAB("trace"), hash: `${ORC}/process/`, useful: `${shown} .tf-sbs-row`, min: 1, back: ORC_FIRST_TAB },
  { name: "orc-message", rounds: ["first", "return"], start: ORC_ENDED, press: ORC_TAB("messages"), hash: `${ORC}/process/`, useful: MESSAGE_DRAWN, min: 1, back: ORC_FIRST_TAB },
  // J on a process opened from its scenario's list (`before`): the next process's identifier, the last
  // crumb. The return goes back with K and presses J again.
  { name: "orc-j", rounds: ["first", "return"], start: ORC_SCENARIO, before: ORC_ROWS, key: { key: "j", code: "KeyJ", windowsVirtualKeyCode: 74 }, hash: `${ORC}/process/`, useful: ORC_WHICH, min: 1, fresh: "words", back: { key: "k", code: "KeyK", windowsVirtualKeyCode: 75 } },
];
/**
 * The inner pages at one throttle's items. Each starts at an address (`start`, drawn and quiet before the press), and
 * is opened by a press (`press`), a key and the words typed after it (`key`, `text`), or the address a link inside the
 * page would set (`go`). `useful` is a list of [selector, min, counted unseen] that must all hold with nothing waiting;
 * `marks` are timed when they first hold (what draws after the useful content). A return leaves by `away` (a press) or
 * `awayGo` (an address) and opens the place again the same way.
 */
const enc = encodeURIComponent;
const encPath = (path) => path.split("/").map(enc).join("/");
const CODE_LINES = [`${shown} pre.tf-code .tf-l`, 5];
function innerPlaces(i) {
  const R = `#/repo/${enc(i.repo)}`;
  const tab = (t) => `${shown} .tf-tabs a[href="${R}/${t}"]`;
  const files = `${shown} .tf-tabs a[href="${R}/files"], ${shown} .tf-tabs a[href="${R}"]`;
  const treeTop = [`${shown} .tf-ftree .tf-d0`, 3];
  const file = (path) => `${R}/files/${encPath(path)}`;
  const diff = [`${shown} .tf-diff .tf-dbody`, 1];
  const PR = `#/pr/${enc(i.pr)}`;
  const prTab = (pr, t) => `${shown} .tf-tabs a[href="#/pr/${enc(pr)}/${t}"]`;
  const prOverview = `${shown} .tf-tabs a[href="${PR}"]`;
  const RUN = `#/build/${enc(i.pipeline)}/${enc(i.run)}`;
  return [
    { name: "repo-landing", start: "#/code", go: R, hash: R, useful: [treeTop, [`${shown} .tf-fileview .tf-md, ${shown} .tf-fileview .tf-rendered > *`, 1]], marks: { tree: [treeTop], lastCommit: [[`${shown} .tf-lastc-msg`, 1]], branchList: [[`${shown} select[aria-label="Branch"] option`, 2, true]], newPr: [[`${shown} .tf-repohead a.tf-primary`, 1]] }, awayGo: "#/code" },
    { name: "files-deep", start: R, go: file(i.deep), hash: file(i.deep), useful: [CODE_LINES, [`${shown} .tf-ftree a[href="${file(i.deep)}"]`, 1]], awayGo: R },
    { name: "files-go-to", start: R, key: { key: "t", code: "KeyT", windowsVirtualKeyCode: 84 }, text: i.find, hash: R, useful: [[`${shown} .tf-gotof`, 1]], awayKey: true },
    { name: "file-small", start: R, go: file(i.small), hash: file(i.small), useful: [CODE_LINES], awayGo: R },
    { name: "file-large", start: R, go: file(i.large), hash: file(i.large), useful: [CODE_LINES], awayGo: R },
    { name: "file-readme", start: file(i.small), press: `${shown} .tf-ftree a[href="${file(i.readme)}"]`, hash: file(i.readme), useful: [[`${shown} .tf-fileview .tf-md > *`, 1]], awayGo: file(i.small) },
    { name: "file-binary", start: `#/repo/${enc(i.binaryRepo)}`, go: `#/repo/${enc(i.binaryRepo)}/files/${encPath(i.binary)}`, hash: `#/repo/${enc(i.binaryRepo)}/files/`, useful: [[`${shown} .tf-fileview canvas, ${shown} .tf-fileview iframe, ${shown} .tf-fileview embed, ${shown} .tf-fileview .tf-pdf, ${shown} .tf-fileview .tf-dim`, 1]], awayGo: `#/repo/${enc(i.binaryRepo)}` },
    { name: "repo-branches", start: R, press: tab("branches"), hash: `${R}/branches`, useful: [[`${shown} .tf-rbranches tbody tr`, 5]], away: files },
    { name: "repo-commits", start: R, press: tab("commits"), hash: `${R}/commits`, useful: [[`${shown} .tf-rcommits tr.tf-row`, 10]], away: files },
    { name: "repo-builds", start: R, press: tab("builds"), hash: `${R}/builds`, useful: [[`${shown} .tf-rbt tbody tr, ${shown} .tf-rbp-ok, ${shown} .tf-rbruns tbody tr, ${shown} .tf-rb-notrun, ${shown} .tf-kept:not([hidden]) .tf-nohere`, 1, false, "^Reading"]], away: files },
    { name: "repo-commit", start: `${R}/commits`, go: `${R}/commits/${enc(i.commit)}`, hash: `${R}/commits/`, useful: [diff], marks: { head: [[`${shown} h2.tf-cgroup-h .tf-mono`, 1]] }, awayGo: `${R}/commits` },
    { name: "repo-compare", start: R, press: tab("compare"), hash: `${R}/compare`, useful: [[`${shown} .tf-cform`, 1], [`${shown} .tf-cdiff .tf-diff, ${shown} .tf-cdiff .tf-empty`, 1]], away: files },
    // Compare pressed 300 ms after the landing's tree drew, before the page builds it ahead (Fable's ruling, the
    // compare-first-open pass, 2026-11-20): the path a quick reader takes keeps a number of its own.
    { name: "repo-compare-cold", start: R, soon: { drawn: treeTop[0], ms: 300 }, press: tab("compare"), hash: `${R}/compare`, useful: [[`${shown} .tf-cform`, 1], [`${shown} .tf-cdiff .tf-diff, ${shown} .tf-cdiff .tf-empty`, 1]], away: files },
    // A branch of many files (8, 13 and 8 in the three sets): its list of files, every row counted wherever it stands, and
    // the first file's lines on screen. Not three cards on screen: the form stands above the diff, so at 1440x868 one or
    // two reach the window whatever the branch changes, and the place never counted as useful (the ux21 pass).
    { name: "compare-large", start: R, go: `${R}/compare/${enc(i.branch)}`, hash: `${R}/compare/`, useful: [[`${shown} .tf-cform`, 1], [`${shown} .tf-cdiff .tf-flist button`, 3, true], [`${shown} .tf-cdiff .tf-diff .tf-dbody`, 1]], awayGo: R },
    { name: "new-pull-request", start: R, press: `${shown} .tf-repohead a.tf-primary`, hash: `${R}/compare/`, useful: [[`${shown} .tf-cform`, 1], [`${shown} .tf-cdiff .tf-diff, ${shown} .tf-cdiff .tf-empty`, 1]], awayGo: R },
    { name: "pr-overview", start: `${R}/prs`, go: PR, hash: PR, useful: [[`${shown} .tf-pr .tf-md, ${shown} .tf-pr .tf-cfail`, 1]], marks: { side: [[`${shown} .tf-pr .tf-side .tf-panel`, 2]], ready: [[`${shown} .tf-prready`, 1]] }, awayGo: `${R}/prs` },
    { name: "pr-conversation", start: PR, press: prTab(i.pr, "conversation"), hash: `${PR}/conversation`, useful: [[`${shown} .tf-convo article.tf-msg, ${shown} .tf-convo .tf-empty`, 1]], away: prOverview },
    { name: "pr-files", start: PR, press: prTab(i.pr, "diff"), hash: `${PR}/diff`, useful: [diff], away: prOverview },
    { name: "pr-commits", start: PR, press: prTab(i.pr, "commits"), hash: `${PR}/commits`, useful: [[`${shown} .tf-pr tr, ${shown} .tf-pr .tf-row`, 1]], away: prOverview },
    { name: "pr-files-large", start: `#/pr/${enc(i.prLarge)}`, press: prTab(i.prLarge, "diff"), hash: `#/pr/${enc(i.prLarge)}/diff`, useful: [[`${shown} .tf-diff`, 1]], away: `${shown} .tf-tabs a[href="#/pr/${enc(i.prLarge)}"]` },
    { name: "run-log", start: RUN, press: `${shown} .tf-tabs a[href="${RUN}/log"]`, hash: `${RUN}/log`, useful: [[`${shown} .tf-logv .tf-ll, ${shown} .tf-runbody p.tf-dim, ${shown} .tf-bv p.tf-dim`, 1, false, "^Reading"]], away: `${shown} .tf-tabs a[href="${RUN}"]` },
    { name: "run-tests", start: RUN, press: `${shown} .tf-tabs a[href="${RUN}/tests"]`, hash: `${RUN}/tests`, useful: [[`${shown} .tf-trow, ${shown} .tf-bv .tf-empty, ${shown} .tf-bv p.tf-dim`, 1, false, "^Reading"]], away: `${shown} .tf-tabs a[href="${RUN}"]` },
    { name: "run-artifacts", start: RUN, press: `${shown} .tf-tabs a[href="${RUN}/artifacts"]`, hash: `${RUN}/artifacts`, useful: [[`${shown} .tf-atree, ${shown} .tf-bv p.tf-dim`, 1, false, "^Reading"]], away: `${shown} .tf-tabs a[href="${RUN}"]` },
  ].map((p) => ({ ...p, inner: true }));
}
let extremeItems = null;
const placesAt = (rate) => (set === "orchestra" ? ORCHESTRA : set === "extremes" ? extremes.places(extremeItems, shown) : set === "inner" ? [...innerPlaces(items[String(rate)] ?? items["1"]), ...(withBig ? bigFolders.places(rate, shown) : []), ...(withCompares ? bigCompare.places(rate, shown) : [])] : PLACES);
/** Whether the nav is drawn: a full page (a ticket, a run) keeps it in the document but shows none. */
const NAV_SHOWN = `[...document.querySelectorAll(".tf-nav a")].some((a) => a.getBoundingClientRect().width > 0)`;
/** Every section the nav and the cog reach, for the `late` round's tour. */
const SECTIONS = ["tickets", "inbox", "code", "builds", "docs", "monitors", "assets", "time", "settings"];
/** Every source ends a run that changed something, as the backend tells the window (`sync:state`). */
const SYNCED = `(async () => { const all = await window.__TAURI_INTERNALS__.invoke("sync_status", {}); for (const s of all) window.__fake.emit("sync:state", { ...s, running: false, run_id: (s.run_id ?? 0) + 100000 + Math.floor(Math.random() * 1000), last_outcome: "ok", last_changed: true, last_finished_at: new Date().toISOString() }); return all.length; })()`;
/** `--only`: a place by its name or the start of it; a name ending in `$` is that place alone. */
const picked = (p) => !only || only.some((w) => (w.endsWith("$") ? p.name === w.slice(0, -1) : p.name === w || p.name.startsWith(w)));

// The big folders are made only for a run that presses one.
if (withBig && placesAt(1).filter(picked).some((p) => /^(forge-)?folder-/.test(p.name))) {
  const port = Number(new URL(app.replace(/#.*$/, "")).searchParams.get("fake-real"));
  const dir = resolve(dirname(out), "big-folders");
  try {
    console.log("big-folders: making the repositories, their source and the clone");
    await bigFolders.up({ port, dir });
  } catch (e) {
    console.log(String(e.message || e));
    await bigFolders.down();
    process.exit(1);
  }
}
// The big compares too, for a run that presses one.
if (withCompares && placesAt(1).filter(picked).some((p) => /^(forge-)?compare-\d/.test(p.name))) {
  const port = Number(new URL(app.replace(/#.*$/, "")).searchParams.get("fake-real"));
  const dir = resolve(dirname(out), "big-compare");
  try {
    console.log("big-compare: making the repositories, their branches, their source and the clone");
    await bigCompare.up({ port, dir });
  } catch (e) {
    console.log(String(e.message || e));
    await downAll();
    process.exit(1);
  }
}
// The extremes are seeded and synced for the run, and taken away after it.
if (set === "extremes") {
  const port = Number(new URL(app.replace(/#.*$/, "")).searchParams.get("fake-real"));
  try {
    if (!args.includes("--no-seed")) {
      await extremes.up({ port, seed: true, keep: args.includes("--keep-extremes"), wait: [] });
    }
    extremeItems = await extremes.items();
    if (!args.includes("--no-seed")) await extremes.up({ port, seed: false, keep: args.includes("--keep-extremes"), wait: Object.values(extremeItems).filter((v) => typeof v === "string" && v.includes(":")) });
  } catch (e) {
    console.log(String(e.message || e));
    await extremes.down();
    process.exit(1);
  }
}
// The show-every-ticket views (ux18), made on the backend for the run as `keys.mjs` makes them.
const windowViews = [];
if (set === "nav" && PLACES.filter(picked).some((p) => p.name.startsWith("tickets-all"))) {
  const port = new URL(app.replace(/#.*$/, "")).searchParams.get("fake-real");
  for (const [id, layout, all] of [["perf-every-ticket", "board", true], ["perf-every-ticket-list", "list", true], ["perf-every-ticket-off", "board", false]]) {
    const view = { id, name: id, group: "Mine", position: null, query: "", layout, columns: [], lanes: "none", card_fields: ["type", "signals", "comments", "assignee"], list_columns: ["key", "summary", "status", "priority", "signals", "assignee", "updated"], list_sort: null, show_all: all, saved_view: null };
    // Attached to knobas's own window (no `fake-real`), the page's own IPC saves it once the page is attached.
    if (port === null) windowViews.push(view);
    else await fetch(`http://127.0.0.1:${port}/invoke`, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ cmd: "save_ticket_view", args: { view } }) });
  }
}
// `--attach <port>`: a Chrome already listening (one on the WSL box through a tunnel, when the Mac's lock is taken).
const attachPort = opt("--attach");
const browser = attachPort ? { port: Number(attachPort), stop() {} } : await launch({ size });
const c = await attach(browser.port);
const js = (code, timeout = 60000) => c.js(code, { timeout });
await c.send("Page.enable");
await c.send("Runtime.enable");
await c.send("Page.addScriptToEvaluateOnNewDocument", { source: readFileSync(new URL("./open-probe.js", import.meta.url), "utf8") });
await c.send("Emulation.setFocusEmulationEnabled", { enabled: true });
await viewport(c, size);
for (const view of windowViews) await js(`window.__TAURI_INTERNALS__.invoke("save_ticket_view", ${JSON.stringify({ view })})`);
const cpu = (rate) => c.send("Emulation.setCPUThrottlingRate", { rate });
const tr = tracer(c);
/** What a traced open records: the main thread's tasks as DevTools shows them, and every GC, V8's and Blink's. */
const TRACE = ["devtools.timeline", "disabled-by-default-devtools.timeline", "disabled-by-default-devtools.timeline.frame", "toplevel", "v8.gc", "disabled-by-default-v8.gc", "cppgc", "blink.user_timing"];
if (traceCpu) TRACE.push("disabled-by-default-v8.cpu_profiler");
if (traceDir) await c.send("Performance.enable");

/** Until the shown page's DOM has been quiet `ms`, at most `limit`. */
async function quiet(ms = 1200, limit = 20000) {
  await js(`new Promise((res) => { let last = performance.now(); const o = new MutationObserver(() => { last = performance.now(); }); o.observe(document.body, { subtree: true, childList: true, attributes: true, characterData: true }); const t0 = performance.now(); const tick = () => { if (performance.now() - last >= ${ms} || performance.now() - t0 > ${limit}) { o.disconnect(); res(1); } else setTimeout(tick, 50); }; tick(); })`, limit + 5000);
}

/** A fresh app at `hash`, drawn and quiet; `params` after the app's own (a place's `params`). */
async function fresh(hash, soon = null, params = null) {
  const blank = c.once("Page.loadEventFired");
  await c.send("Page.navigate", { url: "about:blank" });
  await blank;
  const loaded = c.once("Page.loadEventFired");
  await c.send("Page.navigate", { url: withParams(`${base}${hash}`, params) });
  await loaded;
  for (let i = 0; i < 300; i++) { if (await js("!!document.querySelector('.tf-nav')").catch(unlessStalled(false))) break; await sleep(50); }
  // `soon`: on as soon as what it names is drawn and `ms` more, not once the page has been quiet.
  if (soon !== null) {
    for (let i = 0; i < 400; i++) { if (await js(`!!document.querySelector(${JSON.stringify(soon.drawn)})`).catch(unlessStalled(false))) break; await sleep(25); }
    await sleep(soon.ms);
  } else await quiet(1500);
  await js("__open.wrap(), 1");
}

/** Where the first visible match of `selector` is, and its words. */
async function find(selector) {
  const at = await js(`(() => { const e = [...document.querySelectorAll(${JSON.stringify(selector)})].find((e) => { const r = e.getBoundingClientRect(); return r.width > 0 && r.height > 0; }); if (!e) return null; e.scrollIntoView({ block: "nearest" }); const r = e.getBoundingClientRect(); return { x: r.left + Math.min(r.width / 2, 40), y: r.top + r.height / 2, text: (e.textContent || "").trim() }; })()`);
  if (!at) throw new Error(`nothing to press: ${selector}`);
  return at;
}

/** A real mouse press on the first visible match of `selector` (or at `at`). */
async function press(selector, at = null) {
  at ??= await find(selector);
  await c.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: at.x, y: at.y });
  await c.send("Input.dispatchMouseEvent", { type: "mousePressed", x: at.x, y: at.y, button: "left", clickCount: 1 });
  await c.send("Input.dispatchMouseEvent", { type: "mouseReleased", x: at.x, y: at.y, button: "left", clickCount: 1 });
}

/** A key press, with `modifiers` as the protocol counts them (4: ⌘). */
async function key({ key, code, modifiers = 0, windowsVirtualKeyCode = 0 }) {
  await c.send("Input.dispatchKeyEvent", { type: "rawKeyDown", key, code, modifiers, windowsVirtualKeyCode });
  await c.send("Input.dispatchKeyEvent", { type: "keyUp", key, code, modifiers, windowsVirtualKeyCode });
}
const ESCAPE = { key: "Escape", code: "Escape", windowsVirtualKeyCode: 27 };

/**
 * One open, measured. With `--trace <dir>`, the heap as it stood before the press goes in the result (`heap`), and a
 * place among `--trace-places` (every place when that is left out) runs the round under a Chrome trace with the GC
 * events (#2775), written to `<dir>/<size>-<rate>x-<place>-<round>.json`, with `open:press`, `open:useful` and
 * `open:drawn` marks at the probe's times, for `trace-open.mjs` or DevTools.
 */
async function measure(place, round = null, rate = null) {
  if (!traceDir || round === null) return await open(place);
  const metrics = Object.fromEntries((await c.send("Performance.getMetrics")).metrics.map((m) => [m.name, m.value]));
  // What the window keeps between starts (`localStorage`): a run of many places leaves more of it than one place's.
  const stored = await js(`Object.keys(localStorage).map((k) => [k, (localStorage.getItem(k) ?? "").length])`).catch(() => []);
  const heap = { usedMB: Math.round(metrics.JSHeapUsedSize / 1e5) / 10, totalMB: Math.round(metrics.JSHeapTotalSize / 1e5) / 10, documents: metrics.Documents, nodes: metrics.Nodes, listeners: metrics.JSEventListeners, stored: Object.fromEntries(stored) };
  if (tracePlaces && !tracePlaces.includes(place.name)) return { ...(await open(place)), heap };
  await tr.start(TRACE);
  let r;
  try {
    r = await open(place);
    // The probe's times as user-timing marks, so the trace shows where the open began, was useful and was drawn.
    await js(`(() => { const r = ${JSON.stringify({ press: r.pressAt, useful: r.usefulMs, drawn: r.drawnMs })}; if (r.press === null) return 0; performance.mark("open:press", { startTime: r.press }); for (const k of ["useful", "drawn"]) if (r[k] !== null) performance.mark("open:" + k, { startTime: r.press + r[k] }); return 1; })()`);
  } finally {
    const events = await tr.stop();
    writeFileSync(join(traceDir, `${size.name}-${rate}x-${place.name}-${round}.json`), JSON.stringify({ traceEvents: events }));
  }
  return { ...r, heap };
}

async function open(place) {
  // A folder a round came back to still open is folded first, so the press opens it.
  if (place.undo && (await js(`!!document.querySelector(${JSON.stringify(place.undo)})`))) { await press(place.undo); await quiet(800); }
  // A place that opens what its row names (`titled`) is useful once that name is drawn, not an earlier one.
  const at = place.key || place.go ? null : await find(place.press);
  const titled = place.titled ? at.text : null;
  const maxMs = place.inner ? 30000 : 12000;
  await js(`__open.arm(${JSON.stringify({ useful: place.useful, min: place.min, hash: place.hash, anyKey: !!place.key, anywhere: !!place.anywhere, titled, marks: place.marks ?? {}, joins: place.joins ?? null, fresh: place.fresh ?? false, maxMs })})`);
  if (place.go) await js(`__open.go(${JSON.stringify(place.go)})`);
  else if (place.key) {
    await key(place.key);
    if (place.text) await c.send("Input.insertText", { text: place.text });
  } else await press(place.press, at);
  const r = await js("__open.result()", maxMs + 15000);
  return standin ? { ...r, ...(await sentToStandin(r, maxMs)) } : r;
}

/**
 * `--standin <url>` (the Orchestra places): how many requests the source sent the stand-in (`standin-hold.mjs`) between
 * the press and the useful frame, and between the press and settled, on the machine's clock both share; for a place
 * never useful, between the press and the end of the probe's wait (`maxMs`).
 */
async function sentToStandin(r, maxMs) {
  if (r.pressAt === null) return { sentBeforeUseful: null, sentBeforeSettled: null };
  // The page's clock against the machine's as it stands now, not at the page's load: `performance.now()` is monotonic
  // and the wall clock is not, so `timeOrigin` drifts from `Date.now()` over a page's minutes.
  const origin = await js("Date.now() - performance.now()");
  const { requests } = await fetch(`${standin}/__standin/requests`).then((res) => res.json());
  const press = origin + r.pressAt;
  const within = (ms) => requests.filter((q) => q.at >= press && q.at <= press + ms).length;
  return { sentBeforeUseful: r.usefulMs === null ? null : within(r.usefulMs), sentBeforeSettled: within(r.usefulMs === null ? maxMs : r.settledMs) };
}

/** The page at `hash`, as a link inside it would set it, drawn and quiet. */
async function goTo(hash) {
  await js(`location.hash = ${JSON.stringify(hash)}, 1`);
  await quiet(1200);
}

/** Leaves an inner place for its return: a press, an address, or `Escape` out of the field a key went to. */
async function leaveInner(place) {
  if (place.away) await leave(place.away);
  else if (place.awayKey) { await leave("Escape"); await js("document.activeElement?.blur?.(), 1"); await quiet(600); }
  else await goTo(place.awayGo ?? place.start);
}

/** Leaves a place the way a reader would: `Escape`, a key (the Orchestra J place's K), or a press. */
async function leave(how) {
  if (how === "Escape") await key(ESCAPE);
  else if (typeof how === "object") await key(how);
  else await press(how);
  await quiet(1200);
}

const results = { app, at: new Date().toISOString(), size: size.name, throttles, places: [] };
const save = () => writeFileSync(out, JSON.stringify(results, null, 1));
const say = (r) => `useful ${r.usefulMs ?? "never"} ms, drawn ${r.drawnMs ?? "never"} ms, settled ${r.settledMs} ms, first frame ${r.firstFrameMs} ms, moved ${r.moved}${r.gone ? `, gone ${r.gone}` : ""}${r.joined ? `, joined ${r.joined}` : ""}, ${r.ipc.length} calls (${r.ipcBeforeUseful} before useful)${r.sentBeforeSettled === undefined ? "" : r.sentBeforeUseful === null ? `, ${r.sentBeforeSettled} requests to the source while it waited` : `, ${r.sentBeforeUseful} requests to the source before useful (${r.sentBeforeSettled} before settled)`}${r.longestTaskMs ? `, longest task ${r.longestTaskMs} ms` : ""}${Object.keys(r.marks ?? {}).length ? `, ${Object.entries(r.marks).map(([k, v]) => `${k} ${v ?? "never"}`).join(", ")}` : ""}${r.heap ? `, heap ${r.heap.usedMB} of ${r.heap.totalMB} MB, ${r.heap.documents} documents` : ""}`;

for (const rate of throttles) {
  for (const place of placesAt(rate).filter(picked)) {
    // One place under the watchdog (cdp.mjs): a call that never answers is tried once more on a fresh page, then the
    // place is failed-to-run and the probe goes on with the next.
    let entry;
    const ran = await runCase(c, { name: place.name, throttle: rate }, async () => {
      entry = { name: place.name, throttle: rate };
      if (place.inner) {
        try {
          await innerRounds(place, rate, entry);
        } catch (e) {
          if (isStalled(e)) throw e;
          entry.error = String(e.message || e);
          console.log(`${rate}x ${place.name}: ERROR ${entry.error}`);
        }
        return;
      }
      try {
        await cpu(1);
        if (place.view) await pickValuesView(new URL(base).searchParams.get("fake-real"), place.view);
        await fresh(place.start, place.soon ?? null, place.params ?? null);
        if (place.setup) { await press(place.setup); await quiet(1200); }
        if (place.before) { await press(place.before); await quiet(1200); }
        // `soon`: pressed as soon as the page is drawn, its start-up reads still out, not after a person's look.
        if (!place.soon) {
          await sleep(firstAfter);
          await quiet(600);
        }
        await cpu(rate);
        const has = (round) => rounds.includes(round) && (!place.rounds || place.rounds.includes(round));
        if (has("first") && !place.returnsOnly) {
          entry.first = await measure(place, "first", rate);
          console.log(`${rate}x ${place.name} first: ${say(entry.first)}`);
          await quiet(1000);
        }
        if (has("return")) {
          if (!rounds.includes("first") && !place.returnsOnly) { await measure(place); await quiet(1000); }
          if (place.backGo) await goTo(place.backGo);
          else if (place.back) await leave(place.back);
          else await leave(nav(place.away));
          if (place.setup) await leave(place.setup);
          entry.return = await measure(place, "return", rate);
          console.log(`${rate}x ${place.name} return: ${say(entry.return)}`);
          await quiet(1000);
        }
        for (const round of ["late", "synced"]) {
          if (!has(round)) continue;
          // Away: every other section in turn (`late`), or one (`synced`) and every source's run ending with news.
          const own = place.parent ?? place.hash.slice(2);
          const tour = round === "late" ? SECTIONS.filter((s) => s !== own) : [place.away ?? (own === "time" ? "docs" : "time")];
          // A full page (a ticket, a pull request, a run) has no nav: back out of it first.
          for (let i = 0; i < 3 && !(await js(NAV_SHOWN)); i++) await leave("Escape");
          if (place.key) { await leave("Escape"); }
          for (const section of tour) { await press(section === "settings" ? GEAR : nav(section)); await quiet(900); }
          if (round === "synced") { await js(SYNCED); await quiet(1500); }
          if (place.parent) {
            await press(nav(place.parent));
            await quiet(1200);
            // From another section the entry comes back to where the section was left, which is this place's own page
            // (2026-11-13); a second press, once the press's hold has let go, is the section's page the row is on.
            if ((await js("location.hash")).startsWith(place.hash)) {
              await sleep(2100);
              await press(nav(place.parent));
              await quiet(1200);
            }
          }
          else if (!place.away && place.back) { /* a place pressed from anywhere */ }
          if (place.setup) { await press(place.setup); await quiet(1200); }
          entry[round] = await measure(place, round, rate);
          console.log(`${rate}x ${place.name} ${round}: ${say(entry[round])}`);
          await quiet(1000);
        }
      } catch (e) {
        if (isStalled(e)) throw e;
        entry.error = String(e.message || e);
        console.log(`${rate}x ${place.name}: ERROR ${entry.error}`);
      }
    
    });
    if (ran.failedToRun) { entry = { name: place.name, throttle: rate, failedToRun: ran.failedToRun }; console.log(failedLine(entry)); }
    results.places.push(entry);
    save();
  }
}
/** An inner place's rounds: first after start, return, return after every section, return after every source's run. */
async function innerRounds(place, rate, entry) {
  await cpu(1);
  await fresh(place.start, place.soon ?? null);
  if (!place.soon) {
    await sleep(firstAfter);
    await quiet(600);
  }
  await cpu(rate);
  if (rounds.includes("first")) {
    entry.first = await measure(place, "first", rate);
    console.log(`${rate}x ${place.name} first: ${say(entry.first)}`);
    await quiet(1000);
  }
  if (rounds.includes("return")) {
    if (!rounds.includes("first")) { await measure(place); await quiet(1000); }
    await leaveInner(place);
    entry.return = await measure(place, "return", rate);
    console.log(`${rate}x ${place.name} return: ${say(entry.return)}`);
    await quiet(1000);
  }
  for (const round of ["late", "synced"]) {
    if (!rounds.includes(round)) continue;
    if (place.awayKey) await leaveInner(place);
    for (let i = 0; i < 3 && !(await js(NAV_SHOWN)); i++) await leave("Escape");
    if (!(await js(NAV_SHOWN))) await goTo("#/time");
    const tour = round === "late" ? SECTIONS : ["time"];
    for (const section of tour) { await press(section === "settings" ? GEAR : nav(section)); await quiet(900); }
    if (round === "synced") { await js(SYNCED); await quiet(1500); }
    await goTo(place.start);
    entry[round] = await measure(place, round, rate);
    console.log(`${rate}x ${place.name} ${round}: ${say(entry[round])}`);
    await quiet(1000);
  }
}

await cpu(1).catch(() => {});
save();
console.log("wrote", out);
await downAll();

let failed = 0;
if (check) {
  // The Orchestra set is judged whole: each of its places has a line at every throttle, so one without fails.
  const judged = judge(results.places, JSON.parse(readFileSync(check, "utf8"))[lines] ?? {}, { lined: set === "orchestra" });
  for (const l of judged.lines) console.log(l);
  failed = judged.failed;
  const owed = judged.lines.filter((l) => l.startsWith("OWED ")).length;
  console.log(failed ? `open budget: ${failed} over` : `open budget: every open within its line${owed ? `, but ${owed} listed as owed` : ""}`);
}
c.close();
browser.stop();
process.exit(failed ? 1 : 0);
