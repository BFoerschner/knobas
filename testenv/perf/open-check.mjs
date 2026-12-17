// The open budget's check (`open.mjs --check`): each measured place and round against its line in `budget-open.json`.
//
// A place's lines may name an owner (`owed`, the Orchestra budget of spec #3047, #3048): beside the place's throttles
// (`{ "1": {...}, "owed": "<issue>: <why>" }`) for every throttle, or inside one throttle's line for that one. A place
// that misses an owed line, or errs, is listed `OWED` with its owner and fails nothing; one that met every line while
// listed as owed is listed `MET`, so the entry can go once that holds. A place the watchdog gave up on measured nothing
// and fails, owed or not.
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
 * lines to print and how many of them fail the run.
 */
export function judge(places, budget) {
  const lines = [];
  let failed = 0;
  for (const e of places) {
    // A place that failed to run measured nothing: it is never within its line.
    if (e.failedToRun) { failed++; lines.push(`OVER ${failedLine(e)}`); continue; }
    const line = budget[e.name]?.[String(e.throttle)];
    if (!line) continue;
    const owed = line.owed ?? budget[e.name].owed ?? null;
    const missed = (what) => {
      if (owed) lines.push(`OWED ${what} (${owed})`);
      else { failed++; lines.push(`OVER ${what}`); }
    };
    let any = false;
    for (const round of ROUNDS) {
      const r = e[round];
      if (!r) continue;
      const over = overs(r, line, round);
      if (over.length) { any = true; missed(`${e.throttle}x ${e.name} ${round}: ${over.join(", ")}`); }
    }
    if (e.error) { any = true; missed(`${e.throttle}x ${e.name}: ${e.error}`); }
    if (owed && !any) lines.push(`MET ${e.throttle}x ${e.name}: within its line on every round, still listed as owed (${owed})`);
  }
  return { failed, lines };
}
