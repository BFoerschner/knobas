/**
 * A new answer lands over what is drawn (#2730): what did not change stays the object it was, so nothing drawn from
 * it is drawn again; what changed is the new answer's.
 */
import { expect, test, vi } from "vitest";

import type { CallRow, PageAddress, ShownView, SourceView, ViewBlock } from "../../ipc/entity";
import { PageReads } from "./reads.svelte";

const text = (words: string): ViewBlock => ({ type: "text", text: words, markdown: false });
const head = (title: string): ViewBlock => ({ type: "page_head", title, chip: null, tone: null, sub: null, crumbs: [], facts: [], tabs: [], actions: [] });
const callTree = (rows: CallRow[]): ViewBlock => ({ type: "call_tree", rows });
const panel = (heading: string, block: ViewBlock): ViewBlock => ({ type: "panel", heading, block });
const view = (...sections: [string, ViewBlock[]][]): SourceView => ({
  sections: sections.map(([id, blocks]) => ({ id, title: id, count: null, deferred: false, blocks })),
  actions: [],
});
const settleHeld = async () => {
  await Promise.resolve();
  await new Promise((resolve) => setTimeout(resolve, 0));
};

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
  // The held answer is put off a task (`setTimeout(.., 0)`) when it is in hand, which is before the source's answer
  // landed. A task set after `read` answered runs after it, since timers of one delay run in the order they were set:
  // by then the held answer has drawn or been dropped.
  await new Promise((resolve) => setTimeout(resolve, 0));
  expect(reads.view, "the source's answer is drawn").toEqual(now);
  expect(reads.heldAt).toBeNull();
  expect(
    drawn.mock.calls.some(([one]) => one?.sections[0]?.blocks[0] === held.sections[0]!.blocks[0]),
    "the held answer, older than what is in hand, never drew: a landing over it would redraw what changed since",
  ).toBe(false);
});

const FULL_ROWS: CallRow[] = [
  {
    key: "rail-1",
    rows: [
      { key: "feeder-1", rows: [{ key: "reefer-2", here: true }, { key: "reefer-3" }] },
      { key: "feeder-2" },
    ],
  },
];

test("a jump in a call tree lands a mirror draw that has no tree while keeping the drawn tree panel (#3035)", async () => {
  const reefer: PageAddress = { page: "yard", path: "transfer/reefer-2", state: {} };
  const feeder: PageAddress = { page: "yard", path: "transfer/feeder-1", state: {} };
  const treePanel = panel("What started it", callTree(FULL_ROWS));
  const reeferView = view(["page", [head("Reefer"), text("reefer body"), treePanel]]);
  const feederDraw: ShownView = {
    ...view(["page", [head("Feeder"), text("feeder from mirror")]]),
    held_at: "2026-12-01T10:00:00Z",
    drawn: true,
  };
  const feederSource = view(["page", [head("Feeder"), text("feeder from source"), panel("What started it", callTree([{ key: "rail-1", rows: [{ key: "feeder-1", here: true }] }]))]]);

  let releaseFeeder!: (v: SourceView | null) => void;
  const jumped: [string, PageAddress][] = [];
  const reads = new PageReads(
    {
      pageView: (_source, address) =>
        address.path === reefer.path ? Promise.resolve(reeferView) : new Promise((resolve) => (releaseFeeder = resolve)),
      pageHeld: (_source, address) => Promise.resolve(address.path === feeder.path ? feederDraw : null),
    },
    () => new Set(),
    (from, to) => from[0] === to[0] && to[1].path === feeder.path,
    (to) => jumped.push(to),
  );

  await expect(reads.read("yard", reefer)).resolves.toBe("answered");
  const pending = reads.read("yard", feeder);
  expect(jumped).toEqual([["yard", feeder]]);
  expect(reads.reading).toBe(true);

  await settleHeld();
  expect(reads.synced).toBe(true);
  expect(reads.heldAt).toBe("2026-12-01T10:00:00Z");
  expect(reads.reading).toBe(false);
  expect(reads.view?.sections[0]?.blocks).toEqual([head("Feeder"), text("feeder from mirror"), treePanel]);
  expect(reads.view?.sections[0]?.blocks[2]).toBe(treePanel);

  releaseFeeder(feederSource);
  await expect(pending).resolves.toBe("answered");
  expect(reads.synced).toBe(false);
  expect(reads.heldAt).toBeNull();
  expect(reads.reading).toBe(false);
  expect(reads.view).toEqual(feederSource);
});

