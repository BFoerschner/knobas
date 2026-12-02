/**
 * A new answer lands over what is drawn (#2730): what did not change stays the object it was, so nothing drawn from
 * it is drawn again; what changed is the new answer's.
 */
import { expect, test, vi } from "vitest";

import type { PageAddress, ShownView, SourceView, TableRow, ViewAction, ViewBlock } from "../../ipc/entity";
import { heldBlock, landOver, PageReads } from "./reads.svelte";
import { FROM_SYNC } from "./from-sync";

const text = (words: string): ViewBlock => ({ type: "text", text: words, markdown: false });
const view = (...sections: [string, ViewBlock[]][]): SourceView => ({
  sections: sections.map(([id, blocks]) => ({ id, title: id, count: null, deferred: false, blocks })),
  actions: [],
});

test("a read says each block of its answer once, and a block drawn is not said again (#2755)", () => {
  const big = (n: number): ViewBlock => ({ type: "text", text: `${"x".repeat(10_000)}${n}`, markdown: false });
  const first = landOver(null, view(["page", [big(1), text("a")]]));
  const stringify = vi.spyOn(JSON, "stringify");
  /** How many big blocks' worth of text the landing said, all told. */
  const saidBlocks = () => stringify.mock.results.reduce((all, one) => all + String(one.value ?? "").length, 0) / 10_000;
  try {
    const second = landOver(first, view(["page", [big(1), text("a")]]));
    expect(second, "nothing changed: what is drawn stays").toBe(first);
    expect(Math.round(saidBlocks()), "the drawn block and the answer's, once each").toBe(2);
    stringify.mockClear();
    landOver(second, view(["page", [big(2), text("a")]]));
    expect(Math.round(saidBlocks()), "the drawn block was said already: the answer's alone").toBe(1);
  } finally {
    stringify.mockRestore();
  }
});

test("an unchanged section and an unchanged block keep their objects; a changed one is the new answer's", () => {
  const drawn = view(["head", [text("a"), text("b")]], ["body", [text("c")]]);
  const next = view(["head", [text("a"), text("B")]], ["body", [text("c")]], ["more", [text("d")]]);
  const landed = landOver(drawn, next);
  expect(landed).toEqual(next);
  expect(landed.sections[1]).toBe(drawn.sections[1]);
  expect(landed.sections[0]!.blocks[0]).toBe(drawn.sections[0]!.blocks[0]);
  expect(landed.sections[0]!.blocks[1]).toBe(next.sections[0]!.blocks[1]);
  expect(landed.sections[2]).toBe(next.sections[2]);
});

test("a table whose rows changed keeps each unchanged row as the drawn row's own object, wherever it stands (#2771)", () => {
  const row = (key: string, word: string): TableRow => ({ key, cells: [{ type: "text", text: word }], path: `t/${key}` });
  const table = (rows: TableRow[]): ViewBlock => ({ type: "table", columns: [{ label: "Word", kind: "text", width: null }], rows, empty: "None.", no_match: null });
  const drawn = view(["page", [table([row("a", "one"), row("b", "two"), row("c", "three")])]]);
  // The answer as the bridge hands it: every object new, one row changed, one joined above, the rest the same words.
  const next = view(["page", [table([row("new", "zero"), row("a", "one"), row("b", "TWO"), row("c", "three")])]]);
  const landed = landOver(drawn, next);
  expect(landed).toEqual(next);
  const [was, is] = [drawn, landed].map((one) => (one.sections[0]!.blocks[0] as Extract<ViewBlock, { type: "table" }>).rows);
  expect(is![1], "row a, unchanged, below a new row").toBe(was![0]);
  expect(is![3], "row c, unchanged").toBe(was![2]);
  expect(is![2], "row b changed: the answer's").not.toBe(was![1]);
  expect(is![0], "the new row is the answer's").toBe((next.sections[0]!.blocks[0] as Extract<ViewBlock, { type: "table" }>).rows[0]);
});

