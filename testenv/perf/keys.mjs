// The keystroke probe (the broad-filters pass of PR #2479, 2026-11-13): how long one key takes, with real input, to
// show the rows it asks for, at each throttle. For the keys that keep most of what a page holds, which are the dear
// ones: the first letter typed into Tickets' filter, a `-project:` that leaves one project out, a `-priority:` that
// leaves one out, and the first letter under Everything in the launcher, with the second and the third after it
// (the two-letters pass, 2026-11-16: `everything-two-letters` presses the second letter of a word into a box that
// holds its first, `everything-three-letters` the third into one that holds two) and the fourth, the fifth and a
// word's last (the long-words pass, 2026-11-16: `everything-four-letters`, `everything-five-letters` and
// `everything-word`, each of a word half the scale mirror holds). The `tickets-expanded-*` cases
// press the same on a board whose every column had its *Show more* pressed four times (`EXPAND_PAGES`): 1,243 cards
// on the scale database, the board the Windows pass measured (2026-11-14). The `adapter-*` cases (spec #2719, #2755) are
// an adapter page's keys, on the fixture's yard that `fixture-page.mjs` installs into the backend's copy: a pill pressed
// with `Enter`, `↓` picking the next row, `x` ticking its box (#2799), `J` and `K` stepping to the next and the previous
// row's address, and `Enter` on a transfer's *Trace* filter (#2806). `adapter-message-next` and `adapter-message-walk-j`
// (spec #2838, #2853) are a transfer's *Messages* tab with a message open: `]` to the next message, and `J` to the next
// transfer, which keeps the message. `adapter-form-letter` (spec #2870, #2878) types a letter into a field of a lane's
// *Settings* form of 40 fields. `adapter-message-start`, `adapter-message-middle` and `adapter-message-end` (spec #2879,
// #2886) type a letter at the start, the middle and the end of a 1 MB message in a waiting transfer's *Recover with
// changes…* form, in the shared editor. `adapter-values-at-step` (spec #2857, #2868) presses `↑` and `↓` in *At a step* of
// the transfer of 527 trace entries.
//
//   node testenv/perf/keys.mjs --app <url> --out <file.json> [--throttle 1,4] [--only a,b] [--repeat 5] [--attach <port>]
//                              [--check budget.json --lines real]
//
// Each case is set up, then its key is pressed as real input over the DevTools protocol (`Input.dispatchKeyEvent`).
// A case may say when its answer is drawn (`ready`, a predicate run every frame): then `rows` is when the first frame
// after the key in which it holds runs its callbacks, whatever reads drew it (`J` and `K`: the next transfer's title,
// from the held read, the mirror's draw or the source's answer, whichever lands first).
// In the page it records, from the key's own event time:
//   rows     the first frame drawn after the reads the key sent at once have answered and their rows are in the DOM:
//            what a person sees as the answer to the key. A read sent after the first of them answered is the page's
//            own whole read once the keys pause (the list after *Show N more*, an expanded board: fifty a column on
//            the key, the rest after `LIST_SETTLE_MS`, the ux13-overs pass, 2026-11-15): it is in `reads` and
//            `settled`, and `moved` holds it to adding rows below the screen, but `rows` does not wait for it
//   settled  the last frame in which the page's rows changed, up to `--settle` ms after the key
//   moved    the frames after `rows` in which a row it drew on screen moved or went, which should be none
//            (`2026-11-11-rows-stay-where-they-drew.md`); rows drawn later below them are not a move
//   reads    every IPC call the key caused, with when it was sent and answered
// The median over `--repeat` presses is the case's number; each press is set up again.
import { writeFileSync, readFileSync } from "node:fs";
import { attach, failedLine, isStalled, launch, runCase, sizeFrom, viewport, sleep, withParams } from "./cdp.mjs";
import { longTransfer, pickValuesView } from "./long-transfer.mjs";
import { looseDrawn } from "./loose-drawn.mjs";

const args = process.argv.slice(2);
/** `--size WxH@scale`: the page's CSS pixels and device scale (cdp.mjs; 1440x868@1 by default). */
const size = sizeFrom(args);
const opt = (name) => { const i = args.indexOf(name); return i < 0 ? null : args[i + 1]; };
const app = opt("--app");
const out = opt("--out");
if (!app || !out) { console.error("usage: keys.mjs --app <url> --out <file.json> [--throttle 1,4] [--only a,b] [--repeat 5] [--check budget.json --lines real]"); process.exit(2); }
const throttles = (opt("--throttle") ?? "1,4").split(",").map(Number);
const only = opt("--only")?.split(",") ?? null;
const repeat = Number(opt("--repeat") ?? 5);
const settleMs = Number(opt("--settle") ?? 1500);
const check = opt("--check");
const lines = opt("--lines") ?? "real";

// `--attach <port>`: a Chrome already listening (one on the WSL box through a tunnel, when the Mac's lock is taken).
const attachPort = opt("--attach");
const browser = attachPort ? { port: Number(attachPort), stop() {} } : await launch({ size });
const c = await attach(browser.port);
await c.send("Page.enable");
await c.send("Runtime.enable");
await c.send("Emulation.setFocusEmulationEnabled", { enabled: true });
await viewport(c, size);
const js = c.js;
const cpu = (rate) => c.send("Emulation.setCPUThrottlingRate", { rate });

