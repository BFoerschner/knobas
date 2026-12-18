// The page half of `open.mjs` (the instant-open pass of PR #2479, 2026-11-12): evaluated into the app once it has
// drawn, it records one open from the press to settled. `__open.arm(spec)` before the press; the press is real input
// from the DevTools protocol; `__open.result()` after. Times are ms from the press (the `click` or `keydown` that
// made it, its event timestamp).
(() => {
  if (window.__open) return;
  const now = () => performance.now();
  // The shown page: a kept page that is not hidden and in no hidden kept page. A repository's tabs are kept pages too, so
  // the Code page left hidden for a run still holds its own unhidden Builds tab, first in the document (2026-11-16).
  const shown = () =>
    [...document.querySelectorAll(".tf-kept:not([hidden])")].find((k) => k.parentElement?.closest(".tf-kept[hidden]") == null) ??
    document.querySelector("main") ??
    document.body;
  const visible = (e) => {
    if (!e.isConnected) return false;
    // A box held unseen in its room (`visibility: hidden`, a header waiting for its reads, 2026-11-17) is not yet useful.
    if (e.checkVisibility && !e.checkVisibility({ visibilityProperty: true })) return false;
    const r = e.getBoundingClientRect();
    if (r.width === 0 || r.height === 0) return false;
    return r.bottom > 0 && r.top < innerHeight && r.right > 0 && r.left < innerWidth;
  };
  /** What says the page is still waiting: a skeleton or a busy box (`TfWaiting`'s wrapper stays around its content). */
  const WAITING = ".tf-skel, [aria-busy='true']";
  const calls = [];
  let wrapped = false;
  function wrap() {
    if (wrapped) return;
    // Through the app's own `invoke` (`app/src/lib/ipc/invoke.ts`): Tauri's bridge `invoke` is read-only.
    const prev = window.__knobasIpcTap;
    window.__knobasIpcTap = (cmd, args, options, next) => {
      let what = "";
      try { what = JSON.stringify(args ?? {}).slice(0, 200); } catch {}
      const call = { cmd, what, start: now(), end: null };
      if (!String(cmd).startsWith("plugin:")) calls.push(call);
      const p = Promise.resolve(prev ? prev(cmd, args, options, next) : next(cmd, args, options));
      p.then(() => { call.end = now(); }, () => { call.end = now(); call.failed = true; });
      return p;
    };
    wrapped = true;
  }
  let run = null;
  const pressAt = (e) => { if (run && run.press === null && !run.done && (e.type !== "keydown" || e.key === "Enter" || e.key === " " || run.anyKey)) run.press = e.timeStamp; };
  addEventListener("click", pressAt, true);
  addEventListener("keydown", pressAt, true);
  /** How many rows stand before `e` in its watched list's body (`joins`). */
  const rowsAbove = (body, e) => (body === null ? 0 : [...body.querySelectorAll("[role=row]")].indexOf(e));
  const longs = [];
  try { new PerformanceObserver((l) => { for (const e of l.getEntries()) longs.push({ t: e.startTime, d: e.duration }); }).observe({ type: "longtask", buffered: true }); } catch {}

  window.__open = {
    wrap,
    /**
     * Arm for one press. `useful`: a selector whose `min` visible matches, inside the shown page, with nothing waiting
     * there, is the page's first useful content; `hash`: the address the press goes to (a prefix), checked too;
     * `titled`: the words of the row pressed, which a match must read, so the page left drawn does not count.
     * `joins`: a watched list (spec #2719, ADR-0067), the selector of its body, whose new rows join where they sort while
     * the reader is off it, and the probe never points at it: a row there pushed down by as many rows' height as rows
     * came in above it, the body where it was and the rows' order kept, has `joined`, not moved (#2767).
     * `fresh` (the Orchestra places, #3048), so the page left drawn under a press is not the page it opens: nothing
     * counts until the address has moved from the one armed on, and then `words`, a match whose words a match read
     * when armed does not count (a J press, which draws the next process into the same boxes); `nodes`, nor does a
     * match that stood in the page when armed, however its words change (a tab press, where the tab left stays drawn
     * and its running durations count on), so a fresh row counts only if both its box and its words are new.
     */
    arm({ useful, min = 1, hash = null, quietMs = 700, maxMs = 12000, anyKey = false, anywhere = false, titled = null, marks = {}, joins = null, fresh = false }) {
      wrap();
      calls.length = 0;
      const seenWords = new Set();
      const seenNodes = new WeakSet();
      const words = (e) => (e.textContent || "").trim();
      // What is drawn on screen at the press: a tab's rows kept hidden in the page are not the page left, and may show again.
      if (fresh) for (const [sel] of Array.isArray(useful) ? useful : [[useful]]) for (const e of (anywhere ? document.body : shown()).querySelectorAll(sel)) if (visible(e)) { seenWords.add(words(e)); seenNodes.add(e); }
      const isFresh = (e) => !fresh || (!seenWords.has(words(e)) && (fresh !== "nodes" || !seenNodes.has(e)));
      const armedOn = fresh ? location.hash : null;
      // `marks`: named lists of [selector, min, counted-unseen], each timed when it first holds, waiting or not (a repository's
      // branch list, its *New pull request*): what draws later than the page's useful content, and when.
      run = { useful, min, hash, quietMs, maxMs, anyKey, anywhere, titled, marks, joins, markAt: {}, press: null, firstFrame: null, usefulAt: null, drawnAt: null, lastChange: 0, rects: null, done: false };
      const r = run;
      const obs = new MutationObserver(() => { r.lastChange = now(); });
      obs.observe(document.body, { subtree: true, childList: true, attributes: true, characterData: true });
      r.obs = obs;
      const tickFrame = () => {
        if (r.done) return;
        // When this frame's script runs, not the frame's start that rAF hands in: under CPU throttle a long task holds the
        // callback well past that start, which stamped rows useful before the reads that drew them (#2590).
        const t = now();
        if (r.press !== null) {
          if (r.firstFrame === null) r.firstFrame = t;
          // The frame after the one that found the useful content: that one's rendering has ended by now.
          if (r.usefulAt !== null && r.drawnAt === null && t > r.usefulAt) r.drawnAt = t;
          for (const [name, parts] of r.hash === null || location.hash.startsWith(r.hash) ? Object.entries(r.marks) : []) {
            if (r.markAt[name] !== undefined) continue;
            const root = r.anywhere ? document.body : shown();
            if (parts.every(([sel, least = 1, unseen = false]) => [...root.querySelectorAll(sel)].filter((e) => (unseen ? e.isConnected : visible(e))).length >= least)) r.markAt[name] = t;
          }
          if (r.usefulAt === null && (r.hash === null || location.hash.startsWith(r.hash)) && (armedOn === null || location.hash !== armedOn)) {
            const root = r.anywhere ? document.body : shown();
            // `useful` is one selector with `min`, or a list of [selector, min, counted-unseen] that must all hold (an inner
            // page: its tree and its file; a select's options, which are never boxes on screen).
            const parts = Array.isArray(r.useful) ? r.useful : [[r.useful, r.min, false]];
            let rows = [];
            let enough = true;
            for (const [sel, least = 1, unseen = false, notText = null] of parts) {
              // `notText`: a pattern a match's words must not fit, so a tab's *Reading the log…* is not its log.
              const skip = notText === null ? null : new RegExp(notText);
              const found = [...root.querySelectorAll(sel)]
                .filter((e) => (unseen ? e.isConnected : visible(e)))
                .filter((e) => r.titled === null || (e.textContent || "").trim() === r.titled)
                .filter(isFresh)
                .filter((e) => skip === null || !skip.test((e.textContent || "").trim()));
              if (found.length < least) enough = false;
              if (!unseen) rows = rows.concat(found);
            }
            const waiting = [...root.querySelectorAll(WAITING)].some(visible);
            if (enough && !waiting) {
              r.usefulAt = t;
              r.rects = rows.slice(0, 40).map((e) => {
                const b = e.getBoundingClientRect();
                const body = r.joins === null ? null : e.closest(r.joins);
                return { e, top: b.top, left: b.left, height: b.height, body, bodyTop: body?.getBoundingClientRect().top ?? null, above: rowsAbove(body, e) };
              });
            }
          }
        }
        requestAnimationFrame(tickFrame);
      };
      requestAnimationFrame(tickFrame);
      return true;
    },
    /** An address set by the page itself, as a link or a key does: the press is now (the inner pages' deep addresses). */
    go(hash) {
      if (run && run.press === null) run.press = now();
      location.hash = hash;
      return true;
    },
    /** Waits until the page has been quiet `quietMs` after its useful content (or `maxMs` from the press). */
    async result() {
      const r = run;
      const until = () => r.press !== null && now() - r.press > r.maxMs;
      while (r.press === null && !until()) await new Promise((res) => setTimeout(res, 20));
      for (;;) {
        await new Promise((res) => setTimeout(res, 50));
        if (until()) break;
        if (r.usefulAt !== null && now() - Math.max(r.lastChange, r.usefulAt) >= r.quietMs) break;
      }
      r.done = true;
      r.obs.disconnect();
      const p = r.press ?? 0;
      const ms = (t) => (t === null ? null : Math.round((t - p) * 10) / 10);
      // Rows that moved or went after the first useful frame: what "nothing jumps" means.
      let moved = 0, gone = 0, joined = 0;
      const how = [];
      // A watched list's rows (`joins`) keep their order among themselves: one that did not has moved, joined or not.
      const reordered = new Set();
      const inBody = (r.rects ?? []).filter((x) => x.body !== null && x.e.isConnected);
      for (const body of new Set(inBody.map((x) => x.body))) {
        const mine = inBody.filter((x) => x.body === body).sort((a, b) => a.top - b.top);
        const now = [...mine].sort((a, b) => a.e.getBoundingClientRect().top - b.e.getBoundingClientRect().top);
        if (now.some((x, i) => x !== mine[i])) for (const x of mine) reordered.add(x);
      }
      /** Pushed down by the rows that came in above it, a row's height each, in a body that stayed where it was (#2767). */
      const joinedAbove = (x, b, dy) => {
        if (x.body === null || reordered.has(x) || !x.body.isConnected || dy <= 1 || Math.abs(b.left - x.left) > 1 || x.height < 4) return false;
        if (Math.abs(x.body.getBoundingClientRect().top - x.bodyTop) > 1) return false;
        const came = rowsAbove(x.body, x.e) - x.above;
        return came > 0 && Math.abs(dy - came * x.height) <= 1;
      };
      for (const x of r.rects ?? []) {
        const what = (x.e.textContent || "").trim().slice(0, 40);
        if (!x.e.isConnected || !visible(x.e)) { gone++; if (how.length < 4) how.push({ what, gone: true }); continue; }
        const b = x.e.getBoundingClientRect();
        const dy = b.top - x.top;
        if (Math.abs(dy) > 1 || Math.abs(b.left - x.left) > 1) {
          if (joinedAbove(x, b, dy)) { joined++; continue; }
          moved++;
          if (how.length < 4) how.push({ what, dy: Math.round(dy), dx: Math.round(b.left - x.left) });
        }
      }
      const settled = Math.max(r.lastChange, r.usefulAt ?? 0);
      const ipc = calls.filter((c) => c.start >= p - 5).map((c) => ({ cmd: c.cmd, what: c.what, start: ms(c.start), end: ms(c.end ?? now()), open: c.end === null }));
      const lt = longs.filter((l) => l.t >= p - 5 && l.t <= settled);
      return {
        hash: location.hash,
        // The press on the page's clock (`performance.now()`), for `open.mjs --trace`'s marks.
        pressAt: r.press,
        firstFrameMs: ms(r.firstFrame),
        usefulMs: ms(r.usefulAt),
        drawnMs: ms(r.drawnAt),
        settledMs: ms(settled),
        moved,
        gone,
        joined,
        how,
        ipc,
        ipcBeforeUseful: r.usefulAt === null ? ipc.length : ipc.filter((c) => c.end !== null && c.end <= ms(r.usefulAt)).length,
        longTasks: lt.length,
        longestTaskMs: Math.round(Math.max(0, ...lt.map((l) => l.d))),
        nodes: document.getElementsByTagName("*").length,
        marks: Object.fromEntries(Object.keys(r.marks).map((name) => [name, r.markAt[name] === undefined ? null : ms(r.markAt[name])])),
      };
    },
  };
})();
