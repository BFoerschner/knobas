/**
 * The rail's tree (#2735): every source a top row in the sources' order, its adapter's rows under it, folds and shut
 * sources as the reader left them, and the row picked the one whose address the page stands on.
 */
import { expect, test, vi } from "vitest";

import type { PageRail } from "../../ipc/entity";
import type { KeptStorage } from "../kept-value";
import { countText, PageRails, pickedLine, RAIL_ROWS, railBehind, railCells, RailMemory, railTree, type RailAnswer } from "./rail.svelte";
import { forgetWatch, heldToFour, unanswered } from "./watch.svelte";

const SECTION = "wasm-fixture.survey-desk";
const SOURCES = [
  { id: "a-yard", name: "Harbour yard" },
  { id: "b-quay", name: "Quay" },
];
const RAIL: PageRail = {
  rows: [
    {
      key: "lanes",
      label: "Lanes",
      tone: "err",
      path: "",
      state: { tab: ["lanes"] },
      folded: false,
      counts: [],
      rows: [
        { key: "reefer", label: "Reefer lane", tone: "info", path: "", state: { scope: ["reefer"] }, folded: false, counts: [], rows: [] },
        { key: "rail", label: "Rail lane", tone: "err", path: "", state: { scope: ["rail"] }, folded: false, counts: [], rows: [] },
      ],
    },
  ],
  counts: [],
};

function storage(): KeptStorage & { kept: Map<string, string> } {
  const kept = new Map<string, string>();
  return { kept, getItem: (key) => kept.get(key) ?? null, setItem: (key, value) => void kept.set(key, value), removeItem: (key) => void kept.delete(key) };
}

const answers = (entries: [string, RailAnswer][]) => new Map(entries);
const drawn = (tree: ReturnType<typeof railTree>) => tree.filter((one) => one.shown).map(({ line }) => (line.kind === "row" ? `${"  ".repeat(line.depth)}${line.label}` : `  (${line.text})`));

test("each source is a top row named by the reader, in the sources' order, with its own adapter's rows under it", () => {
  const memory = new RailMemory(SECTION, storage);
  const tree = railTree(SECTION, SOURCES, answers([["a-yard", { rail: RAIL, failed: null }], ["b-quay", { rail: { rows: [], counts: [] }, failed: null }]]), memory);
  expect(drawn(tree)).toEqual(["Harbour yard", "  Lanes", "    Reefer lane", "    Rail lane", "Quay"]);
  const reefer = tree.find(({ line }) => line.kind === "row" && line.label === "Reefer lane")!.line;
  expect(reefer.kind === "row" && reefer.href).toBe("#/wasm-fixture.survey-desk/a-yard?scope=reefer");
  const top = tree[0]!.line;
  expect(top.kind === "row" && [top.href, top.open]).toEqual(["#/wasm-fixture.survey-desk/a-yard", true]);
});

test("one source still has its top row, and a source whose rail failed says so under it", () => {
  const memory = new RailMemory(SECTION, storage);
  expect(drawn(railTree(SECTION, SOURCES.slice(0, 1), answers([]), memory))).toEqual(["Harbour yard"]);
  expect(drawn(railTree(SECTION, SOURCES, answers([["b-quay", { rail: null, failed: "the fixture was told to be unreachable" }]]), memory))).toEqual([
    "Harbour yard",
    "Quay",
    "  (Did not answer: the fixture was told to be unreachable)",
  ]);
});

test("a silent source keeps the rows last drawn under its top row and the line that says why; the others are untouched (#2737)", () => {
  const memory = new RailMemory(SECTION, storage);
  expect(
    drawn(
      railTree(
        SECTION,
        SOURCES,
        answers([
          ["a-yard", { rail: RAIL, failed: "the request timed out" }],
          ["b-quay", { rail: { rows: [], counts: [] }, failed: null }],
        ]),
        memory,
      ),
    ),
  ).toEqual(["Harbour yard", "  (Did not answer: the request timed out)", "  Lanes", "    Reefer lane", "    Rail lane", "Quay"]);
  // A read past its deadline and a component stopped at its memory cap: one kind of line, its why the backend's.
  const stopped = (why: string) => railTree(SECTION, SOURCES.slice(1), answers([["b-quay", { rail: null, failed: why }]]), memory)[1]!.line;
  const deadline = stopped("the external adapter \"wasm-fixture\" was stopped at its deadline of 30 s");
  const memoryCap = stopped("the external adapter \"wasm-fixture\" was stopped at its memory cap of 256 MiB");
  expect([deadline.kind, memoryCap.kind]).toEqual(["note", "note"]);
  expect(deadline.kind === "note" && deadline.text).toBe('Did not answer: the external adapter "wasm-fixture" was stopped at its deadline of 30 s');
  expect(memoryCap.kind === "note" && memoryCap.text).toBe('Did not answer: the external adapter "wasm-fixture" was stopped at its memory cap of 256 MiB');
});