// The page half: the IPC tap, a mutation observer over the shown page, and a frame clock.
const PAGE = `
(() => {
  if (window.__keys) return;
  const now = () => performance.now();
  const calls = [];
  const prev = window.__knobasIpcTap;
  window.__knobasIpcTap = (cmd, args, options, next) => {
    let what = "";
    try { what = JSON.stringify(args ?? {}); } catch {}
    const call = { cmd: String(cmd), what, start: now(), end: null };
    if (!call.cmd.startsWith("plugin:")) calls.push(call);
    const p = Promise.resolve(prev ? prev(cmd, args, options, next) : next(cmd, args, options));
    p.then(() => { call.end = now(); }, () => { call.end = now(); call.failed = true; });
    return p;
  };
  let run = null;
  addEventListener("keydown", (e) => { if (run && run.key === null && e.key === run.expect) run.key = e.timeStamp; }, true);
  const frames = [];
  // A form's fields count as rows (#2878), so \`moved\` holds a form's key too.
  const ROWS = "[data-entity], [role=option], .tf-vt-body > [role=row], .tf-bform-f";
  const onScreen = (e) => { const b = e.getBoundingClientRect(); return b.height > 0 && b.bottom > 0 && b.top < innerHeight && b.right > 0 && b.left < innerWidth; };
  /** The reads the key sent at once: every one sent before the first of them answered (rows, in the header). */
  const atOnce = (mine) => { const ends = mine.filter((x) => x.end !== null).map((x) => x.end); if (!ends.length) return mine; const first = Math.min(...ends); return mine.filter((x) => x.start <= first); };
  // A key that sends no read (Docs' spaces filter, which narrows what the page holds): its rows are the first frame that changed after it.
  const answeredAt = (r) => { if (r.reads.length === 0) return r.key; const mine = atOnce(calls.filter((x) => r.key !== null && x.start >= r.key && r.reads.some(([cmd, holds, lacks]) => x.cmd === cmd && (!holds || x.what.includes(holds)) && (!lacks || !x.what.includes(lacks))))); return mine.length && mine.every((x) => x.end !== null) ? Math.max(...mine.map((x) => x.end)) : null; };
  /** How many rows stand before \`e\` in its watched list's body (a case's \`joins\`). */
  const rowsAbove = (body, e) => (body === null ? 0 : [...body.querySelectorAll("[role=row]")].indexOf(e));
  /** A row's place: its box, and where it stands in a watched list's body. */
  const place = (e) => {
    const b = e.getBoundingClientRect();
    const body = run?.joins ? e.closest(run.joins) : null;
    return [e, b.top, b.left, b.height, body, body?.getBoundingClientRect().top ?? null, rowsAbove(body, e)];
  };
  /**
   * A watched list's row pushed down by the rows that came in above it, a row's height each, its body where it was: new
   * rows joining while the reader is off the list (spec #2719, ADR-0067), not a move (#2767, as \`open-probe.js\`).
   */
  const joined = (r, [e, top, left, height, body, bodyTop, above]) => {
    if (!r.joins || body === null || !e.isConnected || !body.isConnected || height < 4) return false;
    const b = e.getBoundingClientRect();
    if (Math.abs(b.left - left) > 1 || Math.abs(body.getBoundingClientRect().top - bodyTop) > 1) return false;
    const came = rowsAbove(body, e) - above;
    return came > 0 && Math.abs(b.top - top - came * height) <= 1;
  };
  const tick = (t) => {
    if (!run || run.done) return;
    frames.push(t);
    const r = run;
    // A case that says when its answer is drawn (\`ready\`): the first frame after the key in which it holds.
    // Timed when this frame's callbacks run, not to its rAF time (\`t\`): that is the frame's begin time, stamped before a
    // key whose handler held the main thread had run, so a key that took 300 ms there read 0 to 15 ms (#2878).
    if (r.ready && r.readyAt === null && r.key !== null) { try { if (r.ready()) { r.readyAt = now(); r.readyFrame = t; } } catch {} }
    if (r.snap === null) {
      const at = r.ready ? r.readyFrame : answeredAt(r);
      if (at !== null && r.changes.some((c) => c >= at)) r.snap = [...r.el.querySelectorAll(ROWS)].filter(onScreen).map(place);
    } else {
      const moved = r.snap.filter((s) => !s[0].isConnected || Math.abs(s[0].getBoundingClientRect().top - s[1]) > 1 || Math.abs(s[0].getBoundingClientRect().left - s[2]) > 1);
      if (moved.length) {
        if (!moved.every((s) => joined(r, s))) r.movedFrames += 1;
        r.snap = r.snap.filter(([e]) => e.isConnected).map(([e]) => place(e));
      }
    }
    requestAnimationFrame(tick);
  };
  window.__keys = {
    arm(expect, root, reads, ready = null, joins = null) {
      calls.length = 0;
      frames.length = 0;
      const el = root.split(", ").map((sel) => document.querySelector(sel)).find(Boolean);
      run = { expect, key: null, changes: [], done: false, reads, el: el ?? document.body, snap: null, movedFrames: 0, ready: ready ? new Function("return (" + ready + ")") : null, readyAt: null, readyFrame: null, joins };
      const r = run;
      const name = (n) => { const e = n.nodeType === 1 ? n : n.parentElement; return e ? e.tagName.toLowerCase() + (e.className && typeof e.className === "string" ? "." + e.className.trim().split(/\s+/).join(".") : "") : "?"; };
      r.what = [];
      r.obs = new MutationObserver((list) => { const t = now(); r.changes.push(t); r.what.push([t, [...new Set(list.map((m) => m.type[0] + ":" + name(m.target)))].slice(0, 4).join(" ")]); });
      r.obs.observe(el ?? document.body, { subtree: true, childList: true, characterData: true, attributes: true, attributeFilter: ["class", "data-entity", "hidden"] });
      requestAnimationFrame(tick);
      return !!el;
    },
    result() {
      const r = run;
      r.done = true;
      r.obs.disconnect();
      if (r.key === null) return { error: "no key" };
      const mine = calls.filter((x) => x.start >= r.key && r.reads.some(([cmd, holds, lacks]) => x.cmd === cmd && (!holds || x.what.includes(holds)) && (!lacks || !x.what.includes(lacks))));
      const answered = atOnce(mine).filter((x) => x.end !== null);
      const lastEnd = r.reads.length === 0 ? r.key : answered.length ? Math.max(...answered.map((x) => x.end)) : null;
      const after = (t) => frames.find((f) => f >= t) ?? null;
      const changesAfter = lastEnd === null ? [] : r.changes.filter((t) => t >= lastEnd);
      const firstChange = r.ready ? r.readyAt : (changesAfter[0] ?? null);
      const rowsFrame = firstChange === null ? null : r.ready ? firstChange : after(firstChange);
      const lastChange = r.changes.length ? after(r.changes[r.changes.length - 1]) : null;
      const rel = (t) => (t === null ? null : Math.round((t - r.key) * 10) / 10);
      return {
        rows: rel(rowsFrame),
        settled: rel(lastChange),
        moved: r.movedFrames,
        reads: mine.map((x) => ({ cmd: x.cmd, sent: rel(x.start), answered: rel(x.end) })),
        answered: rel(lastEnd),
        late: rowsFrame === null ? [] : r.what.filter(([t]) => t > rowsFrame).map(([t, w]) => rel(t) + " " + w).slice(0, 6),
        domAt: rel(firstChange),
      };
    },
  };
})();
1`;

const sleepIn = (ms) => `await new Promise((r) => setTimeout(r, ${ms}));`;
const until = (cond, ms = 20000) => `{ const t0 = performance.now(); while (!(${cond})) { if (performance.now() - t0 > ${ms}) throw new Error("timed out: " + ${JSON.stringify(cond)}); ${sleepIn(50)} } }`;
const vis = (sel) => `[...document.querySelectorAll(${JSON.stringify(sel)})].some((e) => e.getBoundingClientRect().height > 0)`;
const FILTER = "input[placeholder='Filter tickets']";

/** Tickets' board, its filter box focused and holding `before` (each read answered and drawn). */
const ticketsBoard = (before) => `
  if (location.hash !== "#/tickets") location.hash = "#/tickets";
  ${until(vis(".tf-cols .tf-tcard"))}
  const box = document.querySelector(${JSON.stringify(FILTER)});
  box.focus();
  const set = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set;
  if (box.value !== ${JSON.stringify(before)}) { set.call(box, ${JSON.stringify(before)}); box.dispatchEvent(new InputEvent("input", { bubbles: true })); }
  ${sleepIn(1500)}
  box.focus();
  return true;`;

/** Each column's *Show more* pressed this many times: 208 cards a column, 203 for done, on the scale database. */
const EXPAND_PAGES = 4;

/**
 * {@link ticketsBoard} with every column's *Show more* pressed {@link EXPAND_PAGES} times, once a load: the pages a
 * column has are the session's, which each case's fresh load forgets.
 */
const expandedBoard = (before) => `
  if (location.hash !== "#/tickets") location.hash = "#/tickets";
  ${until(vis(".tf-cols .tf-tcard"))}
  if (!window.__expanded) {
    const box = document.querySelector(${JSON.stringify(FILTER)});
    const set = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set;
    if (box.value !== "") { set.call(box, ""); box.dispatchEvent(new InputEvent("input", { bubbles: true })); ${sleepIn(1500)} }
    for (let page = 0; page < ${EXPAND_PAGES}; page++) {
      for (const more of document.querySelectorAll(".tf-col .tf-more:not(.tf-more-list)")) more.click();
      ${sleepIn(2500)}
    }
    window.__expanded = true;
  }
` + ticketsBoard(before);

/**
 * A ticket view of every ticket stored with *Show every ticket when the view opens* (ux18), made on the backend for the
 * run ({@link makeAllViews}): its board reads fifty a column and the next 200 as a column's foot nears.
 */
const ALL_VIEW = "perf-every-ticket";
/** {@link ticketsBoard} on {@link ALL_VIEW}. */
const allBoard = (before) => ticketsBoard(before).replaceAll('"#/tickets"', JSON.stringify(`#/tickets/${ALL_VIEW}`));

/** The launcher over Everything, its box focused and empty. */
const launcher = `
  if (location.hash !== "#/tickets") location.hash = "#/tickets";
  ${sleepIn(300)}
  if (!document.querySelector("[role=dialog] input")) document.dispatchEvent(new KeyboardEvent("keydown", { key: "k", metaKey: true, bubbles: true }));
  ${until(vis("[role=dialog] input"))}
  const box = document.querySelector("[role=dialog] input");
  const set = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set;
  if (box.value !== "") { set.call(box, ""); box.dispatchEvent(new InputEvent("input", { bubbles: true })); }
  ${sleepIn(1200)}
  box.focus();
  return true;`;

/**
 * {@link launcher}, its box holding `before` with that text's answer drawn and the keys long paused, so the key
 * pressed next is asked at once: the second or third letter of a word typed at a person's pace.
 */
const launcherHolding = (before) => `
  if (location.hash !== "#/tickets") location.hash = "#/tickets";
  ${sleepIn(300)}
  if (!document.querySelector("[role=dialog] input")) document.dispatchEvent(new KeyboardEvent("keydown", { key: "k", metaKey: true, bubbles: true }));
  ${until(vis("[role=dialog] input"))}
  const box = document.querySelector("[role=dialog] input");
  const set = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set;
  if (box.value !== "") { set.call(box, ""); box.dispatchEvent(new InputEvent("input", { bubbles: true })); ${sleepIn(400)} }
  set.call(box, ${JSON.stringify(before)});
  box.dispatchEvent(new InputEvent("input", { bubbles: true }));
  ${sleepIn(1200)}
  box.focus();
  box.setSelectionRange(box.value.length, box.value.length);
  return true;`;