test("a jump in a call tree lands a mirror draw with a smaller tree while keeping every row of the drawn tree (#3035)", async () => {
  const reefer: PageAddress = { page: "yard", path: "transfer/reefer-2", state: {} };
  const feeder: PageAddress = { page: "yard", path: "transfer/feeder-1", state: {} };
  const fullTree = callTree(FULL_ROWS);
  const fewerRows: CallRow[] = [{ key: "rail-1", rows: [{ key: "feeder-1", here: true }] }];
  const layout = (title: string, body: string, tree: ViewBlock) =>
    view([
      "page",
      [
        head(title),
        {
          type: "columns",
          columns: [{ width: { type: "fraction", fr: 1 }, block: { type: "stack", blocks: [text(body), panel("What started it", tree)] } }],
        },
      ],
    ]);
  const reeferView = layout("Reefer", "reefer from source", fullTree);
  const feederDraw: ShownView = { ...layout("Feeder", "feeder from mirror", callTree(fewerRows)), held_at: "2026-12-01T10:00:00Z", drawn: true };
  const feederSource = layout("Feeder", "feeder from source", callTree(fewerRows));

  let releaseFeeder!: (v: SourceView | null) => void;
  const reads = new PageReads(
    {
      pageView: (_source, address) =>
        address.path === reefer.path ? Promise.resolve(reeferView) : new Promise((resolve) => (releaseFeeder = resolve)),
      pageHeld: (_source, address) => Promise.resolve(address.path === feeder.path ? feederDraw : null),
    },
    () => new Set(),
    (from, to) => from[0] === to[0] && to[1].path === feeder.path,
  );

  await expect(reads.read("yard", reefer)).resolves.toBe("answered");
  const pending = reads.read("yard", feeder);
  await settleHeld();

  expect(reads.synced).toBe(true);
  expect(reads.reading).toBe(false);
  expect(reads.view?.sections[0]?.blocks[0]).toEqual(head("Feeder"));
  const cols = reads.view?.sections[0]?.blocks[1];
  expect(cols?.type).toBe("columns");
  if (cols?.type === "columns") {
    const stack = cols.columns[0]!.block;
    expect(stack.type).toBe("stack");
    if (stack.type === "stack") {
      expect(stack.blocks[0]).toEqual(text("feeder from mirror"));
      const treePanel = stack.blocks[1];
      expect(treePanel?.type).toBe("panel");
      if (treePanel?.type === "panel") expect(treePanel.block).toBe(fullTree);
    }
  }

  releaseFeeder(feederSource);
  await expect(pending).resolves.toBe("answered");
  expect(reads.synced).toBe(false);
  expect(reads.view).toEqual(feederSource);
});

test("a jump in a call tree with no mirror draw keeps the drawn view and reports reading until the source answers (#3035)", async () => {
  const reefer: PageAddress = { page: "yard", path: "transfer/reefer-2", state: {} };
  const feeder: PageAddress = { page: "yard", path: "transfer/feeder-1", state: {} };
  const reeferView = view(["page", [head("Reefer"), callTree(FULL_ROWS)]]);
  const feederSource = view(["page", [head("Feeder"), callTree([{ key: "rail-1", rows: [{ key: "feeder-1", here: true }] }])]]);

  let releaseFeeder!: (v: SourceView | null) => void;
  const jumped: [string, PageAddress][] = [];
  const reads = new PageReads(
    {
      pageView: (_source, address) =>
        address.path === reefer.path ? Promise.resolve(reeferView) : new Promise((resolve) => (releaseFeeder = resolve)),
      pageHeld: () => Promise.resolve(null),
    },
    () => new Set(),
    (from, to) => from[0] === to[0] && to[1].path === feeder.path,
    (to) => jumped.push(to),
  );

  await expect(reads.read("yard", reefer)).resolves.toBe("answered");
  const pending = reads.read("yard", feeder);
  expect(jumped).toEqual([["yard", feeder]]);
  expect(reads.reading).toBe(true);

  await settleHeld();
  expect(reads.reading).toBe(true);
  expect(reads.synced).toBe(false);
  expect(reads.view).toBe(reeferView);

  releaseFeeder(feederSource);
  await expect(pending).resolves.toBe("answered");
  expect(reads.reading).toBe(false);
  expect(reads.view).toEqual(feederSource);
});

