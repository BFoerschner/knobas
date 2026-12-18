// The Orchestra adapter's mirror sample multiplied to a real server's counts (spec #3047, #3048), for
// `just open-budget --orchestra`: a mirror the size of the server the sample was taken from, so every kind passes the
// 1,000 records a page draw is handed.
//
//   node testenv/perf/orchestra-mirror.mjs <sample dir> <out dir> [--step-hours 6]
//
// Reads the sample's `*.jsonl` files and its `counts.json` (`items`: the server's count of each kind) and writes one
// `<kind>.jsonl` a kind into <out dir>, which `knobas-app live-sources apply --mirror-sample` reads as the sample itself.
// A kind the sample holds whole (scenarios, channels, timers, health checks, scenario files) is written as it is. A kind
// it holds one in a hundred of (processes, traces, messages) is written as the sample's items, then copy 1 of each, copy
// 2, ... until the server's count is reached. A copy is the original with new ids and older times:
//
// - every process id (`P:<18>/<4>`, `V:ORC_<15>_<15>`), message id (`memory|persistent|ptree:ORC<15>/<7>`) and uuid in
//   it is replaced by one of the same form, the same one wherever it stands in copy k, so copy k of a trace names copy k
//   of its process, and a trace's `started process` copy k's child. A uuid that a kind written whole holds (a scenario's
//   key, a channel's) is kept, so a copy belongs to the same scenario;
// - every time in it (`YYYY-MM-DDTHH:MM:SS`, any fraction or zone after it) is moved back k * `--step-hours`;
// - a process copy whose trace copy is not written keeps no trace (`trace_kept: false`), and names only the message
//   copies that are written: the server keeps a trace for some 60 % of its processes, the sample for nearly all.
//
// The sample is demo data (its README): the copies certify nothing about Orchestra or the adapter, they are its volume.
import { createHash } from "node:crypto";
import { closeSync, mkdirSync, openSync, readFileSync, readdirSync, writeSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

const UUID = /[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/g;
/** A process id, a message id or a uuid: what a copy replaces. */
const TOKEN = /\b(?:[PV]:(?:\d{18}\/\d{4}|ORC_\d{15}_\d{15})|(?:memory|persistent|ptree):ORC\d{15}\/\d{7}|[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})\b/g;
const TIME = /\b(\d{4})-(\d{2})-(\d{2})T(\d{2}):(\d{2}):(\d{2})/g;
const two = (n) => String(n).padStart(2, "0");

/**
 * Writes the multiplied mirror of `sampleDir` into `outDir` and returns how many items of each kind it wrote.
 * `stepHours`: how far back each copy's times move, per copy.
 */
export function multiply(sampleDir, outDir, { stepHours = 6 } = {}) {
  const target = JSON.parse(readFileSync(join(sampleDir, "counts.json"), "utf8")).items;
  const kinds = readdirSync(sampleDir).filter((f) => f.endsWith(".jsonl")).map((f) => f.slice(0, -".jsonl".length)).sort();
  const lines = Object.fromEntries(kinds.map((k) => [k, readFileSync(join(sampleDir, `${k}.jsonl`), "utf8").split("\n").filter((l) => l.trim() !== "")]));
  const copied = (k) => (target[k] ?? 0) > lines[k].length;
  // A uuid a kind written whole holds is that item's (a scenario's key): a copy keeps it.
  const kept = new Set();
  for (const k of kinds.filter((k) => !copied(k))) for (const l of lines[k]) for (const u of l.match(UUID) ?? []) kept.add(u);

  // Copy k's id for `token`: the same form, its digits (a uuid's hex digits) drawn from a hash, never an id already used.
  const ids = new Map();
  const used = new Set();
  for (const k of kinds) for (const l of lines[k]) for (const t of l.match(TOKEN) ?? []) used.add(t);
  const idOf = (token, copy) => {
    const key = `${copy}|${token}`;
    let id = ids.get(key);
    if (id !== undefined) return id;
    const hex = token.length === 36 && token[8] === "-";
    for (let salt = 0; id === undefined || used.has(id); salt++) {
      const h = createHash("sha256").update(`${key}|${salt}`).digest("hex");
      let i = 0;
      id = token.replace(hex ? /[0-9a-f]/g : /\d/g, () => (hex ? h[i++ % 64] : String(parseInt(h[i++ % 64], 16) % 10)));
    }
    used.add(id);
    ids.set(key, id);
    return id;
  };
  const back = (copy) => (text) =>
    text.replace(TIME, (_, y, mo, d, h, mi, s) => {
      const t = new Date(Date.UTC(+y, +mo - 1, +d, +h, +mi, +s) - copy * stepHours * 3600000);
      return `${t.getUTCFullYear()}-${two(t.getUTCMonth() + 1)}-${two(t.getUTCDate())}T${two(t.getUTCHours())}:${two(t.getUTCMinutes())}:${two(t.getUTCSeconds())}`;
    });
  const copyOf = (line, copy) => back(copy)(line.replace(TOKEN, (t) => (kept.has(t) ? t : idOf(t, copy))));

  // Which copies of each kind are written: the originals, then whole copies, then the first items of one more.
  const plan = Object.fromEntries(kinds.map((k) => {
    const n = lines[k].length;
    const want = copied(k) ? target[k] : n;
    return [k, Array.from({ length: want }, (_, i) => ({ copy: Math.floor(i / n), line: lines[k][i % n] }))];
  }));
  const entity = (l) => JSON.parse(l).entity;
  const written = new Set();
  for (const k of kinds) for (const { copy, line } of plan[k]) written.add(copy === 0 ? entity(line) : entity(copyOf(line, copy)));

  mkdirSync(outDir, { recursive: true });
  const counts = {};
  for (const k of kinds) {
    const fd = openSync(join(outDir, `${k}.jsonl`), "w");
    try {
      for (const { copy, line } of plan[k]) {
        let out = copy === 0 ? line : copyOf(line, copy);
        if (copy > 0 && k === "process") {
          const item = JSON.parse(out);
          const knobas = item.payload?.knobas;
          if (knobas) {
            if (Array.isArray(knobas.messages)) knobas.messages = knobas.messages.filter((m) => written.has(`message:${m}`));
            if ("trace_kept" in knobas && !written.has(`trace:${item.entity}`)) knobas.trace_kept = false;
            out = JSON.stringify(item);
          }
        }
        writeSync(fd, `${out}\n`);
      }
    } finally {
      closeSync(fd);
    }
    counts[k] = plan[k].length;
  }
  return counts;
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) {
  const args = process.argv.slice(2);
  const [sample, out] = args.filter((a, i) => !a.startsWith("--") && !args[i - 1]?.startsWith("--"));
  if (!sample || !out) { console.log("orchestra-mirror: <sample dir> <out dir> [--step-hours 6]"); process.exit(2); }
  const i = args.indexOf("--step-hours");
  const counts = multiply(sample, out, { stepHours: i >= 0 ? Number(args[i + 1]) : 6 });
  console.log(`orchestra-mirror: ${Object.entries(counts).map(([k, n]) => `${n} ${k}`).join(", ")} in ${out}`);
}