/**
 * Docs' rail, its spaces' filter focused and holding `before` (PR #2479, 2026-11-17, Björn: "a small filter, like in
 * the code pages"): every space listed, none picked, so the key narrows the whole list.
 */
const docsSpaces = (before) => `
  if (location.hash !== "#/docs") location.hash = "#/docs";
  ${until(vis(".tf-rd-tree .tf-dl-filter input"))}
  const box = document.querySelector(".tf-rd-tree .tf-dl-filter input");
  const set = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set;
  if (box.value !== ${JSON.stringify(before)}) { set.call(box, ${JSON.stringify(before)}); box.dispatchEvent(new InputEvent("input", { bubbles: true })); }
  ${sleepIn(800)}
  box.focus();
  box.setSelectionRange(box.value.length, box.value.length);
  return true;`;

// Each press is a key never asked before in the session, so the answer cache (`ipc/answer-cache.ts`) never answers it:
// a person types something new. `before` is what the box holds when the key is pressed. The launcher's letters are none
// of the English stopwords (a, d, i, m, o, s, t, y), which the search answered with nothing in a millisecond until the
// one-letter pass (2026-11-15); they answer as any letter now (`t` alone is the time prefix), and the set is kept so
// the lines compare with the passes before.
const BOARD = [["mini_board", "\"perColumn\"", "under:"]];

// Monitors' filter (the monitors-page pass, 2026-11-19): the roster is drawn whole, so a letter that narrows it takes rows
// away and a Backspace that widens it again draws every monitor it had left out. It reads nothing.
const monitorsFilter = (before) => `
  if (location.hash !== "#/monitors") location.hash = "#/monitors";
  ${until(vis(".tf-kept:not([hidden]) .tf-mon-row"))}
  const box = document.querySelector(".tf-kept:not([hidden]) input[data-filter]");
  const set = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set;
  if (box.value !== ${JSON.stringify(before)}) { set.call(box, ${JSON.stringify(before)}); box.dispatchEvent(new InputEvent("input", { bubbles: true })); }
  ${sleepIn(800)}
  box.focus();
  box.setSelectionRange(box.value.length, box.value.length);
  return true;`;
// The asset tree's *Find an asset* (2026-11-19, Assets back in the nav): a letter into the empty box, and a second into
// one holding a letter; its offers hang over the columns, read from the search.
const assetsFind = (before) => `
  if (!location.hash.startsWith("#/asset")) location.hash = "#/assets";
  ${until(vis(".tf-kept:not([hidden]) ol.col button.row"))}
  const box = document.querySelector(".tf-kept:not([hidden]) .find input.q");
  const set = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set;
  if (box.value !== ${JSON.stringify(before)}) { set.call(box, ${JSON.stringify(before)}); box.dispatchEvent(new InputEvent("input", { bubbles: true })); }
  ${sleepIn(800)}
  box.focus();
  box.setSelectionRange(box.value.length, box.value.length);
  return true;`;
// Builds' *Recent* (2026-11-25): its filter's words narrow the runs it holds and read nothing; a letter into the empty box
// over the scale database's newest 200 runs.
const recentFilter = (before) => `
  if (location.hash !== "#/builds/recent") location.hash = "#/builds/recent";
  ${until(vis(".tf-recentbar .tf-fsearch input"))}
  const box = document.querySelector(".tf-recentbar .tf-fsearch input");
  const set = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set;
  // The last press's letter first: one that kept no run leaves no row to wait for.
  if (box.value !== ${JSON.stringify(before)}) { set.call(box, ${JSON.stringify(before)}); box.dispatchEvent(new InputEvent("input", { bubbles: true })); }
  ${until(vis(".tf-recent tr.tf-row"))}
  ${sleepIn(800)}
  box.focus();
  box.setSelectionRange(box.value.length, box.value.length);
  return true;`;
/** The fixture's yard, an adapter page, on the source `fixture-page.mjs` adds (#2755). */
const YARD = "#/wasm-fixture.survey-desk/perf-yard";
const YARD_ROWS = ".tf-kept:not([hidden]) .tf-vt-body [role=row]";
/** The yard, unfiltered, its rows drawn. */
const yard = `
  if (location.hash !== ${JSON.stringify(YARD)}) location.hash = ${JSON.stringify(YARD)};
  ${until(vis(YARD_ROWS))}
  ${sleepIn(1200)}`;
/** The yard with its pill `before` focused, the key that presses it next (#2734's pills). */
const yardPill = (before) => `${yard}
  const pill = [...document.querySelectorAll(".tf-kept:not([hidden]) .tf-vf .tf-fchips button")].find((b) => b.textContent.trim().startsWith(${JSON.stringify(before)}));
  if (!pill) throw new Error("no pill " + ${JSON.stringify(before)});
  pill.focus();
  window.__pillFrom = [...document.querySelectorAll(${JSON.stringify(YARD_ROWS)})].map((row) => row.dataset.key).join(" ");
  return true;`;
/** The yard with its row `before` (from 0) picked and focused, as the arrows leave it (#2733). */
const yardRow = (before) => `${yard}
  const row = document.querySelectorAll(${JSON.stringify(YARD_ROWS)})[${Number(before)}];
  row.click();
  ${until(`!location.hash.startsWith(${JSON.stringify(YARD)}) || location.hash !== ${JSON.stringify(YARD)}`)}
  history.back();
  ${until(vis(YARD_ROWS))}
  ${sleepIn(800)}
  const picked = document.querySelector(".tf-kept:not([hidden]) .tf-vt-body [role=row].tf-vt-picked");
  if (!picked) throw new Error("no row picked on the walk back");
  picked.focus();
  return true;`;
/** A transfer's address opened from the yard's row `before`, so `J` and `K` walk the yard's rows (#2733). */
const yardWalk = (before) => `${yard}
  document.querySelectorAll(${JSON.stringify(YARD_ROWS)})[${Number(before)}].click();
  ${until(`location.hash.startsWith(${JSON.stringify(`${YARD}/`)}) && !!document.querySelector(".tf-kept:not([hidden]) .tf-pv h1")`)}
  ${sleepIn(1200)}
  document.activeElement?.blur?.();
  window.__walkFrom = document.querySelector(".tf-kept:not([hidden]) .tf-pv h1").textContent;
  return true;`;
/** A transfer's *Trace* on the yard, where `traceShow` presses its filter (#2794, #2806). */
const TRACE_ROOT = ".tf-kept:not([hidden]) .tf-pv .tf-tl";
/** What the trace's filter shows: the list's entries, or the line that none is left. */
const TRACE_SHOWN = `[...(document.querySelector(${JSON.stringify(TRACE_ROOT)})?.children ?? [])].slice(1).map((e) => e.textContent).join("|")`;
/**
 * A transfer's *Trace* with its filter's button `before` focused, the key that presses it next. The transfer is one of
 * the yard's first rows that came to rest, found once: its trace ends in an entry that heads no step, so *Everything*,
 * *Steps* and *Problems* each show another list (a running one's *Steps* is its *Everything*).
 */
const traceShow = (before) => `
  if (!window.__traceAt || location.hash !== window.__traceAt) {
    if (!window.__traceAt) {
      ${yard}
      const keys = [...document.querySelectorAll(${JSON.stringify(YARD_ROWS)})].slice(0, 12).map((row) => row.dataset.key);
      for (const key of keys) {
        location.hash = ${JSON.stringify(`${YARD}/transfer/`)} + key + "?tab=trace";
        ${until(vis(`${TRACE_ROOT} .tf-tl-e`))}
        ${sleepIn(600)}
        if (document.querySelector(${JSON.stringify(`${TRACE_ROOT} .tf-tl-e:last-child:not(.tf-tl-head)`)})) { window.__traceAt = location.hash; break; }
      }
      if (!window.__traceAt) throw new Error("no transfer of the yard's first rows came to rest");
    }
    location.hash = window.__traceAt;
    ${until(vis(`${TRACE_ROOT} .tf-tl-e`))}
    ${sleepIn(800)}
  }
  const shows = [...document.querySelectorAll(${JSON.stringify(`${TRACE_ROOT} .tf-tl-bar button`)})];
  const show = shows.find((b) => b.textContent.trim() === ${JSON.stringify(before)});
  if (!show) throw new Error("no filter " + ${JSON.stringify(before)});
  // A press of the button already pressed shows what it showed: another is pressed first.
  if (show.getAttribute("aria-pressed") === "true") { shows.find((b) => b !== show).click(); ${sleepIn(300)} }
  show.focus();
  window.__traceFrom = ${TRACE_SHOWN};
  return true;`;
