/** The walk's step as its module keeps it (#2953): what no page over the fake reaches, rows that share an address. */
import { afterEach, expect, test } from "vitest";

import { currentWalk, forgetWalk, settleWalk, startWalk, stepWalk, type WalkRow } from "./walk.svelte";

const PAGE = "#/desk/yard";
const hashOf = (row: WalkRow) => `${PAGE}/${row.path}${row.state === undefined ? "" : `?step=${row.state["step"]![0]}`}`;
const arrive = (path: string, query = "") => {
  location.hash = `${PAGE}/${path}${query}`;
  settleWalk("desk", "yard", path, location.hash);
};

afterEach(() => {
  forgetWalk();
  history.replaceState(null, "", location.pathname + location.search);
});

test("a step to a row at the address shown is over as it is made: a tab pressed after it keeps the walk there", () => {
  const rows: WalkRow[] = [
    { key: "a", path: "load", state: { step: ["1"] } },
    { key: "b", path: "load", state: { step: ["1"] } },
    { key: "c", path: "tally" },
  ];
  startWalk({ section: "desk", source: "yard", list: PAGE, name: "Yard", rows, at: 0 }, hashOf(rows[0]!));
  arrive("load", "?step=1");
  expect(stepWalk(1, hashOf)).toBe(true);
  arrive("load", "?step=1&tab=trace");
  expect(currentWalk()?.at).toBe(1);
});
