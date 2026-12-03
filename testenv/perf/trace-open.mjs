// What a traced open spent its main thread on (#2775): reads the traces `open.mjs --trace` writes and, for each, the
// window from the press to the frame that drew (`open:press` to `open:drawn`), prints the main thread's busy time, the
// tasks of 10 ms or more with what each holds, and every GC in the window (V8's major and minor, incremental marking,
// Blink's), with the heap before and after.
//
//   node testenv/perf/trace-open.mjs <trace.json>... [--json <out>]
import { readFileSync, writeFileSync } from "node:fs";

const args = process.argv.slice(2);
const jsonAt = args.indexOf("--json");
const jsonOut = jsonAt >= 0 ? args[jsonAt + 1] : null;
const files = args.filter((_, i) => jsonAt < 0 || (i !== jsonAt && i !== jsonAt + 1));

/** A task on the main thread: the scheduler's unit, what a long task is. */
const TASK = new Set(["RunTask", "ThreadControllerImpl::RunTask", "ThreadPool_RunTask"]);
/** What a task did, by the names DevTools groups under scripting, rendering and painting. */
const KIND = {
  script: ["FunctionCall", "EvaluateScript", "RunMicrotasks", "TimerFire", "FireAnimationFrame", "EventDispatch", "v8.compile", "V8.Execute"],
  style: ["UpdateLayoutTree", "RecalculateStyles", "ScheduleStyleRecalculation"],
  layout: ["Layout", "UpdateLayerTree"],
  paint: ["Paint", "PrePaint", "Layerize", "CompositeLayers", "Commit", "RasterTask"],
};
/** V8's GC (`MajorGC`, `MinorGC`, `V8.GC_*` phases and incremental marking steps) and Blink's (`CppGC.*`), on any thread. */
const isGc = (n) => /^(MajorGC|MinorGC|V8\.GC|CppGC\.|BlinkGC)/.test(n);
const r1 = (x) => Math.round(x * 10) / 10;

const all = [];
for (const file of files) {
  const raw = JSON.parse(readFileSync(file, "utf8"));
  const events = Array.isArray(raw) ? raw : raw.traceEvents;
  const mark = (name) => events.find((e) => e.name === name && (e.ph === "R" || e.ph === "I" || e.ph === "n" || e.ph === "b" || e.ph === "i"));
  const press = mark("open:press");
  const drawn = mark("open:drawn") ?? mark("open:useful");
  if (!press || !drawn) { console.log(`${file}: no open:press / open:drawn marks`); continue; }
  const pid = press.pid;
  const main = events.find((e) => e.ph === "M" && e.name === "thread_name" && e.pid === pid && e.args?.name === "CrRendererMain");
  const tid = main?.tid ?? press.tid;
  const t0 = press.ts, t1 = drawn.ts;
  const on = events.filter((e) => e.pid === pid && e.tid === tid && e.ph === "X" && typeof e.dur === "number" && e.ts < t1 && e.ts + e.dur > t0);
  const clip = (e) => Math.max(0, Math.min(t1, e.ts + e.dur) - Math.max(t0, e.ts)) / 1000;
  const inside = (outer, e) => e.ts >= outer.ts && e.ts + e.dur <= outer.ts + outer.dur;
  // The outermost task events only: the scheduler nests `ThreadControllerImpl::RunTask` in `RunTask`.
  const allTasks = on.filter((e) => TASK.has(e.name));
  const tasks = allTasks.filter((e) => !allTasks.some((o) => o !== e && inside(o, e) && (o.dur > e.dur || o.ts < e.ts || allTasks.indexOf(o) < allTasks.indexOf(e)))).sort((a, b) => a.ts - b.ts);
  // GC: the outermost GC events only, so a major GC and its phases count once.
  const gcs = on.filter((e) => isGc(e.name)).sort((a, b) => a.ts - b.ts || b.dur - a.dur);
  const outerGcs = gcs.filter((e) => !gcs.some((o) => o !== e && inside(o, e) && (o.dur > e.dur || o.ts < e.ts)));
  const kinds = Object.fromEntries(Object.entries(KIND).map(([k, names]) => {
    const evs = on.filter((e) => names.includes(e.name));
    const outer = evs.filter((e) => !evs.some((o) => o !== e && inside(o, e) && o.dur > e.dur));
    return [k, r1(outer.reduce((s, e) => s + clip(e), 0))];
  }));
  const out = {
    file,
    windowMs: r1((t1 - t0) / 1000),
    busyMs: r1(tasks.reduce((s, e) => s + clip(e), 0)),
    tasks: tasks.length,
    ...kinds,
    gcMs: r1(outerGcs.reduce((s, e) => s + clip(e), 0)),
    gcs: outerGcs.map((e) => ({ name: e.name, atMs: r1((e.ts - t0) / 1000), ms: r1(e.dur / 1000), type: e.args?.type ?? null, before: e.args?.usedHeapSizeBefore ?? null, after: e.args?.usedHeapSizeAfter ?? null })),
    long: tasks.filter((e) => e.dur >= 10000).map((e) => {
      const kids = on.filter((k) => k !== e && inside(e, k) && !TASK.has(k.name));
      const top = kids.filter((k) => !kids.some((o) => o !== k && inside(o, k) && o.dur > k.dur));
      return { atMs: r1((e.ts - t0) / 1000), ms: r1(e.dur / 1000), holds: top.filter((k) => k.dur >= 1000).map((k) => `${k.name} ${r1(k.dur / 1000)}`).join(", "), gcMs: r1(outerGcs.filter((g) => inside(e, g)).reduce((s, g) => s + g.dur / 1000, 0)) };
    }),
  };
  all.push(out);
  console.log(`${file.split("/").pop()}: press to drawn ${out.windowMs} ms, main thread busy ${out.busyMs} in ${out.tasks} tasks; script ${out.script}, style ${out.style}, layout ${out.layout}, paint ${out.paint}, GC ${out.gcMs}`);
  for (const g of out.gcs.filter((g) => g.ms >= 0.5)) console.log(`  gc   +${g.atMs} ms  ${g.name} ${g.ms} ms${g.type ? ` (${g.type})` : ""}${g.before !== null ? `, heap ${r1(g.before / 1e6)} -> ${r1(g.after / 1e6)} MB` : ""}`);
  for (const l of out.long) console.log(`  task +${l.atMs} ms  ${l.ms} ms${l.gcMs ? ` (GC ${l.gcMs})` : ""}: ${l.holds}`);
}
if (jsonOut) writeFileSync(jsonOut, JSON.stringify(all, null, 1));