/** The long transfer's *Variables* (#2868), in *At a step*, which `?fake-page-views` and the view picked before the case let it draw. */
const AT_STEP = `${YARD}/transfer/${longTransfer()}?tab=variables`;
const STEPS = ".tf-kept:not([hidden]) .tf-vbs-side";
/** What *At a step* shows: the picked column, and the name over its table. */
const STEP_SHOWN = `[document.querySelector(${JSON.stringify(`${STEPS} [aria-current="true"] .tf-cut`)})?.textContent, document.querySelector(".tf-kept:not([hidden]) .tf-vbs-head h3")?.textContent]`;
/** *At a step* standing on its column `at`, counted back from the newest, with the focus in no field, for `↑` or `↓`. */
const atStep = (at) => `
  if (location.hash !== ${JSON.stringify(AT_STEP)}) location.hash = ${JSON.stringify(AT_STEP)};
  ${until(`document.querySelectorAll(${JSON.stringify(`${STEPS} button`)}).length > 100`)}
  ${sleepIn(800)}
  const all = document.querySelectorAll(${JSON.stringify(`${STEPS} button`)});
  all[all.length - 1 - ${Number(at)}].click();
  ${sleepIn(600)}
  document.activeElement?.blur?.();
  window.__stepFrom = ${STEP_SHOWN};
  return true;`;
/** Another column picked, and its table drawn. */
const STEPPED = `(() => { const now = ${STEP_SHOWN}; return !!now[0] && now[0] !== window.__stepFrom[0] && now[1] !== window.__stepFrom[1]; })()`;
/** The trace's filter answered: it shows another list than before the key. */
const TRACED = `(() => { const now = ${TRACE_SHOWN}; return now !== "" && now !== window.__traceFrom; })()`;
/** The pressed pill's rows drawn: the table holds other rows than before the key. */
const PILLED = `(() => { const keys = [...document.querySelectorAll(${JSON.stringify(YARD_ROWS)})].map((row) => row.dataset.key).join(" "); return keys !== "" && keys !== window.__pillFrom; })()`;
/** The focused row's box ticked: `x` picked it (#2799). */
const TICKED = `document.activeElement?.querySelector?.("input[type=checkbox]")?.checked === true`;
/** The next transfer's address drawn: its head's title, another than the one the key left. */
const WALKED = `(() => { const h = document.querySelector(".tf-kept:not([hidden]) .tf-pv h1"); return !!h && h.textContent.trim() !== "" && h.textContent !== window.__walkFrom; })()`;
/** A loose file drawn in a file list's viewer, and the list's current row. */
const MESSAGE_DRAWN = looseDrawn(".tf-kept:not([hidden])");
const MESSAGE_ROW = ".tf-kept:not([hidden]) .tf-filelist-file[aria-current]";
/**
 * The messages a press may read next, never one read before (#2853): the backend keeps a message that never changes
 * for the session (#2844), so a press that met one kept would time memory. Kept by key for the tab's session, which a
 * `fresh()` page keeps, so a throttle's presses meet messages the throttles before did not read.
 */
const READ_MESSAGES = "knobas.perf.read-messages";
const readMessages = `const read = new Set(JSON.parse(sessionStorage.getItem(${JSON.stringify(READ_MESSAGES)}) ?? "[]"));
  const reading = (...keys) => { for (const k of keys) read.add(k); sessionStorage.setItem(${JSON.stringify(READ_MESSAGES)}, JSON.stringify([...read])); };`;
/** The viewer's message drawn, then marked, so a press's ready waits for another drawn in its place. */
const messageHeld = `${until(`document.querySelectorAll(${JSON.stringify(MESSAGE_DRAWN)}).length > 0`)}
  ${sleepIn(1200)}
  for (const e of document.querySelectorAll(${JSON.stringify(MESSAGE_DRAWN)})) e.setAttribute("data-perf-old", "");
  window.__msgFrom = document.querySelector(${JSON.stringify(MESSAGE_ROW)})?.getAttribute("href") ?? null;
  document.activeElement?.blur?.();`;
/**
 * A transfer's *Messages* tab with its message `before` (from 1) open, where `]` opens the next (#2853): the first drawn
 * row of the yard whose next message no press has read.
 */
const messageNext = (before) => `${yard}
  ${readMessages}
  const n = ${Number(before)};
  const row = [...document.querySelectorAll(${JSON.stringify(YARD_ROWS)})].find((r) => !read.has(r.dataset.key + "-m" + (n + 1)));
  if (!row) throw new Error("every drawn transfer's message " + (n + 1) + " was read already");
  const key = row.dataset.key;
  reading(key + "-m" + n, key + "-m" + (n + 1));
  location.hash = ${JSON.stringify(`${YARD}/transfer/`)} + key + "?message=" + key + "-m" + n + "&tab=messages";
  ${messageHeld}
  return true;`;
/** A transfer's flow, which names its messages' paths: two transfers of a flow hold the same messages. */
const FLOW = `(r) => (r.textContent.match(/Discharge|Load|Restow/) ?? [""])[0]`;
/**
 * A transfer opened from the yard's row, on its *Messages* tab with its message `before` (from 1) open, where `J` walks
 * to the next row keeping the message (#2846, #2853): the first drawn row whose next row runs the same flow, so the next
 * transfer holds a message of the same path, and whose next row's message no press has read. A third of the rows
 * qualify, too few for one message at three throttles: where `before` has run out, another of messages 2 to 4 is
 * walked. Message 4 may change, so the backend never keeps it (#2844) and it is never used up. Message 1 is left out:
 * message 5 has its path, and a walk opens the last of a path.
 */
const messageWalk = (before) => `${yard}
  ${readMessages}
  const flow = ${FLOW};
  const rows = [...document.querySelectorAll(${JSON.stringify(YARD_ROWS)})];
  const walks = (n) => rows.findIndex((r, i) => i + 1 < rows.length && flow(r) !== "" && flow(r) === flow(rows[i + 1]) && (n === 4 || !read.has(rows[i + 1].dataset.key + "-m" + n)));
  const n = [${Number(before)}, 3, 2, 4].find((one) => walks(one) >= 0);
  if (n === undefined) throw new Error("no drawn transfer whose next runs its flow");
  const at = walks(n);
  reading(rows[at].dataset.key + "-m" + n, rows[at + 1].dataset.key + "-m" + n);
  rows[at].click();
  ${until(`location.hash.startsWith(${JSON.stringify(`${YARD}/`)}) && !!document.querySelector(".tf-kept:not([hidden]) .tf-pv .tf-tabs a[href*='tab=messages']")`)}
  document.querySelector(".tf-kept:not([hidden]) .tf-pv .tf-tabs a[href*='tab=messages']").click();
  ${until(`document.querySelectorAll(".tf-kept:not([hidden]) .tf-filelist-file").length >= n`)}
  document.querySelectorAll(".tf-kept:not([hidden]) .tf-filelist-file")[n - 1].click();
  ${until(`document.querySelectorAll(".tf-kept:not([hidden]) .tf-filelist-file")[n - 1]?.getAttribute("aria-current") === "true"`)}
  ${messageHeld}
  window.__walkFrom = document.querySelector(".tf-kept:not([hidden]) .tf-pv h1").textContent;
  window.__msgPath = document.querySelector(".tf-kept:not([hidden]) .tf-loose header .tf-p").textContent;
  return true;`;
/** Another message drawn in the viewer: the list's current row moved, and what the viewer draws is new. */
const MESSAGE_SHOWN = `(() => { const row = document.querySelector(${JSON.stringify(MESSAGE_ROW)}); if (!row || row.getAttribute("href") === window.__msgFrom) return false; const drawn = [...document.querySelectorAll(${JSON.stringify(MESSAGE_DRAWN)})]; return drawn.length > 0 && drawn.every((e) => !e.hasAttribute("data-perf-old")); })()`;
/** The next transfer drawn with the same message open: its title, and the message of the same path drawn anew. */
const MESSAGE_WALKED = `(${MESSAGE_SHOWN} && (() => { const h = document.querySelector(".tf-kept:not([hidden]) .tf-pv h1"); const p = document.querySelector(".tf-kept:not([hidden]) .tf-loose header .tf-p"); return !!h && h.textContent.trim() !== "" && h.textContent !== window.__walkFrom && p?.textContent === window.__msgPath; })())`;
/** A lane's *Settings* form of 40 fields on the yard (spec #2870, #2878): `fixture-page.mjs` sets `"form_fields": 40`. */
const FORM = `${YARD}?scope=reefer&tab=settings`;
const FORM_ROOT = ".tf-kept:not([hidden]) .tf-bform";
/**
 * The form with *Bay 20* holding `before`, an edit (no crane is named so), focused with the caret at its end: the key
 * typed next adds a letter, and the form names the field's change again in its mark.
 */
