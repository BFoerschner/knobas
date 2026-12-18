// The long transfer of the fixture's yard on the source `perf-yard` (#2868): its trace holds 527 entries over 130 passes of
// a loop, so a block takes its newest 500. `lanes.rs` starts a rail transfer every 90 s and gives one in twenty that
// course (`LOOPED`, a `Tally`), which fails in its last pass 262 s after it began. The yard keeps a transfer half an hour
// and its log past that, and one starts every half hour, so the newest that has ended is always there to open.
const EVERY = 90;
const TALLY = 14;
const ENDED = 300;

/** The key of the newest long transfer that has come to rest at `now` (ms). */
export function longTransfer(now = Date.now()) {
  let n = Math.floor((now / 1000 - ENDED) / EVERY);
  while (n % 20 !== TALLY) n--;
  return `rail-${n}`;
}

/** Picks `view` (`grid`, `at_step`, `changes`) of the fixture's page on the backend at `port`, as a press on its switch keeps it (#2863). */
export async function pickValuesView(port, view) {
  const answer = await fetch(`http://127.0.0.1:${port}/invoke`, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ cmd: "set_page_values_view", args: { page: "wasm-fixture:survey-desk", view } }),
  }).then((r) => r.json());
  if ("err" in answer) throw new Error(`set_page_values_view: ${JSON.stringify(answer.err)}`);
}
