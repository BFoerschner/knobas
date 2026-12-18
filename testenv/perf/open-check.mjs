// The open budget's check (`open.mjs --check`): each measured place and round against its line in `budget-open.json`.
//
// A place's lines may name an owner (`owed`, the Orchestra budget of spec #3047, #3048): beside the place's throttles
// (`{ "1": {...}, "owed": "<issue>: <why>" }`) for every throttle, or inside one throttle's line for that one. A place
// that misses an owed line, or errs, is listed `OWED` with its owner and fails nothing; one that met every line while
// listed as owed is listed `MET`, so the entry can go once that holds. `owedRounds` beside an `owed` names the rounds it
// owes (`["first"]`: the first open, which draws; the return, painted from what the page kept, is still held); without
// it every round, and an error, is owed. A place the watchdog gave up on measured nothing and fails, owed or not.
// `lined` (the Orchestra lines, whose every place has a line at 1x, 4x and 6x): a place measured at a throttle its lines
// do not hold fails too, so a place added to the set, or run at another throttle, is never passed unjudged.
//
//   node testenv/perf/open-check.mjs <open.json> [--lines orchestra] [--budget budget-open.json]
//
// judges a run's results again against the lines as they stand, as `open.mjs --check` does at a run's end; with
// `--lines orchestra` it is `lined`.
import { readFileSync } from "node:fs";
import { pathToFileURL } from "node:url";
import { failedLine } from "./cdp.mjs";

const ROUNDS = ["first", "return", "late", "synced"];

/** What is over `line` in one round's result `r`: a list of reasons, empty when it is within. */
function overs(r, line, round) {
  const over = [];
  // An inner page's first open may be a read knobas never made, which only the forge answers: its own line.
  const useful = round === "first" && line.firstUsefulMs !== undefined ? line.firstUsefulMs : line.usefulMs;
  if (r.usefulMs === null) over.push("never useful");
  // The frame that shows the rows, drawn: its own line where a place has one (a big folder).
  else if (line.drawnMs !== undefined && r.drawnMs > (round === "first" && line.firstDrawnMs !== undefined ? line.firstDrawnMs : line.drawnMs)) over.push(`drawn ${r.drawnMs} ms`);
  else if (useful !== undefined && r.usefulMs > useful) over.push(`useful ${r.usefulMs} > ${useful} ms`);
  if (line.settledMs !== undefined && r.settledMs > line.settledMs) over.push(`settled ${r.settledMs} > ${line.settledMs} ms`);
  if (r.moved > (line.moved ?? 0)) over.push(`${r.moved} rows moved`);
  return over;
}

/**
 * Judges a run's `places` (open.mjs's results) against `budget` (one set of lines of `budget-open.json`). Returns the
 * lines to print and how many of them fail the run. `lined`: a place with no line at its throttle fails.
 */
export function judge(places, budget, { lined = false } = {}) {
  const lines = [];
  let failed = 0;
  for (const e of places) {
    // A place that failed to run measured nothing: it is never within its line.
    if (e.failedToRun) { failed++; lines.push(`OVER ${failedLine(e)}`); continue; }
    const line = budget[e.name]?.[String(e.throttle)];
    if (!line) {
      if (lined) { failed++; lines.push(`OVER ${e.throttle}x ${e.name}: no line at this throttle`); }
      continue;
    }
    const owner = line.owed !== undefined ? line : budget[e.name].owed !== undefined ? budget[e.name] : null;
    const owed = owner?.owed ?? null;
    const owes = (round) => owed !== null && (round === null ? !owner.owedRounds : !owner.owedRounds || owner.owedRounds.includes(round));
    const missed = (what, round) => {
      if (owes(round)) lines.push(`OWED ${what} (${owed})`);
      else { failed++; lines.push(`OVER ${what}`); }
    };
    let any = false;
    for (const round of ROUNDS) {
      const r = e[round];
      if (!r) continue;
      const over = overs(r, line, round);
      if (over.length) { any = true; missed(`${e.throttle}x ${e.name} ${round}: ${over.join(", ")}`, round); }
    }
    if (e.error) { any = true; missed(`${e.throttle}x ${e.name}: ${e.error}`, null); }
    if (owed && !any) lines.push(`MET ${e.throttle}x ${e.name}: within its line on every round, still listed as owed (${owed})`);
  }
  return { failed, lines };
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) {
  const args = process.argv.slice(2);
  const opt = (name, fallback) => { const i = args.indexOf(name); return i >= 0 ? args[i + 1] : fallback; };
  if (!args[0] || args[0].startsWith("--")) { console.log("open-check: <open.json> [--lines orchestra] [--budget budget-open.json]"); process.exit(2); }
  const set = opt("--lines", "real");
  const budget = JSON.parse(readFileSync(opt("--budget", new URL("./budget-open.json", import.meta.url)), "utf8"))[set] ?? {};
  const { failed, lines } = judge(JSON.parse(readFileSync(args[0], "utf8")).places, budget, { lined: set === "orchestra" });
  for (const l of lines) console.log(l);
  console.log(failed ? `open budget: ${failed} over` : "open budget: every open within its line or owed");
  process.exit(failed ? 1 : 0);
}