const formField = (before) => `
  if (location.hash !== ${JSON.stringify(FORM)}) location.hash = ${JSON.stringify(FORM)};
  ${until(`document.querySelectorAll(${JSON.stringify(`${FORM_ROOT} input, ${FORM_ROOT} textarea, ${FORM_ROOT} select`)}).length >= 40`)}
  const label = [...document.querySelectorAll(${JSON.stringify(`${FORM_ROOT} label`)})].find((l) => l.textContent.trim() === "Bay 20");
  const box = document.getElementById(label.htmlFor);
  document.querySelectorAll("[data-perf-type]").forEach((e) => e.removeAttribute("data-perf-type"));
  box.setAttribute("data-perf-type", "");
  const set = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set;
  set.call(box, ${JSON.stringify(before)});
  box.dispatchEvent(new InputEvent("input", { bubbles: true }));
  ${sleepIn(800)}
  box.focus();
  box.setSelectionRange(box.value.length, box.value.length);
  window.__formFrom = box.value;
  return true;`;
/** The key's letter in the field and its mark's title saying the field is now what it holds: `was crane … → is <value>`. */
const FORM_TYPED = `(() => { const box = document.querySelector("[data-perf-type]"); if (!box || box.value === window.__formFrom) return false; return [...document.querySelectorAll(${JSON.stringify(`${FORM_ROOT} .tf-bform-mark`)})].some((m) => m.title.endsWith("→ is " + box.value)); })()`;
/**
 * A waiting transfer's *Recover with changes…* form with its 1 MB invoice open in the editor (spec #2879, #2886):
 * `fixture-page.mjs` sets `"form_message_lines"`, so the form's `invoiceOut` is the long invoice. The first press of a
 * case looks for a waiting transfer that holds the invoice (one at its third step or later) and opens its editor; each
 * press then puts the caret at `at` (`start`, `middle` or `end`) and scrolls the page to it, so the key scrolls nothing.
 */
const MESSAGE_FORM_ROOT = ".tf-kept:not([hidden]) .tf-bform";
const MESSAGE_FIELD = `${MESSAGE_FORM_ROOT} [role=group][data-loose="invoiceOut"]`;
const MESSAGE_BOX = `${MESSAGE_FORM_ROOT} .tf-bform-loose[data-loose="invoiceOut"] .tf-editor textarea`;
const messageTyped = (at) => `
  let box = document.querySelector(${JSON.stringify(MESSAGE_BOX)});
  if (!box) {
    ${yard}
    // The yard's *Waiting* pill: the rows it leaves are the waiting transfers.
    const pill = [...document.querySelectorAll(".tf-kept:not([hidden]) .tf-vf .tf-fchips button")].find((b) => b.textContent.trim().startsWith("Waiting"));
    if (!pill) throw new Error("no Waiting pill");
    const all = [...document.querySelectorAll(${JSON.stringify(YARD_ROWS)})].map((r) => r.dataset.key).join(" ");
    pill.click();
    ${until(`[...document.querySelectorAll(${JSON.stringify(YARD_ROWS)})].map((r) => r.dataset.key).join(" ") !== all`)}
    ${sleepIn(800)}
    const keys = [...document.querySelectorAll(${JSON.stringify(YARD_ROWS)})].map((r) => r.dataset.key).slice(0, 12);
    for (const key of keys) {
      location.hash = ${JSON.stringify(`${YARD}/transfer/`)} + key + "?tab=recover";
      ${until(`location.hash.includes(key) && (!!document.querySelector(${JSON.stringify(`${MESSAGE_FORM_ROOT} .tf-bform-foot`)}) || /is not waiting/.test(document.querySelector(".tf-kept:not([hidden]) .tf-pv")?.textContent ?? ""))`)}
      if (document.querySelector(${JSON.stringify(MESSAGE_FIELD)})) break;
    }
    const field = document.querySelector(${JSON.stringify(MESSAGE_FIELD)});
    if (!field) throw new Error("no waiting transfer's form holds the invoice among " + keys.join(", "));
    ${until(`[...document.querySelectorAll(${JSON.stringify(`${MESSAGE_FIELD} button`)})].some((b) => b.textContent.trim() === "Edit" && b.getAttribute("aria-disabled") !== "true")`, 60000)}
    [...field.querySelectorAll("button")].find((b) => b.textContent.trim() === "Edit").click();
    ${until(`(document.querySelector(${JSON.stringify(MESSAGE_BOX)})?.value.length ?? 0) > 900000`, 60000)}
    box = document.querySelector(${JSON.stringify(MESSAGE_BOX)});
    box.setAttribute("data-perf-type", "");
    ${sleepIn(800)}
  }
  const at = ${JSON.stringify(at)};
  const pos = at === "start" ? 0 : at === "end" ? box.value.length : box.value.indexOf("\\n", box.value.length >> 1) + 1;
  box.focus({ preventScroll: true });
  box.setSelectionRange(pos, pos);
  // The caret's line in the middle of the page's scroller, so typing scrolls nothing.
  const line = box.value.slice(0, pos).split("\\n").length - 1;
  const style = getComputedStyle(box);
  const scroller = box.closest(".tf-bmain, .tf-main");
  const y = box.getBoundingClientRect().top + parseFloat(style.paddingTop) + line * parseFloat(style.lineHeight);
  scroller.scrollTop += y - scroller.getBoundingClientRect().top - scroller.clientHeight / 2;
  ${sleepIn(600)}
  window.__typedFrom = box.value.length;
  return true;`;
/** The letter in the message, and the field marked *changed*: the form's handler has run. */
const MESSAGE_TYPED = `(() => { const box = document.querySelector("[data-perf-type]"); return !!box && box.value.length !== window.__typedFrom && (document.querySelector(${JSON.stringify(`${MESSAGE_FIELD} .tf-bform-mark`)})?.textContent ?? "").includes("changed"); })()`;
// A new address's first answer is what knobas holds of it, the held read or the mirror's draw (ADR-0067): that is the
// answer a key waits for. The source's own answer lands over it and often draws nothing new, which the probe, reading
// an answer off the change it makes, would count as a press that drew nothing.
const ADAPTER_READS = [["page_held"]];
const ADAPTER_ROOT = ".tf-kept:not([hidden]) .tf-pv";