test("a table whose rows are all unchanged, in new objects, is the drawn block (#2771)", () => {
  const table = (columns: string): ViewBlock => ({
    type: "table",
    columns: [{ label: columns, kind: "text", width: null }],
    rows: [{ key: "a", cells: [{ type: "text", text: "one" }], path: null }],
    empty: "None.",
    no_match: null,
  });
  const drawn = view(["page", [table("Word")]]);
  expect(landOver(drawn, view(["page", [table("Word")]]))).toBe(drawn);
  const renamed = landOver(drawn, view(["page", [table("Name")]]));
  expect(renamed.sections[0]!.blocks[0], "a column renamed is a changed table").not.toBe(drawn.sections[0]!.blocks[0]);
  expect((renamed.sections[0]!.blocks[0] as Extract<ViewBlock, { type: "table" }>).columns[0]!.label).toBe("Name");
});

test("a table whose last row left lands without it, its other rows the drawn ones (#2771)", () => {
  const row = (key: string): TableRow => ({ key, cells: [{ type: "text", text: key }], path: null });
  const table = (keys: string[]): ViewBlock => ({ type: "table", columns: [{ label: "Word", kind: "text", width: null }], rows: keys.map(row), empty: "None.", no_match: null });
  const drawn = view(["page", [table(["a", "b", "c"])]]);
  const landed = landOver(drawn, view(["page", [table(["a", "b"])]]));
  const rows = (one: SourceView) => (one.sections[0]!.blocks[0] as Extract<ViewBlock, { type: "table" }>).rows;
  expect(rows(landed).map((one) => one.key)).toEqual(["a", "b"]);
  expect(rows(landed)[1]).toBe(rows(drawn)[1]);
});

test("a table inside an arrangement lands row by row as one at the top does, said once and not whole first (#2773, S2)", () => {
  const row = (key: string, word: string): TableRow => ({ key, cells: [{ type: "text", text: `${word}${"x".repeat(100)}` }], path: null });
  const table = (rows: TableRow[]): ViewBlock => ({ type: "table", columns: [{ label: "Word", kind: "text", width: null }], rows, empty: "None.", no_match: null });
  const keys = Array.from({ length: 100 }, (_, n) => `k${n}`);
  const arranged = (changed: string): SourceView =>
    view(["page", [{ type: "side_panel", width: null, panel: text("Lanes"), main: { type: "stack", blocks: [text("Yard"), table(keys.map((key) => row(key, key === changed ? "NEW" : "old")))] } }]]);
  const drawn = landOver(null, arranged(""));
  const whole = JSON.stringify(drawn).length;
  const stringify = vi.spyOn(JSON, "stringify");
  /** How many answers' worth of text the landing said, all told. */
  const saidTables = () => stringify.mock.results.reduce((all, one) => all + String(one.value ?? "").length, 0) / whole;
  try {
    const landed = landOver(drawn, arranged("k5"));
    // The drawn rows and the answer's, each once; said whole first, the arrangement and then each row, it was four.
    expect(saidTables(), "each row of either answer said once").toBeLessThan(2.5);
    const rows = (one: SourceView) => ((one.sections[0]!.blocks[0] as Extract<ViewBlock, { type: "side_panel" }>).main as Extract<ViewBlock, { type: "stack" }>).blocks[1] as Extract<ViewBlock, { type: "table" }>;
    expect(rows(landed).rows[4], "an unchanged row is the drawn one").toBe(rows(drawn).rows[4]);
    expect(rows(landed).rows[5]!.cells[0], "the changed row is the answer's").toEqual({ type: "text", text: `NEW${"x".repeat(100)}` });
    stringify.mockClear();
    const again = landOver(landed, arranged("k5"));
    expect(again, "unchanged in new objects: the drawn view, arrangement and all").toBe(landed);
    expect(saidTables(), "the answer's rows said once, the drawn ones already said").toBeLessThan(1.5);
  } finally {
    stringify.mockRestore();
  }
});

