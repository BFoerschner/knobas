/**
 * A watch brings the mirror up to date (#2746): the rows on screen that name an item are handed over, the item by the
 * row's own id and its state by the word of its state cell; one catch-up out per source, through the four in flight.
 */
import { afterEach, expect, test, vi } from "vitest";

import type { SourceView, TableRow, ViewBlock } from "../../ipc/entity";
import type { CaughtUp, SeenRow } from "../../ipc/sources";
import { CatchUp, keysOnScreen, seenRows } from "./catch-up";
import { forgetWatch, heldInFlight } from "./watch.svelte";

afterEach(() => forgetWatch());

const row = (key: string, entity: string | null, word: string | null): TableRow => ({
  key,
  path: null,
  ...(entity === null ? {} : { entity }),
  cells: [{ type: "key", key, second: null }, word === null ? null : { type: "state", word, tone: "info" }],
});

function table(rows: TableRow[], stateColumn = true): ViewBlock {
  return {
    type: "table",
    columns: [
      { label: "Transfer", kind: "key", width: null },
      { label: "", kind: stateColumn ? "state" : "text", width: null },
    ],
    rows,
    empty: "None.",
    no_match: null,
  } as ViewBlock;
}

const view = (...blocks: ViewBlock[]): SourceView => ({ sections: [{ id: "s", title: "S", count: null, deferred: false, blocks }], actions: [] }) as SourceView;

test("a row on screen that names an item is handed over with the word its state cell shows", () => {
  const answer = view(
    table([row("t1", "y:t1", "running"), row("t2", null, "done"), row("t3", "y:t3", null), row("t4", "y:t4", "failed"), row("t5", "y:t1", "done")]),
    table([row("t9", "y:t9", "waiting")], false),
  );
  expect(seenRows(answer, new Set(["t1", "t2", "t3", "t5", "t9"]))).toEqual([
    { entity: "y:t1", state: "running" },
    // A row with no state cell is judged only by whether the mirror holds its item.
    { entity: "y:t3", state: null },
    // A table with no state column: no state either.
    { entity: "y:t9", state: null },
  ]);
});

test("a table an arrangement holds hands over its rows on screen too (#2731)", () => {
  const answer = view({
    type: "side_panel",
    width: null,
    panel: { type: "facts", facts: [] },
    main: { type: "stack", blocks: [{ type: "columns", columns: [{ width: null, block: table([row("t1", "y:t1", "running")]) }] }] },
  } as ViewBlock);
  expect(seenRows(answer, new Set(["t1"]))).toEqual([{ entity: "y:t1", state: "running" }]);
});

test("a row off screen, or one read past the mirror, is left out", () => {
  // Rows read past the mirror (#2747) are not the answer's: a key the answer does not list names nothing.
  expect(seenRows(view(table([row("t1", "y:t1", "running")])), new Set(["t2", "old-1"]))).toEqual([]);
  const deferred = { sections: [{ id: "s", title: "S", count: null, deferred: true, blocks: [table([row("t1", "y:t1", "running")])] }], actions: [] } as unknown as SourceView;
  expect(seenRows(deferred, new Set(["t1"])), "a deferred section is not drawn").toEqual([]);
});

test("the keys on screen are the drawn rows inside the scroller's view", () => {
  document.body.innerHTML = `<section class="tf-scroller"><div class="root"><div class="tf-vt-body">
      <div class="tf-vt-row" data-key="above"></div><div class="tf-vt-row" data-key="in"></div><div class="tf-vt-row" data-key="below"></div>
    </div></div></section>`;
  const box = (top: number, height: number) => new DOMRect(0, top, 600, height);
  const boxes: Record<string, DOMRect> = { above: box(-100, 40), in: box(120, 40), below: box(900, 40) };
  const scroller = document.querySelector(".tf-scroller")!;
  vi.spyOn(scroller, "getBoundingClientRect").mockReturnValue(box(100, 500));
  for (const el of document.querySelectorAll<HTMLElement>(".tf-vt-row")) vi.spyOn(el, "getBoundingClientRect").mockReturnValue(boxes[el.dataset["key"]!]!);
  expect([...keysOnScreen(document.querySelector(".root")!)]).toEqual(["in"]);
  document.body.innerHTML = "";
});

test("one catch-up is out per source at a time, and a failed one is only a failed read", async () => {
  const asked: SeenRow[][] = [];
  const answers: ((caught: CaughtUp) => void)[] = [];
  let fail = false;
  const catchUp = new CatchUp({
    pageCatchUp: (_source, _page, rows) => {
      asked.push(rows);
      if (fail) return Promise.reject(new Error("unreachable"));
      return new Promise((resolve) => answers.push(resolve));
    },
  });
  const rows = [{ entity: "y:t1", state: "running" }];
  expect(await catchUp.after("y", "x:desk", []), "no row, nothing asked").toBeNull();
  const first = catchUp.after("y", "x:desk", rows);
  expect(await catchUp.after("y", "x:desk", rows), "the last one still out").toBeNull();
  void catchUp.after("z", "x:desk", rows);
  expect(asked).toHaveLength(2);
  answers.shift()!({ asked: ["y:t1"], run_in_flight: false });
  expect(await first).toEqual({ asked: ["y:t1"], run_in_flight: false });
  fail = true;
  expect(await catchUp.after("y", "x:desk", rows)).toBeNull();
  fail = false;
  void catchUp.after("y", "x:desk", rows);
  expect(asked, "tried again at the next read").toHaveLength(4);
});

test("a catch-up is one of the source's four in flight", async () => {
  const held: (() => void)[] = [];
  for (let n = 0; n < 4; n++) void heldInFlight("y", () => new Promise<void>((resolve) => held.push(resolve)));
  const asked = vi.fn(() => Promise.resolve({ asked: [], run_in_flight: false }));
  void new CatchUp({ pageCatchUp: asked }).after("y", "x:desk", [{ entity: "y:t1", state: null }]);
  await Promise.resolve();
  expect(asked, "a fifth waits").not.toHaveBeenCalled();
  held.shift()!();
  await vi.waitFor(() => expect(asked).toHaveBeenCalledOnce());
});

test("a side panel's table rows scrolled out of the panel are not on screen, though the page shows the panel (#2773)", () => {
  document.body.innerHTML = `<section class="tf-scroller"><div class="root"><div class="tf-bside-panel"><div class="tf-vt-body">
      <div class="tf-vt-row" data-key="panel-in"></div><div class="tf-vt-row" data-key="panel-out"></div>
    </div></div><div class="tf-vt-body"><div class="tf-vt-row" data-key="main"></div></div></div></section>`;
  const box = (top: number, height: number) => new DOMRect(0, top, 600, height);
  const boxes: Record<string, DOMRect> = { "panel-in": box(120, 40), "panel-out": box(400, 40), main: box(400, 40) };
  vi.spyOn(document.querySelector(".tf-scroller")!, "getBoundingClientRect").mockReturnValue(box(100, 500));
  const panel = document.querySelector<HTMLElement>(".tf-bside-panel")!;
  vi.spyOn(panel, "getBoundingClientRect").mockReturnValue(box(100, 200));
  Object.defineProperty(panel, "scrollHeight", { value: 2000 });
  Object.defineProperty(panel, "clientHeight", { value: 200 });
  for (const el of document.querySelectorAll<HTMLElement>(".tf-vt-row")) vi.spyOn(el, "getBoundingClientRect").mockReturnValue(boxes[el.dataset["key"]!]!);
  expect([...keysOnScreen(document.querySelector(".root")!)].sort()).toEqual(["main", "panel-in"]);
  document.body.innerHTML = "";
});