test("a failed rail read keeps the rows it had, read or drawn, is silent until one answers, and no draw lands over it (#2737)", async () => {
  forgetWatch();
  const answers: ((rail: PageRail | null) => void)[] = [];
  const fails: ((error: unknown) => void)[] = [];
  const rails = new PageRails({
    pageRail: () => new Promise<PageRail | null>((resolve, reject) => (answers.push(resolve), fails.push(reject))),
    pageRailDrawn: () => Promise.resolve(RAIL),
  });
  rails.read("a", "x:desk");
  answers.shift()!(RAIL);
  fails.shift();
  await vi.waitFor(() => expect(rails.answers.get("a")?.rail).toEqual(RAIL));
  rails.read("a", "x:desk");
  answers.shift();
  fails.shift()!({ code: "unreachable", message: "the request timed out" });
  await vi.waitFor(() => expect(rails.answers.get("a")?.failed).toBe("the request timed out"));
  expect(rails.answers.get("a")?.rail, "the rows stay as last drawn").toEqual(RAIL);
  expect(rails.silent()).toEqual(["a"]);
  expect(unanswered.get("a"), "the source's health line says why").toBe("the request timed out");
  rails.draw("a", "x:desk");
  await Promise.resolve();
  await Promise.resolve();
  expect(rails.answers.get("a")?.failed, "the mirror's draw does not hide the silence").toBe("the request timed out");

  // Never read and never drawn: the line alone under its top row.
  rails.read("b", "x:desk");
  answers.shift();
  fails.shift()!({ code: "unreachable", message: "no route to host" });
  await vi.waitFor(() => expect(rails.answers.get("b")).toEqual({ rail: null, failed: "no route to host" }));
  expect(rails.silent()).toEqual(["a", "b"]);

  rails.read("a", "x:desk");
  answers.shift()!({ rows: [], counts: [] });
  fails.shift();
  await vi.waitFor(() => expect(rails.answers.get("a")?.failed).toBeNull());
  expect(rails.silent(), "answering again, the source is no longer silent").toEqual(["b"]);
  expect([...unanswered.keys()], "nor does its health line say so").toEqual(["b"]);

  // A failure a later read overtook says nothing.
  rails.read("b", "x:desk");
  rails.read("b", "x:desk");
  answers.shift();
  const stale = fails.shift()!;
  answers.shift()!({ rows: [], counts: [] });
  fails.shift();
  await vi.waitFor(() => expect(unanswered.has("b")).toBe(false));
  stale({ code: "unreachable", message: "late" });
  await Promise.resolve();
  await Promise.resolve();
  expect(unanswered.has("b")).toBe(false);
  forgetWatch();
});

test("a fold and a shut source are kept per page, across a new memory of the same page", () => {
  const kept = storage();
  const memory = new RailMemory(SECTION, () => kept);
  memory.setOpen("a-yard\u0000lanes", false);
  memory.setShut("b-quay", true);
  const again = new RailMemory(SECTION, () => kept);
  const tree = railTree(SECTION, SOURCES, answers([["a-yard", { rail: RAIL, failed: null }]]), again);
  expect(drawn(tree)).toEqual(["Harbour yard", "  Lanes", "Quay"]);
  expect(new RailMemory("other.page", () => kept).isShut("b-quay"), "another page keeps its own").toBe(false);
  again.setShut("b-quay", false);
  expect(new RailMemory(SECTION, () => kept).isShut("b-quay")).toBe(false);
});

test("a row the adapter starts folded is shut until the reader opens it", () => {
  const memory = new RailMemory(SECTION, storage);
  const folded: PageRail = { rows: [{ ...RAIL.rows[0]!, folded: true }], counts: [] };
  expect(drawn(railTree(SECTION, SOURCES.slice(0, 1), answers([["a-yard", { rail: folded, failed: null }]]), memory))).toEqual(["Harbour yard", "  Lanes"]);
  memory.setOpen("a-yard\u0000lanes", true);
  expect(drawn(railTree(SECTION, SOURCES.slice(0, 1), answers([["a-yard", { rail: folded, failed: null }]]), memory))).toHaveLength(4);
});

test("the row picked is the one whose address the page stands on, the most specific, and its fold's row when it is folded away", () => {
  const memory = new RailMemory(SECTION, storage);
  const tree = () => railTree(SECTION, SOURCES, answers([["a-yard", { rail: RAIL, failed: null }]]), memory);
  expect(pickedLine(tree(), { source: "a-yard", path: "", state: {} })).toBe("a-yard");
  expect(pickedLine(tree(), { source: "a-yard", path: "", state: { scope: ["rail"], state: ["failed"] } }), "a count's address is its row's scope").toBe(
    "a-yard\u0000lanes\u0000rail",
  );
  expect(pickedLine(tree(), { source: "a-yard", path: "", state: { tab: ["lanes"] } })).toBe("a-yard\u0000lanes");
  expect(pickedLine(tree(), { source: "b-quay", path: "", state: { scope: ["rail"] } }), "another source's scope is its own top row").toBe("b-quay");
  expect(pickedLine(tree(), { source: "a-yard", path: "transfer/x", state: {} }), "an address no row opens").toBeNull();
  memory.setOpen("a-yard\u0000lanes", false);
  expect(pickedLine(tree(), { source: "a-yard", path: "", state: { scope: ["rail"] } })).toBe("a-yard\u0000lanes");
  memory.setShut("a-yard", true);
  expect(pickedLine(tree(), { source: "a-yard", path: "", state: { scope: ["rail"] } })).toBe("a-yard");
});