test("the same answer again is what is drawn; with nothing drawn it is the new one", () => {
  const drawn = view(["head", [text("a")]]);
  expect(landOver(drawn, view(["head", [text("a")]]))).toBe(drawn);
  const next = view(["head", [text("a")]]);
  expect(landOver(null, next)).toBe(next);
});

test("a page hidden before its held answer landed asks for it again when shown on the same address", async () => {
  const address: PageAddress = { page: "x:desk", path: "", state: {} };
  const held: ShownView = { ...view(["head", [text("held")]]), held_at: "2026-12-01T10:00:00Z" };
  let answer: (shown: ShownView | null) => void = () => {};
  const pageHeld = vi.fn(() => new Promise<ShownView | null>((resolve) => (answer = resolve)));
  const reads = new PageReads({ pageView: () => new Promise<SourceView | null>(() => {}), pageHeld });
  reads.read("a", address);
  // Hidden: the effect's cleanup lets nothing under way land.
  reads.stop();
  answer(held);
  await Promise.resolve();
  expect(reads.view).toBeNull();
  reads.read("a", address);
  expect(pageHeld).toHaveBeenCalledTimes(2);
  answer(held);
  await vi.waitFor(() => expect(reads.view).not.toBeNull());
  expect(reads.heldAt).toBe("2026-12-01T10:00:00Z");
});

test("a held answer that lands with the source's answer already in hand is not drawn under it (#2775)", async () => {
  const address: PageAddress = { page: "x:desk", path: "", state: {} };
  const held: ShownView = { ...view(["page", [text("held twenty minutes ago")]]), held_at: "2026-12-01T10:00:00Z" };
  const now = view(["page", [text("now")]]);
  // Both reads answered at once, as a page's two reads to a backend that holds both are: the held one in this task, the
  // source's in the next, already queued when the held one lands (each answer comes in a task of its own).
  const reads = new PageReads({
    pageView: () => new Promise<SourceView | null>((resolve) => setTimeout(() => resolve(now), 0)),
    pageHeld: () => Promise.resolve(held),
  });
  // Every answer the page is handed to draw.
  const drawn = vi.spyOn(reads, "view", "set");
  await expect(reads.read("a", address)).resolves.toBe("answered");
  // Long enough for a held answer put off to a later task to land, had it been drawn.
  await new Promise((resolve) => setTimeout(resolve, 20));
  expect(reads.view, "the source's answer is drawn").toEqual(now);
  expect(reads.heldAt).toBeNull();
  expect(
    drawn.mock.calls.some(([one]) => one?.sections[0]?.blocks[0] === held.sections[0]!.blocks[0]),
    "the held answer, older than what is in hand, never drew: a landing over it would redraw what changed since",
  ).toBe(false);
});

test("a held answer that lands after the source failed draws under the failure (#2775, ADR-0042)", async () => {
  const address: PageAddress = { page: "x:desk", path: "", state: {} };
  const held: ShownView = { ...view(["page", [text("held")]]), held_at: "2026-12-01T10:00:00Z" };
  // The source fails in the task after the held answer comes, before the held answer is drawn a task later: a source
  // the backend fails at once, an unreachable one, must still show what knobas last read.
  const reads = new PageReads({
    pageView: () => new Promise<SourceView | null>((_, reject) => setTimeout(() => reject({ code: "unreachable", message: "down" }), 0)),
    pageHeld: () => Promise.resolve(held),
  });
  await expect(reads.read("a", address)).resolves.toBe("failed");
  await vi.waitFor(() => expect(reads.view?.sections[0]?.blocks[0], "the held answer draws all the same").toEqual(text("held")), {
    timeout: 100,
  });
  expect(reads.failed, "and the held line says the failure").not.toBeNull();
  expect(reads.heldAt).toBe("2026-12-01T10:00:00Z");
});

