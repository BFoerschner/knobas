// Rows in view keep their place while rows join above (#2773, the final review of spec #2719, S3; #2745's criterion
// "Scrolled down, new rows join above and the rows in view keep their place"). An adapter page's watched table lands each
// read by the app's own rule: off the list, new rows join where they sort, at the top for the newest, and `Windowed`'s
// anchor holds what the reader looks at still. jsdom lays nothing out, so this holds it in a headless Chrome: the dev
// fake's yard (`?fake-page=<n>`) with new transfers joining its top at each read (`?fake-page-joins=<n>`) and the pace
// at 2 s, scrolled down into the table; then, every animation frame across several reads, the box of each row that stood
// fully in view when the reading started. A row whose top stands off by more than `--px` (1) in two frames running was
// painted off in the frame between, and is a mover. A row off in one frame's callbacks only, which the list's anchor held
// back before the frame painted, is counted and said, not failed. Chrome's layout-shift entries are no witness here: it
// counts a row moved within its scroller as shifted even when the list scrolled it back in the same frame, so every
// landing reads as a shift of the rows' full move. It also fails when no row joined, which would leave nothing witnessed.
//
//   node testenv/perf/anchor.mjs --app <url> [--size WxH@s] [--throttle 1,6] [--rows 3000] [--joins 5] [--reads 3]
//                                [--px 1] [--scroll 4000]
//
// --app    the dev server's root under the fake, `http://localhost:5301/?fake-ipc`
// --scroll how far down the table's scroller to stand, in CSS pixels
//
// Exit 0 with one line a throttle when nothing moved; 1 naming each mover, or the joins that never came; 2 on a wrong
// call; 3 when the watchdog gave up.
import { attach, launch, sizeFrom, sleep, viewport } from "./cdp.mjs";

const args = process.argv.slice(2);
const size = sizeFrom(args);
const opt = (name, fallback = null) => { const i = args.indexOf(name); return i >= 0 ? args[i + 1] : fallback; };
const app = opt("--app");
const throttles = (opt("--throttle") ?? "1,6").split(",").map(Number);
const rows = Number(opt("--rows", "3000"));
const joins = Number(opt("--joins", "5"));
const reads = Number(opt("--reads", "3"));
const px = Number(opt("--px", "1"));
const scroll = Number(opt("--scroll", "4000"));
if (!app) { console.log("anchor.mjs: --app <url> is required"); process.exit(2); }
setTimeout(() => { console.log("watchdog: gave up"); process.exit(3); }, Number(opt("--max-minutes", "10")) * 60000).unref();

const PAGE = "#/wasm-fixture.survey-desk/yard";
const SHOWN = ".tf-kept:not([hidden])";
const browser = await launch({ size });
const c = await attach(browser.port);
const js = (code, timeout = 60000) => c.js(code, { timeout });
await c.send("Page.enable");
await c.send("Runtime.enable");
await viewport(c, size);

