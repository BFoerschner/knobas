// The frame probes of the smoothness work (PR #2479, 2026-11-11), over the DevTools protocol: how the app's lists
// scroll, how fast a filter key paints and how long a page switch blocks, with the page's main thread slowed to stand
// in for a slower laptop. testenv/perf/README.md says how to run it and what each number means.
//
//   node testenv/perf/run.mjs --app <url> --out <file.json> [--throttle 1,4,6] [--kinds scroll,wheel,type,nav]
//                             [--only a,b] [--attach <debug port> [--match <url prefix>]] [--label <text>]
//
// --app      the page to open, a built app with `?fake-ipc&fake-real=<port>` (a real database through
//            examples/headless_ipc.rs) or `?fake-ipc&fake-scale` (the fixture at scale)
// --attach   join a browser already on that debug port (Edge, or knobas's own WebView2 on Windows) instead of starting
//            a headless Chrome; --match picks its page by URL prefix, and --app is then optional
// --throttle Emulation.setCPUThrottlingRate, one pass per rate: it slows the page's main thread only, not the
//            compositor, raster or the GPU
// --pace     cold: no sidebar's drag mark kept from an earlier drag (`side-pace.ts`), what a first drag pays; warm:
//            the marks kept. The drag cases only
// --guard    a command run before every scenario (its words split on spaces); a non-zero exit stops the run. On a
//            person's own machine: "are they away", so nothing drives the screen under them
//
// scroll  a script-driven scroll at 3,000 px/s for 4 s under a trace: rAF rate, frame work, how many elements each
//         style pass computed, the main thread's time by kind, its longest task
// wheel   a wheel scroll the browser synthesizes (Input.synthesizeScrollGesture, 3,000 px/s for up to 3 s): which
//         thread scrolled, the pictures in which the list moved (frames.mjs), the longest main-thread frame
// type    a filter typed one synthetic input event a key, 120 ms apart: ms from each key to the frame that draws it
// nav     each page switch twice (first visit, then return): ms to the first frame and the longest frame after it
// drag    a sidebar's edge (`TfSideEdge`) held and dragged with real mouse events, one every 4.2 ms as a 239 Hz pointer
//         sends them, out and back for 2.4 s, then let go, under a trace: rAF rate, frame work, the longest task (the
//         let-go's settle among them), elements a style pass, and `followed`, the share of the drag's frames in which
//         the grid's width moved (a drag that keeps up moves it every frame the pointer moved)
import { execFileSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
import { attach, failedLine, isStalled, launch, runCase, sizeFrom, viewport, sleep, tracer, withParams } from "./cdp.mjs";
import { analyse, layerSummary, longestTasks, mainThreadBreakdown, pixelWork, stylePasses } from "./frames.mjs";

const args = process.argv.slice(2);
/** `--size WxH@scale`: the page's CSS pixels and device scale (cdp.mjs; 1440x868@1 by default). */
const size = sizeFrom(args);
const opt = (name, fallback = null) => { const i = args.indexOf(name); return i >= 0 ? args[i + 1] : fallback; };
const app = opt("--app");
const out = opt("--out") ?? "perf.json";
const label = opt("--label") ?? "run";
const throttles = (opt("--throttle") ?? "1").split(",").map(Number);
const kinds = (opt("--kinds") ?? "scroll,wheel,type,nav").split(",");
const only = opt("--only")?.split(",") ?? null;
const attachPort = opt("--attach");
const match = opt("--match");
const guardCmd = opt("--guard")?.split(" ") ?? null;
/** Stops the run (exit 4) when the guard says no. */
function guard() {
  if (!guardCmd) return;
  try { execFileSync(guardCmd[0], guardCmd.slice(1), { stdio: "pipe" }); }
  catch (e) { console.log(`guard said stop: ${String(e.stdout ?? e.message).trim()}`); save(); process.exit(4); }
}
setTimeout(() => { console.log("watchdog: gave up"); process.exit(3); }, Number(opt("--max-minutes", "60")) * 60000).unref();

const browser = attachPort ? null : await launch({ size });
const c = await attach(attachPort ? Number(attachPort) : browser.port, (t) => t.type === "page" && (!match || t.url.startsWith(match)));
const js = (code, timeout = 180000) => c.js(code, { timeout });
await c.send("Page.enable");
await c.send("Runtime.enable");
const probe = readFileSync(new URL("./probe.js", import.meta.url), "utf8");
await c.send("Page.addScriptToEvaluateOnNewDocument", { source: probe });
await c.send("Emulation.setFocusEmulationEnabled", { enabled: true });
// The page at `--size` (1440 x 868 CSS pixels at scale 1, the size both reports measured), when this run started the
// browser; an attached browser keeps its own unless `--size` is given (a headless Chrome on another machine).
if (browser || args.includes("--size")) await viewport(c, size);
const cpu = (rate) => c.send("Emulation.setCPUThrottlingRate", { rate });

/** A fresh document at `url` (or the attached page reloaded), waited on until the nav has drawn. */
async function fresh(url) {
  // Through about:blank: a browser already on `url` would take it as a move within the page, with no load.
  if (url) { const blank = c.once("Page.loadEventFired"); await c.send("Page.navigate", { url: "about:blank" }); await blank; }
  const loaded = c.once("Page.loadEventFired");
  if (url) await c.send("Page.navigate", { url });
  else await c.send("Page.reload", { ignoreCache: false });
  await loaded;
  for (let i = 0; i < 300; i++) { if (await js("!!document.querySelector('.tf-nav')").catch(() => false)) break; await sleep(100); }
  await sleep(1500);
  if (!(await js("!!window.__fr"))) throw new Error("the page has no probe");
  await js(HELPERS);
}

const HELPERS = `
window.__s = {
  vis: (sel) => [...document.querySelectorAll(sel)].filter((e) => __fr.visible(e)),
  byText: (re, sel = "button, a, [role=tab]") => __s.vis(sel).filter((e) => re.test((e.innerText || "").trim())),
  async click(re, sel) { const e = __s.byText(re, sel)[0]; if (!e) return false; e.click(); await __fr.sleep(60); return true; },
  async until(fn, ms = 8000) { const t = performance.now(); while (performance.now() - t < ms) { try { if (await fn()) return true; } catch {} await __fr.sleep(50); } return false; },
  async go(hash, settle = 1500) { if (location.hash !== hash) location.hash = hash; await __fr.sleep(settle); },
  async board() { await __s.go("#/tickets"); await __s.until(() => __s.byText(/^Board$/).length > 0, 20000); await __s.click(/^Board$/); await __s.until(() => __s.vis(".tf-cols").length > 0, 20000); await __fr.sleep(900); },
  async list() { await __s.go("#/tickets"); await __s.until(() => __s.byText(/^List$/).length > 0, 20000); await __s.click(/^List$/); await __s.until(() => __s.byText(/^Show \\d+ more$/).length > 0, 20000); await __fr.sleep(900); },
  async expand() { for (let i = 0; i < 4; i++) { for (const b of __s.byText(/^Show \\d+ of \\d+ more/)) { b.click(); await __fr.sleep(700); } } },
  box(sel, sideways = false) { const e = sel ? __fr.pick(sel) : __fr.scrollers()[0]?.el; if (!e) return null; const r = e.getBoundingClientRect(); return { range: sideways ? e.scrollWidth - e.clientWidth : e.scrollHeight - e.clientHeight, x: Math.round(r.left), y: Math.round(r.top), w: Math.round(r.width), h: Math.round(r.height), background: getComputedStyle(e).backgroundColor, nodes: document.getElementsByTagName("*").length }; },
  mark(sel) { document.querySelectorAll("[data-perf-target]").forEach((e) => e.removeAttribute("data-perf-target")); const e = sel ? __fr.pick(sel) : __fr.scrollers()[0]?.el; if (!e) return null; e.setAttribute("data-perf-target", ""); return "[data-perf-target]"; },
};
1`;

/** The fixture's transfer of 527 trace entries, 130 passes of a loop, as `LONG` in `fake/views/adapter-page.ts`. */
const LONG_TRANSFER = "#/wasm-fixture.survey-desk/yard/transfer/rail-89806245";
/** Its *Variables* in the view `view` (`null`: the one the fixture fixes), once `drawn` is there, with the switch `on` pressed; answers the box `scrolls`. */
const variables = (view, scrolls, drawn, on = null) => `
  await __s.go("${LONG_TRANSFER}?tab=variables", 2500);
  ${view === null ? "" : `if (!(await __s.until(() => __s.vis(".tf-vbs-bar .tf-seg button").length === 3, 20000))) throw new Error("no switch of views"); await __s.click(/^${view}$/, ".tf-vbs-bar .tf-seg button");`}
  if (!(await __s.until(() => __s.vis(".tf-kept:not([hidden]) ${drawn}").length > 0, 20000))) throw new Error("the values never drew");
  ${on === null ? "" : `if (!(await __s.click(/^${on}$/, ".tf-vbs button"))) throw new Error("no switch ${on}");`}
  await __fr.sleep(1500);
  return ".tf-kept:not([hidden]) ${scrolls}";`;

// The lists of both reports, on the scale database's data (a fixture run finds the same pages by their routes).
const SCROLL = [
  { name: "tickets-board", setup: `await __s.board(); await __s.expand(); return ".tf-cols";` },
  // An adapter page's table of 3,000 transfers (spec #2719, #2755): the fixture's yard at `?fake-page=3000`, read again
  // every 2 s while it is scrolled, so a read lands during the scroll (ADR-0067: nothing moves under the reader). The
  // fixture's only: the saved database's yard holds the last half hour's hundred or so.
  { name: "adapter-table", fixture: true, setup: `await window.__TAURI_INTERNALS__.invoke("set_page_pace", { id: "yard", pace: "2s" }); await __s.go("#/wasm-fixture.survey-desk/yard", 2500); await __s.until(() => __s.vis(".tf-vt-body [role=row]").length > 10, 20000); await __fr.sleep(2500); return ".tf-kept:not([hidden]) .tf-pv .tf-bmain";` },
  // A transfer's page (spec #2784, #2806): the yard's failed transfer opened on *Trace*, its head with the steps bar over a
  // timeline of 500 entries (`?fake-page-trace=500`, a timeline's most), read again every 2 s at the address's own pace
  // while it is scrolled. The fixture's only, as the yard's table: the fixture's own traces hold a handful of entries.
  { name: "adapter-trace", fixture: true, setup: `await __s.go("#/wasm-fixture.survey-desk/yard?state=failed", 2500); await __s.until(() => __s.vis(".tf-vt-body [role=row]").length > 0, 20000); const key = __s.vis(".tf-vt-body [role=row]")[0].dataset.key; await __s.go("#/wasm-fixture.survey-desk/yard/transfer/" + key + "?tab=trace", 2500); if (!(await __s.until(() => __s.vis(".tf-tl-e").length >= 500, 20000))) throw new Error("the long trace never drew"); await __fr.sleep(1500); return ".tf-kept:not([hidden]) .tf-pv .tf-bmain";` },
  // A transfer's *Messages* tab with a message open (spec #2838, #2853): the yard's first transfer with its invoice picked,
  // 2,000 lines of goods after its attachment (`?fake-page-message=2000`, which `frame-budget.sh` adds), drawn in the XML
  // view beside the list of its messages, its source's lines scrolled (the XML view's own box) while the address reads
  // again at its own pace. The viewer is the Code page's (`code-xml`, #2887). The fixture's only: the
  // fixture's own invoice is 710 bytes.
  { name: "adapter-messages", fixture: true, setup: `await __s.go("#/wasm-fixture.survey-desk/yard", 2500); await __s.until(() => __s.vis(".tf-vt-body [role=row]").length > 0, 20000); const key = __s.vis(".tf-vt-body [role=row]")[0].dataset.key; await __s.go("#/wasm-fixture.survey-desk/yard/transfer/" + key + "?message=" + key + "-m3&tab=messages", 2500); if (!(await __s.until(() => __s.vis(".tf-loose[data-shows=xml] .tf-lscroll").length > 0 && __fr.pick(".tf-kept:not([hidden]) .tf-loose .tf-lscroll").scrollHeight > 20000, 20000))) throw new Error("the long invoice never drew"); await __fr.sleep(1500); return ".tf-kept:not([hidden]) .tf-loose .tf-lscroll";` },
  // The same invoice as a repository's file, in the Code page's XML view: held to no line of its own, to tell the viewer's
  // cost from the page's around it.
  { name: "code-xml", fixture: true, setup: `await __s.go("#/repo/mock%3Atidewater%2Fpayout-service/files/messages/invoiceOut.xml", 2500); if (!(await __s.until(() => __s.vis(".tf-fileview .tf-lscroll").length > 0 && __fr.pick(".tf-kept:not([hidden]) .tf-fileview .tf-lscroll").scrollHeight > 20000, 20000))) throw new Error("the long invoice never drew"); await __fr.sleep(1500); return ".tf-kept:not([hidden]) .tf-fileview .tf-lscroll";` },
  // The *Variables* of the yard's transfer of 527 entries over 130 passes (spec #2857, #2868), a *values by step* block at
  // its 500 entries: the grid scrolled sideways over its 125 pass columns, the side of *At a step*, and the page under
  // *Changes*, every step open since it opens folded, and *Step by step*. The fixture fixes *Step by step*, so the other three load the app with `?fake-page-views`.
  { name: "adapter-values-grid", fixture: true, sideways: true, params: "fake-page-views", setup: variables("Grid", ".tf-vbs-wrap", ".tf-vbs-grid") },
  { name: "adapter-values-at-step", fixture: true, params: "fake-page-views", setup: variables("At a step", ".tf-vbs-side", ".tf-vbs-tbl") },
  { name: "adapter-values-changes", fixture: true, params: "fake-page-views", setup: variables("Changes", ".tf-pv .tf-bmain", ".tf-chg-row", "Every step open") },
  { name: "adapter-values-steps", fixture: true, setup: variables(null, ".tf-pv .tf-bmain", ".tf-sbs-row") },
  // The yard's table with three rows picked and the bulk bar over its header (#2799, #2800), scrolled as `adapter-table`
  // with its reads every 2 s: a picking table keeps its header sticky, and new rows wait while anything is picked. Each box
  // is ticked as a mouse ticks it, a `pointerdown` before the click: a click alone leaves the hand unknown
  // (`input-modality.ts`), so when the scroll takes the ticked row out of the window and the list holds its focus, the
  // keyboard's focus ring came and went on `<html>`, three passes over about 1,700 elements that no mouse press makes.
  { name: "adapter-picked", fixture: true, setup: `await window.__TAURI_INTERNALS__.invoke("set_page_pace", { id: "yard", pace: "2s" }); await __s.go("#/wasm-fixture.survey-desk/yard", 2500); await __s.until(() => __s.vis(".tf-vt-body [role=row]").length > 10, 20000); await __fr.sleep(1000); for (const box of __s.vis(".tf-vt-body [role=row] input[type=checkbox]").slice(0, 3)) { box.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true })); box.click(); await __fr.sleep(100); } if (!(await __s.until(() => __s.vis("[role=toolbar][aria-label='Picked rows']").length > 0, 5000))) throw new Error("no bulk bar"); await __fr.sleep(1500); return ".tf-kept:not([hidden]) .tf-pv .tf-bmain";` },
  // The board in lanes by assignee, four presses of *Show N more lanes* in, scrolled down the lanes (the list-scroll
  // pass, 2026-11-17).
  { name: "tickets-laned", setup: `await __s.board(); const pick = __s.vis("select[aria-label='Lanes']")[0]; pick.value = "assignee"; pick.dispatchEvent(new Event("change", { bubbles: true })); await __s.until(() => __s.vis(".tf-lane").length > 1, 20000); for (let i = 0; i < 4; i++) { if (!(await __s.click(/^Show \\d+ more lanes?$/))) break; await __fr.sleep(900); } await __fr.sleep(800); return ".tf-board-wrap";` },
  { name: "tickets-list", setup: `await __s.list(); await __s.click(/^Show \\d+ more$/); await __s.until(() => __fr.pick(".tf-board-wrap").scrollHeight > 200000, 30000); await __fr.sleep(800); return ".tf-board-wrap";` },
  { name: "inbox", setup: `await __s.go("#/inbox"); return null;` },
  { name: "code-prs", setup: `await __s.go("#/code/prs", 2500); return null;` },
  // Code's repositories (the code-list-columns pass, 2026-11-20): a table of set columns, every repository of the source.
  { name: "code-repos", setup: `await __s.go("#/code/repos", 2500); return null;` },
  { name: "docs-space", setup: `await __s.go("#/docs/space/SCLENG", 2500); return ".tf-rd-main";` },
  { name: "docs-page", setup: `await __s.go("#/page/live-confluence%3A362334", 3000); return ".tf-rd-main";` },
  { name: "builds-main", setup: `await __s.go("#/builds", 2000); return ".tf-bmain";` },
  { name: "builds-pipeline-list", setup: `await __s.go("#/builds", 2000); return ".tf-pl-list";` },
  { name: "pipeline-history", setup: `await __s.go("#/builds/live-teamcity%3AbuildType%3AScale_Platform_Terraform_Build", 2500); return ".tf-bmain";` },
  { name: "monitors", setup: `await __s.go("#/monitors", 2000); return null;` },
  // A column of the asset tree with hundreds of rows (2026-11-19, Assets back in the nav; the perf estate's first VM holds
  // 300 containers, imported by `perf-estate.mjs`), scrolled as any list; skipped where the estate has no such column.
  { name: "assets-column", setup: `await __s.go("#/asset/asset%3Aperf-hv01-vm001", 2500); return 'ol.col[data-col="3"]';` },
];
// The extremes (the extremes pass, 2026-11-13; testenv/README.md, *The extremes*): the worst shapes a real team's
// data has, on a profile synced with them. The ids the products give (a Confluence page's, a TeamCity run's) come from
// `KNOBAS_EXTREMES_IDS` (JSON, as `open.mjs --set extremes` takes it); a scenario without its id is left out.
const XIDS = JSON.parse(process.env.KNOBAS_EXTREMES_IDS ?? "{}");
const xenc = encodeURIComponent;
const XPR = `#/pr/${xenc("live-gitea:knobas-extremes/everything#1")}`;
const XREPO = `#/repo/${xenc("live-gitea:knobas-extremes/everything")}`;
const XRUN = XIDS.run ? `#/build/${xenc("live-teamcity:buildType:Extremes_Everything")}/${xenc(XIDS.run)}` : null;
SCROLL.push(
  { name: "x-ticket", setup: `await __s.go(${JSON.stringify(`#/ticket/${xenc("live-jira:XTRM-1")}`)}, 3000); return ".tf-scroller.tf-work";` },
  { name: "x-pr-conversation", setup: `await __s.go(${JSON.stringify(`${XPR}/conversation`)}, 4000); return "main.tf-main";` },
  { name: "x-pr-files", setup: `await __s.go(${JSON.stringify(`${XPR}/diff`)}, 6000); return "main.tf-main";` },
  { name: "x-repo-branches", setup: `await __s.go(${JSON.stringify(`${XREPO}/branches`)}, 4000); return "main.tf-main";` },
  { name: "x-repo-builds", setup: `await __s.go(${JSON.stringify(`${XREPO}/builds`)}, 4000); return ".tf-rbrail .tf-pl-list";` },
  { name: "x-repo-prs", setup: `await __s.go(${JSON.stringify(`${XREPO}/prs`)}, 4000); return "main.tf-main";` },
  ...(XIDS.page ? [{ name: "x-docs-page", setup: `await __s.go(${JSON.stringify(`#/page/${xenc(XIDS.page)}`)}, 4000); return ".tf-rd-main";` }] : []),
  ...(XIDS.hugePage ? [{ name: "x-docs-huge", setup: `await __s.go(${JSON.stringify(`#/page/${xenc(XIDS.hugePage)}`)}, 5000); return ".tf-rd-main";` }] : []),
  ...(XRUN ? [{ name: "x-run-artifacts", setup: `await __s.go(${JSON.stringify(`${XRUN}/artifacts`)}, 4000); return ".tf-bmain";` }] : []),
);
const FILTER = "main input[type=search], main input[type=text], main input:not([type])";
const TYPE = [
  { name: "tickets-board-filter", setup: `await __s.board(); return "input[placeholder='Filter tickets']";`, text: "payment" },
  { name: "tickets-board-expanded-filter", setup: `await __s.board(); await __s.expand(); return "input[placeholder='Filter tickets']";`, text: "payment" },
  { name: "tickets-list-filter", setup: `await __s.list(); return "input[placeholder='Filter tickets']";`, text: "payment" },
  { name: "code-filter", setup: `await __s.go("#/code/prs", 2000); return ${JSON.stringify(FILTER)};`, text: "retry" },
  { name: "monitors-filter", setup: `await __s.go("#/monitors", 2000); return ${JSON.stringify(FILTER)};`, text: "gitea" },
  // The asset tree's *Find an asset* (2026-11-19, Assets back in the nav).
  { name: "assets-filter", setup: `await __s.go("#/assets", 2500); return ".find input.q";`, text: "svc-01" },
  // A lane's *Settings* form of 40 fields (spec #2870, #2878), the fixture's only: `?fake-form=40` widens it with a bay a
  // field, each bay's crane moving on every two seconds and the tab read at that pace, so while *Bay 20* holds unsaved
  // input a watch read lands on every field, the one typed in included (*Now crane … on the source*). Typed for about
  // four seconds, so two reads or more land: `reads` counts them, and a run where none landed measured nothing. `landed`
  // says whether the last of them named the change under the edit.
  { name: "adapter-form", fixture: true, reads: "page_view", landed: `document.querySelectorAll(".tf-kept:not([hidden]) .tf-bform-now").length > 0`, setup: `await __s.go("#/wasm-fixture.survey-desk/yard?scope=reefer&tab=settings", 2500); if (!(await __s.until(() => __s.vis(".tf-bform-grid input, .tf-bform-grid textarea, .tf-bform-grid select").length >= 40, 20000))) throw new Error("no form of 40 fields"); const label = __s.vis(".tf-bform-grid label").find((l) => l.textContent.trim() === "Bay 20"); document.querySelectorAll("[data-perf-type]").forEach((e) => e.removeAttribute("data-perf-type")); document.getElementById(label.htmlFor).setAttribute("data-perf-type", ""); await __fr.sleep(1500); return "[data-perf-type]";`, text: "quay crane swapped for the night" },
];
const NAV = ["#/tickets", "#/inbox", "#/code", "#/builds", "#/docs", "#/monitors", "#/assets", "#/time", "#/page/live-confluence%3A362334", "#/docs/space/SCLENG", "#/builds/live-teamcity%3AbuildType%3AScale_Platform_Terraform_Build", "#/settings"];
// The sidebars of the busiest pages (the sidebar-resize pass, PR #2479): `side` is the edge's `data-side`.
const REPO = `#/repo/${xenc("live-gitea:scale-commerce/cart-service")}`;
const DRAG = [
  { name: "drag-code-tree", side: "repo-tree", setup: `await __s.go(${JSON.stringify(`${REPO}/files/${xenc("cmd/server/main.go")}`)}, 3000);` },
  { name: "drag-pr", side: "pr", setup: `await __s.go(${JSON.stringify(`#/pr/${xenc("live-gitea:scale-commerce/cart-service#124")}`)}, 3000);` },
  { name: "drag-docs-tree", side: "docs-tree", setup: `await __s.go("#/page/live-confluence%3A362334", 3000);` },
  { name: "drag-docs-outline", side: "docs-outline", setup: `await __s.go("#/page/live-confluence%3A362334", 3000);` },
  { name: "drag-builds", side: "builds", setup: `await __s.go("#/builds", 2500);` },
  { name: "drag-pipeline", side: "builds", setup: `await __s.go("#/builds/live-teamcity%3AbuildType%3AScale_Platform_Terraform_Build", 2500);` },
  { name: "drag-tickets", side: "tickets-views", setup: `await __s.list();` },
  { name: "drag-settings", side: "settings", setup: `await __s.go("#/settings", 1500);` },
  // The fixture only (`?fake-ipc`): the saved scale database's repositories hold one branch, so there Compare has
  // nothing to compare and these are skipped. A compare of thousands of files needs big-compare.mjs's stand-in.
  { name: "drag-fixture-compare", side: "compare", setup: `await __s.go("#/repo/mock%3Atidewater%2Fpayout-service/compare", 4000);` },
  { name: "drag-fixture-compare-files", side: "diff-files", setup: `await __s.go("#/repo/mock%3Atidewater%2Fpayout-service/compare", 4000);` },
];
const picked = (name) => !only || only.some((w) => name.includes(w));
/** The parameters the page was last loaded with, beside `--app`'s. */
let params = null;
/** Whether the app runs on a real database (`fake-real`): a scenario of the fixture's own (`fixture`) is left out. */
const onReal = /[?&]fake-real=/.test(app ?? "");

const results = { label, app, at: new Date().toISOString(), throttles, size: browser ? size.name : null, scroll: [], wheel: [], type: [], nav: [], drag: [] };
const save = () => writeFileSync(out, JSON.stringify(results, null, 1));
const r1 = (x) => Math.round(x * 10) / 10;

await fresh(app);
results.ua = await js("navigator.userAgent");
results.page = await js("({ w: innerWidth, h: innerHeight, dpr: devicePixelRatio, cores: navigator.hardwareConcurrency })");
const display = await js("__fr.displayMs(240)");
results.display = display;
const interval = display.p50 || 1000 / 60;
await js(`__fr.nominalMs = ${interval}; 1`);
console.log(`${label}: ${results.ua.replace(/^Mozilla\/5.0 /, "").slice(0, 80)} | page ${results.page.w}x${results.page.h} dpr ${results.page.dpr} | idle ${display.hz} Hz`);
const tr = tracer(c);
const TRACE = ["devtools.timeline", "disabled-by-default-devtools.timeline", "disabled-by-default-devtools.timeline.frame", "toplevel"];
/** The page's composited layers now, from the LayerTree domain, which is turned off again before anything is timed. */
async function layers() {
  let last = null;
  const off = c.on("LayerTree.layerTreeDidChange", (p) => { if (p.layers) last = p; });
  await c.send("LayerTree.enable");
  // The domain tells a tree only when it changes: a frame of the page's own, nudged by a class on the root.
  await js("document.documentElement.classList.toggle('perf-layers'), requestAnimationFrame(() => document.documentElement.classList.toggle('perf-layers')), 1");
  for (let i = 0; i < 30 && !last; i++) await sleep(100);
  off();
  const r = last;
  await c.send("LayerTree.disable");
  return r?.layers ? layerSummary(r.layers) : null;
}

for (const rate of throttles) {
  if (kinds.includes("scroll") || kinds.includes("wheel")) {
    for (const sc of SCROLL) {
      if (!picked(sc.name) || (sc.fixture && onReal)) continue;
      for (const kind of ["scroll", "wheel"]) {
        if (!kinds.includes(kind)) continue;
        // A list that scrolls sideways (`sideways`) is scrolled from script alone.
        if (kind === "wheel" && sc.sideways) continue;
        guard();
        // One case under the watchdog (cdp.mjs): tried once more on a fresh page when a call never answers.
        let entry;
        const ran = await runCase(c, { name: `${kind} ${sc.name}`, throttle: rate, prepare: () => fresh(withParams(app, sc.params)) }, async () => {
          entry = { name: sc.name, throttle: rate };
          try {
            await cpu(1);
            // A case with `params` loads the app with them, and the one after it without.
            await fresh((sc.params ?? null) === params ? null : withParams(app, sc.params));
            params = sc.params ?? null;
            const sel = await js(`(async () => __s.mark(await (async () => { ${sc.setup} })()))()`);
            const box = sel ? await js(`__s.box(${JSON.stringify(sel)}, ${!!sc.sideways})`) : null;
            if (!box || box.range < 40) { entry.skipped = "nothing to scroll"; console.log(`${rate}x ${kind} ${sc.name}: nothing to scroll`); return; }
            entry.box = box;
            await js(`__fr.pick(${JSON.stringify(sel)}).${sc.sideways ? "scrollLeft" : "scrollTop"} = 0; 1`);
            entry.layers = await layers();
            await cpu(rate);
            await sleep(600);
            await tr.start(TRACE);
            let page;
            if (kind === "scroll") page = await js(`__fr.autoScroll({ sel: ${JSON.stringify(sel)}, pxPerSec: 3000, seconds: 4, sideways: ${!!sc.sideways} })`);
            else {
              const secs = Math.max(1, Math.min(3, Math.round((box.range / 3000) * 10) / 10));
              const watching = js(`__fr.watch(${secs + 1.2}, ${JSON.stringify(sel)})`);
              await sleep(150);
              await c.send("Input.synthesizeScrollGesture", { x: box.x + Math.round(box.w / 2), y: box.y + Math.round(box.h / 2), yDistance: -Math.round(3000 * secs), speed: 3000, gestureSourceType: "mouse", preventFling: true });
              page = await watching;
            }
            const events = await tr.stop();
            await cpu(1);
            const shown = analyse(events, interval, { commitsOnly: kind === "scroll" });
            const span = shown.window;
            entry.raf = { fps: page.fps, droppedPct: page.droppedPct, work: page.frameWork, gap: page.gap, jsMsPerFrame: page.jsMsPerFrame, travelled: page.travelled, stepPx: page.stepPx };
            entry.style = stylePasses(events, span.fromUs, span.toUs);
            entry.main = mainThreadBreakdown(events, span.fromUs, span.toUs);
            entry.longest = longestTasks(events, span.fromUs, span.toUs);
            entry.pixels = pixelWork(events, span.fromUs, span.toUs, shown.presentedAll + shown.presentedPartial);
            entry.shown = { scrollThread: shown.scrollThread, movedFps: shown.movedFps, gapMs: shown.gapMs, gapsOver: shown.gapsOver, mainFrameMs: shown.stagesMs.SendBeginMainFrameToCommit };
            console.log(`${rate}x ${kind} ${sc.name}: rAF ${page.fps} fps, dropped ${page.droppedPct}%, work p50/p99/max ${page.frameWork.p50}/${page.frameWork.p99}/${page.frameWork.max} ms | style ${entry.style.n} passes, elements p50/max ${entry.style.elements.p50}/${entry.style.elements.max} | longest task ${entry.longest.maxMs} ms | ${shown.scrollThread} thread, moved ${shown.movedFps} fps, gap max ${shown.gapMs.max} ms | ${Object.entries(entry.main.pct).slice(0, 4).map(([k, v]) => `${k} ${v}%`).join(" ")} | a frame: paint ${entry.pixels.paintPerFrameMs}, raster ${entry.pixels.rasterPerFrameMs}, compositor ${entry.pixels.compositorPerFrameMs}, gpu ${entry.pixels.gpuMainPerFrameMs}, viz ${entry.pixels.vizPerFrameMs} ms | layers ${entry.layers?.drawing ?? "?"} drawing, ${entry.layers?.drawingMpx ?? "?"} Mpx`);
          } catch (e) { if (isStalled(e)) throw e; entry.error = String(e.message || e); console.log(`${rate}x ${kind} ${sc.name}: ERROR ${entry.error}`); await cpu(1); }
        });
        if (ran.failedToRun) { entry = { name: sc.name, throttle: rate, failedToRun: ran.failedToRun }; console.log(failedLine(entry)); }
        results[kind].push(entry);
        save();
      }
    }
    // The kinds after this one load the app as `--app` names it.
    if (params !== null) { await cpu(1); await fresh(app); params = null; }
  }
  if (kinds.includes("type")) {
    for (const sc of TYPE) {
      if (!picked(sc.name) || (sc.fixture && onReal)) continue;
      guard();
      // One case under the watchdog (cdp.mjs): tried once more on a fresh page when a call never answers.
      let entry;
      const ran = await runCase(c, { name: `type ${sc.name}`, throttle: rate, prepare: () => fresh(app) }, async () => {
        entry = { name: sc.name, throttle: rate };
        try {
          await cpu(1);
          await fresh(null);
          const sel = await js(`(async () => { ${sc.setup} })()`);
          await cpu(rate);
          await sleep(500);
          const r = await js(`__fr.type({ sel: ${JSON.stringify(sel)}, text: ${JSON.stringify(sc.text)}, everyMs: 120, settleMs: 1500 })`);
          await cpu(1);
          entry.keys = r.keys.map((k) => k.toPaintMs);
          entry.maxKeyMs = Math.max(...entry.keys);
          entry.loaf = r.loaf.slice(0, 2);
          entry.gapMax = r.gap.max;
          // The reads that landed while the keys were typed (#2878): the case is about them, so the run counts them.
          if (sc.reads) entry.reads = await js(`__fr.ipc.filter((r) => r.cmd === ${JSON.stringify(sc.reads)} && r.ms !== null && !r.failed).length`);
          if (sc.landed) entry.landed = await js(sc.landed);
          console.log(`${rate}x type ${sc.name}: keys to paint ${entry.keys.join(", ")} ms | worst gap ${r.gap.max}${sc.reads ? ` | ${entry.reads} ${sc.reads} landed` : ""}${sc.landed ? `, the change under the edit ${entry.landed ? "named" : "NOT named"}` : ""}`);
        } catch (e) { if (isStalled(e)) throw e; entry.error = String(e.message || e); console.log(`${rate}x type ${sc.name}: ERROR ${entry.error}`); await cpu(1); }
      });
      if (ran.failedToRun) { entry = { name: sc.name, throttle: rate, failedToRun: ran.failedToRun }; console.log(failedLine(entry)); }
      results.type.push(entry);
      save();
    }
  }
  if (kinds.includes("drag")) {
    for (const sc of DRAG) {
      if (!picked(sc.name)) continue;
      guard();
      // One case under the watchdog (cdp.mjs): tried once more on a fresh page when a call never answers.
      let entry;
      const ran = await runCase(c, { name: `drag ${sc.name}`, throttle: rate, prepare: () => fresh(app) }, async () => {
        entry = { name: sc.name, side: sc.side, throttle: rate };
        try {
          await cpu(1);
          await fresh(null);
          await js(`(async () => { ${sc.setup} })()`);
          // `--pace cold`: no sidebar marked slow (`side-pace.ts` keeps the marks in localStorage since 2026-11-17), so the
          // drag shows what a first drag on this machine pays; `warm` keeps what earlier drags marked.
          if (opt("--pace") === "cold") await js(`(() => { for (const k of Object.keys(localStorage)) if (k.startsWith("knobas.side-pace.")) localStorage.removeItem(k); return 1; })()`);
          const edgeSel = `.tf-kept:not([hidden]) .tf-sedge[data-side="${sc.side}"], .tf-sedge[data-side="${sc.side}"]`;
          // Where to hold it: the edge's middle, within the window. `out` is the way that widens the sidebar.
          const at = await js(`(() => { const e = [...document.querySelectorAll(${JSON.stringify(edgeSel)})].find((x) => __fr.visible(x)); if (!e) return null; const r = e.getBoundingClientRect(); const top = Math.max(r.top, 0), bottom = Math.min(r.bottom, innerHeight); window.__dragGrid = e.parentElement; window.__dragProp = "--side-${sc.side}"; return { x: Math.round(r.left + r.width / 2), y: Math.round((top + bottom) / 2), out: e.dataset.at === "end" ? -1 : 1, w: Number(e.getAttribute("aria-valuenow")), nodes: document.getElementsByTagName("*").length }; })()`);
          if (!at) { entry.skipped = "no edge"; console.log(`${rate}x drag ${sc.name}: no edge shown`); return; }
          entry.edge = at;
          await cpu(rate);
          await sleep(600);
          const secs = 2.4;
          // In the page: each frame's time, whether the grid's width property moved since the last, and whether the edge's
          // line was a ghost's (moved by a transform, `side-pace.ts`).
          await js(`(() => { const edge = [...document.querySelectorAll(${JSON.stringify(edgeSel)})].find((x) => __fr.visible(x)); window.__dragSeen = { frames: [], last: null, on: true }; const s = window.__dragSeen; const f = (t) => { if (!s.on) return; const v = window.__dragGrid.style.getPropertyValue(window.__dragProp); s.frames.push([t, v !== s.last ? 1 : 0, edge.style.transform ? 1 : 0]); s.last = v; __fr.frame().then(f); }; __fr.frame().then(f); return 1; })()`);
          await tr.start(TRACE);
          const watching = js(`__fr.watch(${secs + 1})`);
          await sleep(100);
          const mouse = (type, x, extra = {}) => c.send("Input.dispatchMouseEvent", { type, x, y: at.y, button: "left", buttons: type === "mouseReleased" ? 0 : 1, clickCount: 1, ...extra });
          await mouse("mouseMoved", at.x, { button: "none", buttons: 0 });
          await mouse("mousePressed", at.x);
          const t0 = Date.now();
          let sent = 0;
          // A triangle out 220 px and back, twice, a move every 4.2 ms (239 Hz) paced by the clock.
          for (let i = 0; ; i++) {
            const t = (Date.now() - t0) / 1000;
            if (t >= secs) break;
            const phase = (t / (secs / 2)) % 1;
            const x = at.x + at.out * Math.round(220 * (phase < 0.5 ? phase * 2 : 2 - phase * 2));
            // Not waited on: the protocol answers a move once the page has handled it, about a frame later, and a
            // 239 Hz pointer does not wait for the page. The moves still arrive in order.
            void mouse("mouseMoved", x).catch(() => {});
            sent++;
            const next = t0 + (i + 1) * 4.2;
            const wait = next - Date.now();
            if (wait > 1) await sleep(wait);
          }
          // The frames of the drag itself, before the pointer lets go: how often the width moved, whether it tripped the
          // ghost, and the rate and worst gap from the trip on (Fable's ruling: no page trips at 1x; after a trip, 55 fps).
          const moving = await js(`(() => { const s = window.__dragSeen; s.on = false; const f = s.frames; const gaps = f.slice(1).map((x, i) => x[0] - f[i][0]); const trip = f.findIndex((x) => x[2] === 1); const after = trip === -1 ? [] : f.slice(trip); const before = trip === -1 ? f : f.slice(0, trip + 1); const span = after.length > 1 ? after[after.length - 1][0] - after[0][0] : 0; const r = (x) => Math.round(x * 10) / 10; return { frames: f.length, moved: f.filter((x) => x[1]).length, maxGap: r(Math.max(0, ...gaps)), trippedAt: trip, trippedAfterMs: trip === -1 ? null : r(f[trip][0] - f[0][0]), beforeTrip: { slow: before.slice(1).filter((x, i) => x[0] - before[i][0] > 19).length, maxGap: r(Math.max(0, ...before.slice(1).map((x, i) => x[0] - before[i][0]))) }, afterTrip: trip === -1 ? null : { frames: after.length, fps: span ? r(((after.length - 1) / span) * 1000) : 0, maxGap: r(Math.max(0, ...after.slice(1).map((x, i) => x[0] - after[i][0]))) } }; })()`);
          await mouse("mouseMoved", at.x + at.out * 120);
          await mouse("mouseReleased", at.x + at.out * 120);
          const page = await watching;
          const events = await tr.stop();
          await cpu(1);
          const shown = analyse(events, interval, { commitsOnly: false });
          const span = shown.window;
          entry.sent = sent;
          entry.followed = moving.frames ? Math.round((moving.moved / moving.frames) * 100) : 0;
          entry.drag = { maxGapMs: moving.maxGap, tripped: moving.trippedAt !== -1, trippedAtFrame: moving.trippedAt, trippedAfterMs: moving.trippedAfterMs, beforeTrip: moving.beforeTrip, afterTrip: moving.afterTrip };
          // The drag's own rate: after a trip, the ghost's frames; else every frame of the drag.
          entry.dragFps = moving.afterTrip?.fps ?? page.fps;
          entry.raf = { fps: page.fps, droppedPct: page.droppedPct, work: page.frameWork, gap: page.gap, jsMsPerFrame: page.jsMsPerFrame };
          entry.style = stylePasses(events, span.fromUs, span.toUs);
          entry.main = mainThreadBreakdown(events, span.fromUs, span.toUs);
          entry.longest = longestTasks(events, span.fromUs, span.toUs);
          entry.width = await js(`Number(document.querySelector(${JSON.stringify(edgeSel)})?.getAttribute("aria-valuenow"))`);
          // Back to the default for the next scenario: nothing kept.
          await js(`localStorage.removeItem(${JSON.stringify(sc.side === "ticket-card" ? "knobas.ticket.side" : `knobas.side.${sc.side}`)}); 1`);
          console.log(`${rate}x drag ${sc.name}: ${sent} moves, rAF ${page.fps} fps, dropped ${page.droppedPct}%, work p50/p99/max ${page.frameWork.p50}/${page.frameWork.p99}/${page.frameWork.max} ms | followed ${entry.followed}% of ${moving.frames} frames, worst gap ${moving.maxGap} ms, ${moving.afterTrip ? `ghost from frame ${moving.trippedAt} (${moving.trippedAfterMs} ms; before it ${moving.beforeTrip.slow} gaps over 19 ms, worst ${moving.beforeTrip.maxGap}): ${moving.afterTrip.fps} fps, worst gap ${moving.afterTrip.maxGap} ms` : "live"} | style ${entry.style.n} passes, elements p50/max ${entry.style.elements.p50}/${entry.style.elements.max} | longest task ${entry.longest.maxMs} ms | ${Object.entries(entry.main.pct).slice(0, 4).map(([k, v]) => `${k} ${v}%`).join(" ")} | ${at.nodes} nodes, ${at.w} -> ${entry.width} px`);
        } catch (e) { if (isStalled(e)) throw e; entry.error = String(e.message || e); console.log(`${rate}x drag ${sc.name}: ERROR ${entry.error}`); await cpu(1); }
      });
      if (ran.failedToRun) { entry = { name: sc.name, side: sc.side, throttle: rate, failedToRun: ran.failedToRun }; console.log(failedLine(entry)); }
      results.drag.push(entry);
      save();
    }
  }
  if (kinds.includes("nav")) {
    // One page for every switch at this throttle, made by the first switch's case; after a stall, the switch tried
    // again and the next one start from the app loaded afresh (the fresh page is blank).
    let page = "reload";
    const ready = async () => { if (!page) return; await cpu(1); await fresh(page === "app" ? app : null); await cpu(rate); page = null; };
    for (const round of ["first", "return"]) {
      for (const hash of NAV) {
        if (!picked(hash)) continue;
        guard();
        let entry;
        const ran = await runCase(c, { name: `nav ${round} ${hash}`, throttle: rate, prepare: async () => { page = "app"; } }, async () => {
          entry = { hash, round, throttle: rate };
          await ready();
          try {
            const r = await js(`__fr.nav(${JSON.stringify(hash)})`);
            entry.firstFrameMs = r.firstFrameMs;
            entry.worstGapMs = r.gap.max;
            entry.switchMs = r1(Math.max(r.firstFrameMs, r.gap.max));
            entry.loaf = r.loaf.slice(0, 2);
            console.log(`${rate}x nav ${round} ${hash}: first frame ${r.firstFrameMs} ms, worst gap ${r.gap.max} ms${r.loaf[0] ? ` (${r.loaf[0].scripts.slice(0, 1).map((s) => `${s.ms} ms ${s.invoker.slice(0, 50)}`).join("")})` : ""}`);
            await sleep(600);
          } catch (e) { if (isStalled(e)) throw e; entry.error = String(e.message || e); console.log(`${rate}x nav ${hash}: ERROR ${entry.error}`); }
        });
        if (ran.failedToRun) { page = "app"; entry = { hash, round, throttle: rate, failedToRun: ran.failedToRun }; console.log(failedLine({ name: `nav ${round} ${hash}`, ...entry })); }
        results.nav.push(entry);
      }
      save();
    }
    await cpu(1).catch(() => {});
  }
}
save();
console.log("wrote", out);
c.close();
browser?.stop();
process.exit(0);