test("a page drawn ahead of its press draws its held answer in the task it lands: no source answer to give way to (#2775)", async () => {
  const address: PageAddress = { page: "x:desk", path: "", state: {} };
  const held: ShownView = { ...view(["page", [text("held")]]), held_at: "2026-12-01T10:00:00Z" };
  const reads = new PageReads({ pageView: () => new Promise<SourceView | null>(() => {}), pageHeld: () => Promise.resolve(held) });
  reads.draw("a", address);
  // Microtasks only: no timer runs, so a held answer put off to a later task has not drawn.
  for (let i = 0; i < 5; i++) await Promise.resolve();
  expect(reads.view?.sections[0]?.blocks[0]).toEqual(text("held"));
});

test("a held answer still draws at once while the source has not answered", async () => {
  const address: PageAddress = { page: "x:desk", path: "", state: {} };
  const held: ShownView = { ...view(["page", [text("held")]]), held_at: "2026-12-01T10:00:00Z" };
  const reads = new PageReads({ pageView: () => new Promise<SourceView | null>(() => {}), pageHeld: () => Promise.resolve(held) });
  void reads.read("a", address);
  await vi.waitFor(() => expect(reads.view?.sections[0]?.blocks[0]).toEqual(text("held")), { timeout: 100 });
  expect(reads.heldAt).toBe("2026-12-01T10:00:00Z");
});

test("a press that changes only the view state keeps what is drawn until the new address's answer lands (#2734)", async () => {
  const at = (state: PageAddress["state"]): PageAddress => ({ page: "x:desk", path: "", state });
  const answers: { resolve: (view: SourceView | null) => void; reject: (error: unknown) => void }[] = [];
  const held: ((shown: ShownView | null) => void)[] = [];
  const reads = new PageReads({
    pageView: () => new Promise<SourceView | null>((resolve, reject) => answers.push({ resolve, reject })),
    pageHeld: () => new Promise<ShownView | null>((resolve) => held.push(resolve)),
  });
  reads.read("a", at({}));
  held.shift()!(null);
  answers.shift()!.resolve(view(["head", [text("all")]]));
  await vi.waitFor(() => expect(reads.drawn).toBe(JSON.stringify(["a", at({})])));
  const all = reads.view;

  reads.read("a", at({ state: ["failed"] }));
  expect(reads.view, "the filter bar and the table stay while the narrowed answer is read").toBe(all);
  expect(reads.drawn, "what is drawn is still the other address's").toBe(JSON.stringify(["a", at({})]));
  held.shift()!({ ...view(["head", [text("held")]]), held_at: "2026-12-01T10:00:00Z" });
  await vi.waitFor(() => expect(reads.heldAt).toBe("2026-12-01T10:00:00Z"));
  expect(reads.drawn, "a held answer of the new address lands over the other's").toBe(JSON.stringify(["a", at({ state: ["failed"] })]));
  answers.shift()!.resolve(view(["head", [text("failed")]]));
  await vi.waitFor(() => expect(reads.heldAt).toBeNull());

  reads.read("a", at({ state: ["waiting"] }));
  held.shift()!(null);
  answers.shift()!.reject({ code: "unreachable", message: "down" });
  await vi.waitFor(() => expect(reads.failed).not.toBeNull());
  expect(reads.view, "a failure draws no other address's answer").toBeNull();

  reads.read("a", { page: "x:desk", path: "elsewhere", state: {} });
  expect(reads.view, "another path starts blank").toBeNull();
});