/** The app at the yard, the fixture's switches bare words as the fake reads them. */
function address() {
  const url = new URL(app.replace(/#.*$/, ""));
  url.searchParams.set("fake-page", String(rows));
  url.searchParams.set("fake-page-joins", String(joins));
  return `${url.toString().replace(/=(?=&|$)/g, "")}${PAGE}`;
}

let failed = false;
for (const rate of throttles) {
  await c.send("Emulation.setCPUThrottlingRate", { rate: 1 });
  const blank = c.once("Page.loadEventFired");
  await c.send("Page.navigate", { url: "about:blank" });
  await blank;
  const loaded = c.once("Page.loadEventFired");
  await c.send("Page.navigate", { url: address() });
  await loaded;
  for (let i = 0; i < 400; i++) { if (await js("!!window.__TAURI_INTERNALS__ && !!document.querySelector('.tf-nav')").catch(() => false)) break; await sleep(50); }
  // The pace at 2 s, so several reads land while the rows are watched.
  await js(`window.__TAURI_INTERNALS__.invoke("set_page_pace", { id: "yard", pace: "2s" })`);
  const drawn = `document.querySelectorAll(${JSON.stringify(`${SHOWN} .tf-vt-body [role=row]`)}).length > 10`;
  for (let i = 0; i < 400; i++) { if (await js(drawn).catch(() => false)) break; await sleep(50); }
  // Down into the table as a reader goes, by the wheel over it, then the pointer off the list, so new rows join at once
  // (#2745: while the pointer is on the list they wait).
  const at = await js(`(() => {
    const body = document.querySelector(${JSON.stringify(`${SHOWN} .tf-vt-body`)});
    const box = body && body.closest(".tf-scroller")?.getBoundingClientRect();
    return box ? { x: Math.round(box.left + box.width / 2), y: Math.round(box.top + box.height / 2) } : null;
  })()`);
  if (at === null) { console.log(`anchor ${rate}x: no table drawn`); failed = true; continue; }
  await c.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: at.x, y: at.y });
  for (let gone = 0; gone < scroll; gone += 400) {
    await c.send("Input.dispatchMouseEvent", { type: "mouseWheel", x: at.x, y: at.y, deltaX: 0, deltaY: 400 });
    await sleep(60);
  }
  await sleep(400);
  await c.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: 2, y: Math.round(size.height - 2) });
  const stood = await js(`document.querySelector(${JSON.stringify(`${SHOWN} .tf-vt-body`)})?.closest(".tf-scroller")?.scrollTop ?? null`);
  if (stood === null || stood < scroll / 2) { console.log(`anchor ${rate}x: the table's scroller did not scroll (${stood})`); failed = true; continue; }
  await sleep(800);
  await c.send("Emulation.setCPUThrottlingRate", { rate });
  // Every frame across the reads: the top of each row that stood fully in view at the start, and how many rows there are.
  const seen = await js(`new Promise((done) => {
    const sel = ${JSON.stringify(`${SHOWN} .tf-vt-body > [role=row][data-key]`)};
    const scroller = document.querySelector(sel)?.closest(".tf-scroller");
    const view = scroller.getBoundingClientRect();
    const watched = new Map();
    for (const row of document.querySelectorAll(sel)) {
      const box = row.getBoundingClientRect();
      if (box.top >= view.top && box.bottom <= view.bottom) watched.set(row.dataset.key, box.top);
    }
    const count = () => Number(document.querySelector(${JSON.stringify(`${SHOWN} [role=grid]`)})?.getAttribute("aria-rowcount") ?? 0);
    const first = count();
    // A frame's callbacks see the rows as a landing left them, before the list's resize observer holds its anchor and
    // the frame paints: a row off its place in one frame's callbacks and back by the next was never painted off. Off in
    // two frames running, it was painted off in the frame between: a mover.
    const off = new Map();
    const moved = [];
    let blinks = 0;
    const end = performance.now() + ${reads} * 2000 + 1500;
    const frame = () => {
      const now = new Map();
      for (const row of document.querySelectorAll(sel)) {
        const home = watched.get(row.dataset.key);
        if (home === undefined) continue;
        const top = row.getBoundingClientRect().top;
        if (Math.abs(top - home) > ${px}) now.set(row.dataset.key, top);
      }
      for (const [key, top] of now) if (off.has(key)) moved.push([key, Math.round(watched.get(key)), Math.round(top)]);
      for (const key of off.keys()) if (!now.has(key)) blinks += 1;
      off.clear();
      for (const [key, top] of now) off.set(key, top);
      if (performance.now() < end) requestAnimationFrame(frame);
      else done(JSON.stringify({ watched: watched.size, first, last: count(), moved: moved.slice(0, 40), movers: moved.length, blinks }));
    };
    requestAnimationFrame(frame);
  })`, (reads * 2000 + 1500) * 8 + 30000);
  const { watched, first, last, moved, movers, blinks } = JSON.parse(seen);
  const joined = last - first;
  if (watched === 0) { console.log(`anchor ${rate}x: no row stood in view`); failed = true; continue; }
  if (joined < joins) { console.log(`anchor ${rate}x: only ${joined} rows joined above in ${reads} reads; nothing witnessed`); failed = true; continue; }
  // Off in one frame's callbacks and held before it painted: what the anchor does, said for the record.
  const held = blinks > 0 ? `, ${blinks} times held back before a paint` : "";
  if (movers > 0) {
    failed = true;
    for (const [key, was, now] of moved) console.log(`MOVED anchor ${rate}x ${key}: top ${was} -> ${now}, two frames running`);
    console.log(`anchor ${rate}x: ${movers} moves of the ${watched} rows in view while ${joined} rows joined above${held}`);
  } else console.log(`anchor ${rate}x ${size.name}: the ${watched} rows in view held still while ${joined} rows joined above${held}`);
}
c.close();
browser.stop();
process.exit(failed ? 1 : 0);