const CASES = [
  { name: "adapter-pill", presses: [["Running", "Enter"], ["Waiting", "Enter"], ["Failed", "Enter"], ["Paused", "Enter"], ["Done", "Enter"]], setup: yardPill, root: ADAPTER_ROOT, reads: ADAPTER_READS, ready: PILLED, joins: ".tf-vt-body" },
  { name: "adapter-pick", presses: [["0", "ArrowDown"], ["3", "ArrowDown"], ["7", "ArrowDown"], ["1", "ArrowDown"], ["5", "ArrowDown"], ["9", "ArrowDown"], ["2", "ArrowDown"]], setup: yardRow, root: ADAPTER_ROOT, reads: [], joins: ".tf-vt-body" },
  { name: "adapter-tick", presses: [["0", "x"], ["3", "x"], ["7", "x"], ["1", "x"], ["5", "x"], ["9", "x"], ["2", "x"]], setup: yardRow, root: ADAPTER_ROOT, reads: [], ready: TICKED, joins: ".tf-vt-body" },
  { name: "adapter-trace-show", presses: [["Steps", "Enter"], ["Problems", "Enter"], ["Everything", "Enter"], ["Steps", "Enter"], ["Problems", "Enter"], ["Everything", "Enter"], ["Steps", "Enter"]], setup: traceShow, root: TRACE_ROOT, reads: [], ready: TRACED },
  // `↑` and `↓` in *At a step* of the transfer of 527 trace entries, over its 125 pass columns (spec #2857, #2868).
  { name: "adapter-values-at-step", params: "fake-page-views", view: "at_step", presses: [["0", "ArrowUp"], ["60", "ArrowDown"], ["1", "ArrowUp"], ["30", "ArrowDown"], ["90", "ArrowUp"], ["2", "ArrowDown"], ["110", "ArrowDown"]], setup: atStep, root: ADAPTER_ROOT, reads: [], ready: STEPPED },
  { name: "adapter-walk-j", presses: [["0", "j"], ["4", "j"], ["8", "j"], ["2", "j"], ["6", "j"], ["10", "j"], ["12", "j"]], setup: yardWalk, root: ADAPTER_ROOT, reads: ADAPTER_READS, ready: WALKED },
  // A transfer's *Messages* tab with a message open (spec #2838, #2853): `]` from message 1, 2 or 3 to the next, and `J` to
  // the next transfer with message 3, 2 or 4 kept. No press meets a message the backend keeps from one before (`READ_MESSAGES`).
  { name: "adapter-message-next", presses: [["1", "]"], ["2", "]"], ["3", "]"], ["2", "]"], ["1", "]"], ["2", "]"], ["3", "]"]], setup: messageNext, root: ADAPTER_ROOT, reads: [["loose_bytes"]], ready: MESSAGE_SHOWN },
  { name: "adapter-message-walk-j", presses: [["3", "j"], ["2", "j"], ["4", "j"], ["3", "j"], ["2", "j"], ["4", "j"], ["3", "j"]], setup: messageWalk, root: ADAPTER_ROOT, reads: ADAPTER_READS, ready: MESSAGE_WALKED },
  // A letter typed into a field of a lane's 40-field *Settings* form (#2878): the form names the change in the field's mark.
  { name: "adapter-form-letter", presses: [["quay c", "r"], ["gantry", "s"], ["reach ", "a"], ["night shif", "t"], ["spare", "d"], ["swappe", "d"], ["harbou", "r"]], setup: formField, root: FORM_ROOT, reads: [], ready: FORM_TYPED },
  // A letter typed at the start, the middle and the end of a 1 MB message in a recovery form's editor (#2886).
  { name: "adapter-message-start", presses: [["start", "a"], ["start", "b"], ["start", "c"], ["start", "d"], ["start", "e"], ["start", "f"], ["start", "g"]], setup: messageTyped, root: MESSAGE_FORM_ROOT, reads: [], ready: MESSAGE_TYPED },
  { name: "adapter-message-middle", presses: [["middle", "a"], ["middle", "b"], ["middle", "c"], ["middle", "d"], ["middle", "e"], ["middle", "f"], ["middle", "g"]], setup: messageTyped, root: MESSAGE_FORM_ROOT, reads: [], ready: MESSAGE_TYPED },
  { name: "adapter-message-end", presses: [["end", "a"], ["end", "b"], ["end", "c"], ["end", "d"], ["end", "e"], ["end", "f"], ["end", "g"]], setup: messageTyped, root: MESSAGE_FORM_ROOT, reads: [], ready: MESSAGE_TYPED },
  { name: "adapter-walk-k", presses: [["1", "k"], ["5", "k"], ["9", "k"], ["3", "k"], ["7", "k"], ["11", "k"], ["13", "k"]], setup: yardWalk, root: ADAPTER_ROOT, reads: ADAPTER_READS, ready: WALKED },
  { name: "tickets-letter", presses: [["", "a"], ["", "e"], ["", "o"], ["", "i"], ["", "s"], ["", "r"], ["", "n"]], setup: ticketsBoard, root: ".tf-board-wrap", reads: BOARD },
  { name: "tickets-not-project", presses: [["-project:PA", "Y"], ["-project:OP", "S"], ["-project:SCLDAT", "A"], ["-project:SCLMO", "B"], ["-project:SCLSE", "C"], ["-project:SCLWE", "B"], ["-project:SCLOP", "S"]], setup: ticketsBoard, root: ".tf-board-wrap", reads: BOARD },
  { name: "tickets-not-priority", presses: [["-priority:Hig", "h"], ["-priority:Lo", "w"], ["-priority:Mediu", "m"], ["-priority:Highes", "t"], ["-priority:Lowes", "t"]], setup: ticketsBoard, root: ".tf-board-wrap", reads: BOARD },
  { name: "tickets-all-letter", presses: [["", "a"], ["", "e"], ["", "o"], ["", "i"], ["", "s"], ["", "r"], ["", "n"]], setup: allBoard, root: ".tf-board-wrap", reads: BOARD },
  { name: "tickets-expanded-letter", presses: [["", "a"], ["", "e"], ["", "o"], ["", "i"], ["", "s"], ["", "r"], ["", "n"]], setup: expandedBoard, root: ".tf-board-wrap", reads: BOARD },
  { name: "tickets-expanded-not-project", presses: [["-project:PA", "Y"], ["-project:OP", "S"], ["-project:SCLDAT", "A"], ["-project:SCLMO", "B"], ["-project:SCLSE", "C"], ["-project:SCLWE", "B"], ["-project:SCLOP", "S"]], setup: expandedBoard, root: ".tf-board-wrap", reads: BOARD },
  { name: "everything-letter", presses: [["", "p"], ["", "r"], ["", "c"], ["", "b"], ["", "l"], ["", "g"], ["", "w"]], setup: () => launcher, root: "#launcher-results, [role=dialog] [role=listbox]", reads: [["search"]], everything: true },
  // The words the scale seed's names begin with, a letter further each: `pa`, `re`, `co`, `de`, `st`, `le`, `ba`, then
  // `pay`, `ret`, `con`, `dep`, `sta`, `cac`, `bat`. Each matched 18,000 to 29,000 of the 39,770 rows as a ranked word.
  // Every press changes what the list draws: `le` and `led` name the same rows, so `d` after `le` draws nothing new
  // and the probe, which reads an answer off the change it makes, would count it as no rows.
  { name: "everything-two-letters", presses: [["p", "a"], ["r", "e"], ["c", "o"], ["d", "e"], ["s", "t"], ["l", "e"], ["b", "a"]], setup: launcherHolding, root: "#launcher-results, [role=dialog] [role=listbox]", reads: [["search"]], everything: true },
  { name: "everything-three-letters", presses: [["pa", "y"], ["re", "t"], ["co", "n"], ["de", "p"], ["st", "a"], ["ca", "c"], ["ba", "t"]], setup: launcherHolding, root: "#launcher-results, [role=dialog] [role=listbox]", reads: [["search"]], everything: true },
  // The long-words pass (2026-11-16): the fourth letter, the fifth and the last of words the scale seed's bodies are
  // built from, each in 13,000 to 22,000 of the 39,770 rows. Ranked whole, each took 48 to 59 ms of backend; counted
  // and read bounded they take 11 to 15. The fourth letter leaves the names' answer for the words'. A later letter
  // often asks for the rows already drawn (`payo` and `payou` hold the same rows, and `invoic` is `invoice`'s own
  // lexeme), which the probe would count as no rows, so the fifth letters and the last ones here are those that
  // change the list: `retr` to `retry` drops `retro`, `refun` to `refund` is ranked by the whole word.
  { name: "everything-four-letters", presses: [["pay", "o"], ["ret", "r"], ["con", "f"], ["dep", "l"], ["led", "g"], ["bat", "c"], ["sta", "g"]], setup: launcherHolding, root: "#launcher-results, [role=dialog] [role=listbox]", reads: [["search"]], everything: true },
  { name: "everything-five-letters", presses: [["retr", "y"], ["conf", "i"], ["batc", "h"], ["sche", "d"], ["chec", "k"], ["part", "n"], ["time", "o"]], setup: launcherHolding, root: "#launcher-results, [role=dialog] [role=listbox]", reads: [["search"]], everything: true },
  // Docs' spaces filter (PR #2479, 2026-11-17): a letter into the empty box, and a second into one holding a letter, over
  // the scale database's spaces, each second letter one that changes which spaces match. Since the fuzzy-search pass
  // (2026-11-19) it asks `fuzzy_rank` to rank the spaces it holds, and its rows are the frame after that answer.
  // A letter into Monitors' empty filter, and a Backspace taking back the only letter, one no monitor of the scale
  // database's holds (q, x, z), so every row is drawn again.
  // Letters some of the scale database's newest runs hold and others don't (their pipelines are all `Scale_…`, their
  // triggers name hex shas, so a vowel keeps every row and draws nothing new).
  { name: "recent-letter", presses: [["", "q"], ["", "x"], ["", "z"], ["", "j"], ["", "w"], ["", "v"], ["", "y"]], setup: recentFilter, root: ".tf-recent", reads: [] },
  { name: "monitors-letter", presses: [["", "a"], ["", "e"], ["", "o"], ["", "i"], ["", "s"], ["", "r"], ["", "n"]], setup: monitorsFilter, root: ".tf-kept:not([hidden]) .tf-mon-main", reads: [] },
  { name: "monitors-erase", presses: [["q", "Backspace"], ["x", "Backspace"], ["z", "Backspace"]], setup: monitorsFilter, root: ".tf-kept:not([hidden]) .tf-mon-main", reads: [] },
  { name: "assets-letter", presses: [["", "s"], ["", "v"], ["", "h"], ["", "p"], ["", "c"], ["", "e"], ["", "a"]], setup: assetsFind, root: ".tf-kept:not([hidden]) .find", reads: [["search"]] },
  // Second letters that change the ten offers on the perf estate and the test estate (a second letter that keeps them
  // draws nothing, which the probe cannot tell from no answer).
  { name: "assets-two-letters", presses: [["s", "e"], ["v", "a"], ["h", "v"], ["p", "c"], ["p", "e"], ["c", "o"], ["e", "n"]], setup: assetsFind, root: ".tf-kept:not([hidden]) .find", reads: [["search"]] },
  // Each letter is one some of the scale database's spaces hold and others don't (the ux23 gate, 2026-11-20): the rail
  // filters names and keys, `Engineering ENG` and `Scale test: Engineering Handbook SCLENG`, `… Operations Runbooks
  // SCLOPS`, `… Product Notes SCLPRD`, and `e`, `r` and `n`, which all four hold, kept every space where it was.
  { name: "docs-spaces-letter", presses: [["", "a"], ["", "g"], ["", "o"], ["", "i"], ["", "s"], ["", "d"], ["", "p"]], setup: docsSpaces, root: ".tf-rd-tree", reads: [["fuzzy_rank"]] },
  { name: "docs-spaces-two-letters", presses: [["o", "p"], ["e", "n"], ["r", "o"], ["a", "n"], ["p", "r"], ["n", "o"], ["e", "s"]], setup: docsSpaces, root: ".tf-rd-tree", reads: [["fuzzy_rank"]] },
  { name: "everything-word", presses: [["payou", "t"], ["confi", "g"], ["deplo", "y"], ["ledge", "r"], ["stagin", "g"], ["refun", "d"], ["webhoo", "k"]], setup: launcherHolding, root: "#launcher-results, [role=dialog] [role=listbox]", reads: [["search"]], everything: true },
  // The fuzzy-search pass (2026-11-19, `docs/decisions/2026-11-19-names-are-found-as-a-picker-finds-them.md`): the names
  // read in memory beside PostgreSQL's words. The last letter of a part of a name (`DesignSystem`, `SeededChain`,
  // `observability-stack`, `data-quality`, `schema-registry`); letters in order that no word holds, an abbreviation,
  // from four letters (`obsstac`, `paysc`, `authpr`, `csvimpo`, `idemk`, `dnsauto`, `mapsvc`); a word with two letters
  // swapped, which the one-typo pass answers; and a text typed to its twentieth character. Each press is the last key
  // of its word that changes what the list draws, so the decision list's `["obsstac", "k"]` and its like, which name
  // the rows the letter before already drew, are the key before them here.
  // A repository found by its files (the everything-search decisions, D14): the last letter of a word only files hold
  // (a copy of the scale home given files by `files_fill`), broad words many files hold, and words only bodies hold,
  // so every row draws its evidence line. Each last letter changes the list on that copy (a press that changes nothing
  // is counted as no rows): `postmorte` and `postmortem` name the same rows, `estimat` and `estimate` do not.
  { name: "everything-file", presses: [["settlebridg", "e"], ["dashma", "p"], ["hifijso", "n"], ["cranelif", "t"], ["camin", "o"], ["typeta", "g"], ["shle", "x"]], setup: launcherHolding, root: "#launcher-results, [role=dialog] [role=listbox]", reads: [["search"]], everything: true },
  { name: "everything-file-broad", presses: [["tes", "t"], ["confi", "g"], ["dat", "a"], ["serv", "e"]], setup: launcherHolding, root: "#launcher-results, [role=dialog] [role=listbox]", reads: [["search"]], everything: true },
  { name: "everything-evidence", presses: [["estimat", "e"], ["regressio", "n"], ["inciden", "t"], ["migratio", "n"], ["capacit", "y"], ["alertin", "g"], ["certificat", "e"]], setup: launcherHolding, root: "#launcher-results, [role=dialog] [role=listbox]", reads: [["search"]], everything: true },
  { name: "everything-part", presses: [["syste", "m"], ["chai", "n"], ["seede", "d"], ["stac", "k"], ["qual", "i"], ["regis", "t"], ["compi", "l"]], setup: launcherHolding, root: "#launcher-results, [role=dialog] [role=listbox]", reads: [["search"]], everything: true },
  { name: "everything-loose", presses: [["obssta", "c"], ["pays", "c"], ["authp", "r"], ["csvimp", "o"], ["idem", "k"], ["dnsaut", "o"], ["mapsv", "c"]], setup: launcherHolding, root: "#launcher-results, [role=dialog] [role=listbox]", reads: [["search"]], everything: true },
  // With the mirror's words read (step 6 of the same pass) a whole swapped word is answered by the nearest written
  // one, often a letter before its end, so these are the keys at which the answer arrives.
  { name: "everything-typo", presses: [["shcedule", "r"], ["wbehoo", "k"], ["inovi", "c"], ["timoe", "u"], ["parnt", "e"], ["rety", "r"], ["stagi", "g"]], setup: launcherHolding, root: "#launcher-results, [role=dialog] [role=listbox]", reads: [["search"]], everything: true },
  { name: "everything-twenty", presses: [["payout scheduler re", "t"], ["idempotency keys au", "d"], ["auth proxy times ou", "t"], ["cache p99 latency d", "a"], ["investigate kafka c", "o"], ["backfill postgres p", "r"], ["harden the retry qu", "e"]], setup: launcherHolding, root: "#launcher-results, [role=dialog] [role=listbox]", reads: [["search"]], everything: true },
  // A ticket key typed with a space or none (ux25, `docs/decisions/2026-11-20-a-key-typed-with-a-space-is-the-key.md`):
  // the last digit of a scale project's key typed `sclpay 123`, and typed `sclpay123`, `sclops_41` or `sclweb.277`. The
  // key is asked beside the words, so each press waits for both answers.
  { name: "everything-key-space", presses: [["sclpay 12", "3"], ["sclops 4", "1"], ["sclweb 27", "7"], ["scldata 9", "9"], ["sclmob 3", "1"], ["sclsec 1", "5"], ["sclpay 40", "4"]], setup: launcherHolding, root: "#launcher-results, [role=dialog] [role=listbox]", reads: [["search"]], everything: true },
  { name: "everything-key-joined", presses: [["sclpay12", "3"], ["sclops_4", "1"], ["sclweb.27", "7"], ["scldata9", "9"], ["sclmob_3", "1"], ["sclsec1", "5"], ["sclpay.40", "4"]], setup: launcherHolding, root: "#launcher-results, [role=dialog] [role=listbox]", reads: [["search"]], everything: true },
];
const picked = CASES.filter((x) => !only || only.some((w) => x.name.includes(w)));