test("a held answer kept under a press keeps its held line while the new address is read (#2734)", async () => {
  const at = (state: PageAddress["state"]): PageAddress => ({ page: "x:desk", path: "", state });
  const held: ((shown: ShownView | null) => void)[] = [];
  const reads = new PageReads({
    pageView: () => new Promise<SourceView | null>(() => {}),
    pageHeld: () => new Promise<ShownView | null>((resolve) => held.push(resolve)),
  });
  reads.read("a", at({}));
  held.shift()!({ ...view(["head", [text("all")]]), held_at: "2026-12-01T10:00:00Z" });
  await vi.waitFor(() => expect(reads.heldAt).toBe("2026-12-01T10:00:00Z"));

  reads.read("a", at({ state: ["failed"] }));
  expect(reads.view, "the held answer stays drawn").not.toBeNull();
  expect(reads.heldAt, "and says from when, as it did: what is drawn is no newer").toBe("2026-12-01T10:00:00Z");
  held.shift()!(null);

  reads.read("a", { page: "x:desk", path: "elsewhere", state: {} });
  expect(reads.heldAt, "another path starts blank, with no line").toBeNull();
});

test("a section that holds unsaved input stays as drawn while the rest of the answer lands (#2742)", () => {
  const drawn = view(["form", [text("typed into")]], ["body", [text("c")]]);
  const next = view(["form", [text("read again")]], ["body", [text("C")]]);
  const landed = landOver(drawn, next, new Set(["form"]));
  expect(landed.sections[0]).toBe(drawn.sections[0]);
  expect(landed.sections[1]).toEqual(next.sections[1]);
});

test("a block that holds unsaved input stays as drawn while the rest of its section lands", () => {
  const drawn = view(["page", [text("search: typed"), text("rows 1")]]);
  const next = view(["page", [text("search: asked"), text("rows 2")]]);
  const landed = landOver(drawn, next, new Set([heldBlock("page", 0)]));
  expect(landed.sections[0]!.blocks[0]).toBe(drawn.sections[0]!.blocks[0]);
  expect(landed.sections[0]!.blocks[1]).toEqual(text("rows 2"));
});

test("inside an arrangement, the block that holds unsaved input stays as drawn while the blocks beside it land (#2731)", () => {
  const arranged = (search: string, rows: string, side: string): ViewBlock => ({
    type: "side_panel",
    width: null,
    panel: text(side),
    main: { type: "stack", blocks: [text(search), text(rows)] },
  });
  const drawn = view(["page", [arranged("search: typed", "rows 1", "lanes")]]);
  const next = view(["page", [arranged("search: asked", "rows 2", "lanes")]]);
  const landed = landOver(drawn, next, new Set([heldBlock("page", 0, 1, 0)]));
  const shown = landed.sections[0]!.blocks[0] as Extract<ViewBlock, { type: "side_panel" }>;
  const was = drawn.sections[0]!.blocks[0] as Extract<ViewBlock, { type: "side_panel" }>;
  const main = shown.main as Extract<ViewBlock, { type: "stack" }>;
  expect(main.blocks[0], "the search the reader types in").toBe((was.main as Extract<ViewBlock, { type: "stack" }>).blocks[0]);
  expect(main.blocks[1], "the rows beside it land").toEqual(text("rows 2"));
  expect(shown.panel, "an unchanged block keeps its object").toBe(was.panel);
});

test("an arrangement that holds unsaved input stays whole when the answer gives it another shape (#2731)", () => {
  const stack: ViewBlock = { type: "stack", blocks: [text("search: typed"), text("rows 1")] };
  const columns: ViewBlock = { type: "columns", columns: [{ width: null, block: text("search: asked") }, { width: null, block: text("rows 2") }] };
  const drawn = view(["page", [{ type: "side_panel", width: null, panel: text("lanes"), main: stack }, text("tail 1")]]);
  const next = view(["page", [{ type: "side_panel", width: null, panel: text("lanes"), main: columns }, text("tail 2")]]);
  const landed = landOver(drawn, next, new Set([heldBlock("page", 0, 1, 0)]));
  const shown = landed.sections[0]!.blocks[0] as Extract<ViewBlock, { type: "side_panel" }>;
  expect(shown.main, "the stack that holds the field the reader types in is not replaced").toBe(stack);
  expect(landed.sections[0]!.blocks[1], "a block beside it lands").toEqual(text("tail 2"));
  const elsewhere = landOver(drawn, next, new Set([heldBlock("page", 1)]));
  expect((elsewhere.sections[0]!.blocks[0] as Extract<ViewBlock, { type: "side_panel" }>).main, "held nowhere inside, it lands").toEqual(columns);
});