test("a source's rail is cut at RAIL_ROWS rows", () => {
  const many: PageRail = { rows: Array.from({ length: RAIL_ROWS + 20 }, (_, i) => ({ key: `r${i}`, label: `Row ${i}`, tone: null, path: "", state: {}, folded: false, counts: [], rows: [] })), counts: [] };
  const tree = railTree(SECTION, SOURCES.slice(0, 1), answers([["a-yard", { rail: many, failed: null }]]), new RailMemory(SECTION, storage));
  expect(tree).toHaveLength(RAIL_ROWS + 1);
});

test("a count says up to 999, then 999+, and a zero says nothing", () => {
  expect([0, 1, 999, 1000, 52_311].map(countText)).toEqual(["", "1", "999", "999+", "999+"]);
});

test("a row's counts stand in three fixed columns, each its tone's bubble and the address it opens; more are not drawn", () => {
  const count = (tone: "info" | "warn" | "err", n: number) => ({ tone, count: n, title: `${n} ${tone}`, path: "", state: { state: [tone], scope: ["rail"] } });
  const cells = railCells(SECTION, "a-yard", [count("info", 0), count("warn", 2), count("err", 1200), count("err", 9)]);
  expect(cells.map((cell) => cell && [cell.bubble, cell.text])).toEqual([
    ["blue", ""],
    ["yellow", "2"],
    ["red", "999+"],
  ]);
  expect(cells[2]!.href).toBe("#/wasm-fixture.survey-desk/a-yard?scope=rail&state=err");
  expect(railCells(SECTION, "a-yard", [count("err", 1)]).slice(1), "a column with no count is empty, and kept").toEqual([null, null]);
});

test("a rail's reads count toward the page's four in flight per source, say whether one is out, and a tick's goes behind (#2742, #2744)", async () => {
  forgetWatch();
  const asked: [string, boolean][] = [];
  const out: (() => void)[] = [];
  const rails = new PageRails({
    pageRail: (sourceId, _page, behind) => {
      asked.push([sourceId, behind]);
      return new Promise<PageRail | null>((resolve) => out.push(() => resolve({ rows: [], counts: [] })));
    },
    pageRailDrawn: () => Promise.resolve(null),
  });
  for (let n = 0; n < 3; n++) void heldToFour("a", () => new Promise<void>(() => {}));
  rails.read("a", "x:desk", true);
  rails.read("b", "x:desk");
  expect(rails.reading("a")).toBe(true);
  expect(asked, "three page reads and the rail make four").toEqual([["a", true], ["b", false]]);
  rails.read("a", "x:desk");
  await Promise.resolve();
  expect(asked, "a fifth waits").toHaveLength(2);
  out.shift()!();
  await vi.waitFor(() => expect(asked).toHaveLength(3));
  out.shift()!();
  await vi.waitFor(() => expect(rails.reading("b")).toBe(false));
  expect(rails.reading("a"), "the second read of a is still out").toBe(true);
  forgetWatch();
});

test("a rail drawn from the mirror stands until the source answers, never over a read, and over it for a source shut (#2739)", async () => {
  const drawnRail = (n: number): PageRail => ({ rows: [], counts: [{ tone: "err", count: n, title: `${n} failed`, path: "", state: {} }] });
  let drawn = drawnRail(1);
  const answers: ((rail: PageRail | null) => void)[] = [];
  const rails = new PageRails({
    pageRail: () => new Promise<PageRail | null>((resolve) => answers.push(resolve)),
    pageRailDrawn: () => Promise.resolve(drawn),
  });
  const count = () => rails.answers.get("a")?.rail?.counts[0]?.count;
  rails.draw("a", "x:desk");
  await vi.waitFor(() => expect(count()).toBe(1));
  expect(rails.answers.get("a")?.drawn).toBe(true);

  rails.read("a", "x:desk");
  answers.shift()!(drawnRail(5));
  await vi.waitFor(() => expect(count()).toBe(5));
  drawn = drawnRail(2);
  rails.draw("a", "x:desk");
  await Promise.resolve();
  await Promise.resolve();
  expect(count(), "a draw never puts back an older sync's rail over a read").toBe(5);

  rails.draw("a", "x:desk", true);
  await vi.waitFor(() => expect(count(), "shut, the source shows its last sync's counts").toBe(2));
  expect(rails.answers.get("a")?.drawn).toBe(true);
});

test("a follow after a write reads the written source's rail in front and every other behind; a tick reads all behind (#2748)", () => {
  // ADR-0042, condition 2: the reads that show a person's write took go as a person's; the others stay the watch's own.
  expect(railBehind("follow", "yard", "yard")).toBe(false);
  expect(railBehind("follow", "harbour", "yard")).toBe(true);
  expect(railBehind("follow", "harbour", null)).toBe(true);
  expect(railBehind("tick", "yard", "yard")).toBe(true);
  expect(railBehind("press", "harbour", "yard")).toBe(false);
});