async function fresh(everything, params = null) {
  const blank = c.once("Page.loadEventFired");
  await c.send("Page.navigate", { url: "about:blank" });
  await blank;
  await c.send("Storage.clearDataForOrigin", { origin: new URL(app).origin, storageTypes: "local_storage" });
  const loaded = c.once("Page.loadEventFired");
  await c.send("Page.navigate", { url: withParams(app, params) });
  await loaded;
  // Nothing kept from the run before (the answer cache warms the reads it last made from `localStorage`, cleared above).
  await js(`try { localStorage.setItem("knobas.launcher.scope", ${JSON.stringify(everything ? "everything" : "titles")}); } catch {} 1`);
  const again = c.once("Page.loadEventFired");
  await c.send("Page.reload", {});
  await again;
  for (let i = 0; i < 300; i++) { if (await js("!!document.querySelector('.tf-nav')").catch(() => false)) break; await sleep(100); }
  await sleep(2500);
  await js(PAGE);
}

async function press(key) {
  // Backspace takes a letter back (`monitors-erase`): it types nothing.
  if (key === "Backspace") {
    await c.send("Input.dispatchKeyEvent", { type: "keyDown", key, code: key, windowsVirtualKeyCode: 8 });
    await c.send("Input.dispatchKeyEvent", { type: "keyUp", key, code: key, windowsVirtualKeyCode: 8 });
    return;
  }
  // `Enter` presses a focused button (a pill), the arrows pick a row: keys with a code of their own and no letter's.
  // `]` steps a file list's pick (#2853): its code is the key's place, `BracketRight`.
  const named = { Enter: [13, "\r"], ArrowDown: [40, null], ArrowUp: [38, null], "]": [221, "]", "BracketRight"] }[key];
  if (named) {
    const [vk, text, code = key] = named;
    await c.send("Input.dispatchKeyEvent", { type: "keyDown", key, code, windowsVirtualKeyCode: vk, ...(text ? { text, unmodifiedText: text } : {}) });
    await c.send("Input.dispatchKeyEvent", { type: "keyUp", key, code, windowsVirtualKeyCode: vk });
    return;
  }
  const code = /^[a-z]$/i.test(key) ? `Key${key.toUpperCase()}` : key;
  const vk = key.toUpperCase().charCodeAt(0);
  await c.send("Input.dispatchKeyEvent", { type: "keyDown", key, code, text: key, unmodifiedText: key, windowsVirtualKeyCode: vk });
  await c.send("Input.dispatchKeyEvent", { type: "keyUp", key, code, windowsVirtualKeyCode: vk });
}