test("a read says how it ended: answered, failed, or gone when another read came after it (#2742)", async () => {
  const address: PageAddress = { page: "x:desk", path: "", state: {} };
  const answers: ((view: SourceView | null) => void)[] = [];
  const fails: ((why: unknown) => void)[] = [];
  const pageView = vi.fn(() => new Promise<SourceView | null>((resolve, reject) => (answers.push(resolve), fails.push(reject))));
  const reads = new PageReads({ pageView, pageHeld: async () => null });
  const first = reads.read("a", address);
  answers[0]!(view(["head", [text("a")]]));
  await expect(first).resolves.toBe("answered");
  const failing = reads.read("a", address, "tick");
  fails[1]!({ code: "unreachable", message: "down" });
  await expect(failing).resolves.toBe("failed");
  const overtaken = reads.read("a", address, "tick");
  reads.stop();
  answers[2]!(view(["head", [text("b")]]));
  await expect(overtaken).resolves.toBe("gone");
});

test("a view drawn from the mirror says it is as of the last sync and offers no write until the source's answer lands (#2738)", async () => {
  const address: PageAddress = { page: "x:desk", path: "", state: {} };
  const book: ViewAction = {
    write_op: "source_action",
    label: "Book",
    fields: [],
    confirm: null,
    primary: false,
    danger: false,
    entity: null,
    values: {},
    disabled: null,
    with_settings: false,
    line_comments: "none",
  };
  const head: ViewBlock = { type: "page_head", crumbs: [], title: "Yard", chip: null, tone: null, sub: null, facts: [], actions: [book] };
  const drawn: ShownView = { ...view(["page", [head]]), held_at: "2026-12-01T11:59:00Z", drawn: true };
  let answer: (view: SourceView | null) => void = () => {};
  const reads = new PageReads({
    pageView: () => new Promise<SourceView | null>((resolve) => (answer = resolve)),
    pageHeld: () => Promise.resolve(drawn),
  });
  void reads.read("a", address);
  await vi.waitFor(() => expect(reads.view).not.toBeNull());
  expect(reads.synced).toBe(true);
  expect(reads.heldAt).toBe("2026-12-01T11:59:00Z");
  const offered = (reads.view!.sections[0]!.blocks[0] as Extract<ViewBlock, { type: "page_head" }>).actions[0]!;
  expect(offered.disabled).toBe(FROM_SYNC);

  answer(view(["page", [head]]));
  await vi.waitFor(() => expect(reads.synced).toBe(false));
  expect(reads.heldAt).toBeNull();
  const now = (reads.view!.sections[0]!.blocks[0] as Extract<ViewBlock, { type: "page_head" }>).actions[0]!;
  expect(now.disabled, "the source's answer offers its writes (#2748)").toBeNull();
});

test("a page drawn while hidden asks for its first answer and nothing of the source; shown, it reads the source behind it (#2738)", async () => {
  const address: PageAddress = { page: "x:desk", path: "", state: {} };
  const pageView = vi.fn(() => new Promise<SourceView | null>(() => {}));
  const pageHeld = vi.fn(() => Promise.resolve<ShownView | null>({ ...view(["page", [text("drawn")]]), held_at: "2026-12-01T11:59:00Z", drawn: true }));
  const reads = new PageReads({ pageView, pageHeld });
  reads.draw("a", address);
  await vi.waitFor(() => expect(reads.view).not.toBeNull());
  expect(pageView).not.toHaveBeenCalled();
  expect(reads.drawn).toBe(JSON.stringify(["a", address]));
  void reads.read("a", address);
  expect(pageView).toHaveBeenCalledTimes(1);
  expect(pageHeld, "what is drawn is not asked for again").toHaveBeenCalledTimes(1);
  expect(reads.synced).toBe(true);
});