// The backend plans each of the launcher's statements once on each of its five connections and keeps the plan (the
// long-words pass, 2026-11-16): a first use is 10 to 30 ms of planning, once for the app's life. The lines are held to
// the keys after it, so each statement is asked here until every connection has its plan: a letter, a word few rows
// hold, and words many rows hold whose names are few and many. A word the database does not hold warms what it can.
const real = new URL(app).searchParams.get("fake-real");
if (real && picked.some((x) => x.setup === allBoard)) await makeAllViews(real);
// Attached to knobas's own window (no `fake-real`): the views and the planning warm-up through the page's own IPC.
if (!real && attachPort) {
  const inPage = (cmd, args) => c.js(`window.__TAURI_INTERNALS__.invoke(${JSON.stringify(cmd)}, ${JSON.stringify(args)}).then(() => true, (e) => String(e))`, { timeout: 60000 });
  if (picked.some((x) => x.setup === allBoard)) for (const view of allViews()) await inPage("save_ticket_view", { view });
  for (const raw of ["q", "iban", "payout", "retry"]) for (let i = 0; i < 12; i++) await inPage("search", { query: { raw, titles: false, limit: 40, filters: { sources: [], kinds: [], updated_within_days: null, mine: false, authors: [] } } });
}
if (real) {
  const ask = (raw) => fetch(`http://127.0.0.1:${real}/invoke`, { method: "POST", headers: { "content-type": "application/json" },
    body: JSON.stringify({ cmd: "search", args: { query: { raw, titles: false, limit: 40, filters: { sources: [], kinds: [], updated_within_days: null, mine: false, authors: [] } } } }) }).then((r) => r.text()).catch(() => null);
  for (const raw of ["q", "iban", "payout", "retry"]) for (let i = 0; i < 12; i++) await ask(raw);
}

const med = (xs) => { const s = xs.filter((x) => x !== null).sort((a, b) => a - b); return s.length ? s[Math.floor((s.length - 1) / 2)] : null; };
const results = { app, at: new Date().toISOString(), size: size.name, cases: [] };
for (const rate of throttles) {
  for (const k of picked) {
    // One case under the watchdog (cdp.mjs): a call that never answers is tried once more on a fresh page, then the
    // case is failed-to-run and the probe goes on with the next.
    const ran = await runCase(c, { name: k.name, throttle: rate }, async () => {
      const runs = [];
      await cpu(1);
      if (k.view) await pickValuesView(real, k.view);
      await fresh(!!k.everything, k.params ?? null);
      for (let i = 0; i < Math.min(repeat, k.presses.length); i++) {
        const [before, key] = k.presses[i];
        try {
          await cpu(1);
          await js(`(async () => { ${k.setup(before)} })()`);
          await cpu(rate);
          await sleep(400);
          if (!(await js(`__keys.arm(${JSON.stringify(key)}, ${JSON.stringify(k.root)}, ${JSON.stringify(k.reads)}, ${JSON.stringify(k.ready ?? null)}, ${JSON.stringify(k.joins ?? null)})`))) throw new Error("no root");
          await press(key);
          await sleep(settleMs);
          const r = await js("__keys.result()");
          await cpu(1);
          runs.push({ key: before + key, ...r });
        } catch (e) { if (isStalled(e)) throw e; runs.push({ error: String(e.message || e) }); await cpu(1); }
      }
      return runs;
    });
    if (ran.failedToRun) {
      const entry = { name: k.name, throttle: rate, runs: [], rows: null, answered: null, settled: null, moved: 0, failed: 0, failedToRun: ran.failedToRun };
      results.cases.push(entry);
      console.log(failedLine(entry));
      writeFileSync(out, JSON.stringify(results, null, 1));
      continue;
    }
    const runs = ran.value;
    const ok = runs.filter((r) => !r.error && r.rows !== null);
    const entry = {
      name: k.name, throttle: rate, runs,
      rows: med(ok.map((r) => r.rows)), answered: med(ok.map((r) => r.answered)), settled: med(ok.map((r) => r.settled)),
      moved: Math.max(0, ...ok.map((r) => r.moved)), failed: runs.length - ok.length,
    };
    results.cases.push(entry);
    console.log(`${rate}x ${k.name}: rows ${entry.rows} ms (answered ${entry.answered}, settled ${entry.settled}, moved ${entry.moved}${entry.failed ? `, ${entry.failed} failed: ${runs.find((r) => r.error || r.rows === null)?.error ?? "no rows"}` : ""}) | ${ok.map((r) => r.rows).join(", ")}`);
    writeFileSync(out, JSON.stringify(results, null, 1));
  }
}
// A window this attached to is someone's (knobas's own WebView2 window, the ux23 gate): it gets back its own size, its
// CPU and its focus, and the socket closes, so the probe exits after its results instead of holding 1440x868 on it.
if (attachPort) {
  await cpu(1).catch(() => {});
  await c.send("Emulation.clearDeviceMetricsOverride").catch(() => {});
  await c.send("Emulation.setFocusEmulationEnabled", { enabled: false }).catch(() => {});
  c.close();
}
browser.stop();

if (check) {
  const budget = JSON.parse(readFileSync(check, "utf8"))[lines]?.keys ?? {};
  let over = 0;
  for (const e of results.cases) {
    // A case that failed to run measured nothing: it is never within its line.
    if (e.failedToRun) { over++; console.log(`OVER ${failedLine(e)}`); continue; }
    const line = budget[e.name]?.[String(e.throttle)];
    if (!line) continue;
    const bad = [];
    if (e.failed) bad.push(`${e.failed} presses drew nothing`);
    if (line.rowsMs !== undefined && (e.rows === null || e.rows > line.rowsMs)) bad.push(`rows ${e.rows} ms over ${line.rowsMs}`);
    if (line.moved !== undefined && e.moved > line.moved) bad.push(`moved ${e.moved} over ${line.moved}`);
    if (bad.length) { over++; console.log(`OVER ${e.throttle}x ${e.name}: ${bad.join("; ")}`); }
  }
  console.log(over ? `keys: ${over} over their lines` : "keys: every key within its line");
  process.exit(over ? 1 : 0);
}
process.exit(0);

/**
 * The views the show-every-ticket cases open (ux18), saved on the backend under their own ids: every ticket, as a board
 * and as a list. Saved again each run, as they were.
 */
function allViews() {
  return [["perf-every-ticket", "board"], ["perf-every-ticket-list", "list"]].map(([id, layout]) => ({ id, name: id, group: "Mine", position: null, query: "", layout, columns: [], lanes: "none", card_fields: ["type", "signals", "comments", "assignee"], list_columns: ["key", "summary", "status", "priority", "signals", "assignee", "updated"], list_sort: null, show_all: true, saved_view: null }));
}

async function makeAllViews(port) {
  for (const view of allViews()) {
    const id = view.id;
    const said = await fetch(`http://127.0.0.1:${port}/invoke`, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ cmd: "save_ticket_view", args: { view } }) }).then((r) => r.text());
    if (!said.includes(id)) throw new Error(`could not save the view ${id}: ${said.slice(0, 200)}`);
  }
}
