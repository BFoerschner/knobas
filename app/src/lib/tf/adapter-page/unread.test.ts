/**
 * What an adapter page's rail counts as new (#3020, ADR-0073): a row its own parent's unread items, a group the rows
 * under it, a source's top row all of it, and a row nothing can be counted for the adapter's own number.
 */
import { expect, test } from "vitest";

import type { PageRail, RailCount, RailRow, UnreadCount } from "../../ipc/entity";
import { pageHash } from "./address";
import { PageRails, RailMemory, railTree, type RailLine } from "./rail.svelte";
import { NEW_KEY, newOf, newValue, railNames, unreadList, withoutNew } from "./unread";

const FAILED = { kind: "transfer", tone: "err" } as const;

function failed(count: number, where: string, readable = true): RailCount {
  return { tone: "err", count, title: `${count} failed in ${where}`, path: "", state: { state: ["failed"] }, ...(readable ? { unread: { ...FAILED } } : {}) };
}

function row(key: string, counts: RailCount[], entity: string | null, rows: RailRow[] = []): RailRow {
  return { key, label: key, tone: null, path: "", state: { scope: [key] }, rows, folded: false, counts, ...(entity === null ? {} : { entity }) };
}

const UNREAD: UnreadCount[] = [
  { kind: "transfer", tone: "err", parent: "yard:reefer", count: 3 },
  { kind: "transfer", tone: "err", parent: "yard:feeder", count: 1 },
  { kind: "transfer", tone: "err", count: 2 },
  { kind: "transfer", tone: "warn", parent: "yard:reefer", count: 9 },
  { kind: "slip", tone: "err", parent: "yard:reefer", count: 9 },
];

const RAIL: PageRail = {
  counts: [failed(930, "the yard"), { ...failed(12, "the yard", false), tone: "info" }],
  rows: [
    row("lanes", [failed(900, "lanes")], null, [row("reefer", [failed(500, "reefer")], "yard:reefer"), row("feeder", [failed(400, "feeder")], "yard:feeder"), row("rail", [failed(7, "rail")], "yard:rail")]),
    row("other", [failed(30, "other")], null),
  ],
  unread: UNREAD,
};

function lines(rail: PageRail): Map<string, Extract<RailLine, { kind: "row" }>> {
  const tree = railTree("desk", [{ id: "yard", name: "Yard" }], new Map([["yard", { rail, failed: null }]]), new RailMemory("desk", () => null));
  return new Map(tree.flatMap(({ line }) => (line.kind === "row" ? [[line.label, line] as const] : [])));
}

test("each row counts what is unread under it and says both numbers", () => {
  const all = lines(RAIL);
  const drawn = (label: string) => [all.get(label)!.counts[0]!.count, all.get(label)!.counts[0]!.title];
  expect(drawn("Yard"), "the whole source, an item with no parent too").toEqual([6, "6 new, 930 failed in the yard"]);
  expect(drawn("lanes"), "the rows under it").toEqual([4, "4 new, 900 failed in lanes"]);
  expect(drawn("reefer")).toEqual([3, "3 new, 500 failed in reefer"]);
  expect(all.get("rail")!.counts[0], "nothing new draws no bubble and keeps its column").toMatchObject({ count: 0, text: "" });
  expect(all.get("Yard")!.counts[1], "a count that names nothing stays the adapter's").toMatchObject({ count: 12, title: "12 failed in the yard" });
});

test("a row with no parent under it keeps the adapter's count, and nothing on it marks", () => {
  const other = lines(RAIL).get("other")!;
  expect(other.counts[0]).toMatchObject({ count: 30, title: "30 failed in other", href: pageHash("desk", "yard", "", { state: ["failed"] }) });
  expect(other.marks).toBeNull();
  const plain = lines({ rows: [row("a", [failed(3, "a", false)], "yard:a")], counts: [failed(3, "the yard", false)] });
  expect([plain.get("a")!.counts[0]!.count, plain.get("a")!.marks?.count, plain.get("Yard")!.marks?.count], "its menu offers no mark").toEqual([3, 0, 0]);
});

test("a row's mark covers what its bubble counts", () => {
  const all = lines(RAIL);
  expect(all.get("reefer")!.marks).toEqual({ parents: ["yard:reefer"], of: [FAILED], count: 3 });
  expect(all.get("lanes")!.marks).toEqual({ parents: ["yard:reefer", "yard:feeder", "yard:rail"], of: [FAILED], count: 4 });
  expect(all.get("Yard")!.marks).toEqual({ parents: null, of: [FAILED], count: 6 });
});

test("a press on a bubble opens its list narrowed to the new ones", () => {
  expect(lines(RAIL).get("reefer")!.counts[0]!.href).toBe(pageHash("desk", "yard", "", { state: ["failed"], [NEW_KEY]: ["transfer.err"] }));
});

test("the address's own key reads back, and a bad value is the whole list", () => {
  expect(newOf({ [NEW_KEY]: [newValue({ kind: "my.kind", tone: "warn" })] })).toEqual({ kind: "my.kind", tone: "warn" });
  for (const bad of [[], ["transfer"], ["transfer.red"], [".err"], ["transfer.err", "transfer.warn"]]) expect(newOf({ [NEW_KEY]: bad })).toBeNull();
  expect(withoutNew({ scope: ["a"], [NEW_KEY]: ["transfer.err"] })).toEqual({ scope: ["a"] });
  expect(unreadList({ [NEW_KEY]: ["transfer.err"] }, ["yard:reefer"])).toEqual({ of: FAILED, under: ["yard:reefer"] });
  expect(unreadList({ [NEW_KEY]: ["transfer.err"] }, null)).toEqual({ of: FAILED });
  expect(unreadList({ scope: ["a"] }, null)).toBeUndefined();
});

test("a row whose own counts name nothing still says which items are its own, and a rail says what can be read", () => {
  const waiting: RailCount = { ...failed(2, "reefer", false), tone: "warn" };
  const rail: PageRail = { counts: [], rows: [row("reefer", [waiting], "yard:reefer")], unread: UNREAD };
  expect(lines(rail).get("reefer")!.marks).toEqual({ parents: ["yard:reefer"], of: [], count: 21 });
  expect(railNames(RAIL, FAILED)).toBe(true);
  expect(railNames(RAIL, { kind: "transfer", tone: "muted" })).toBe(false);
});

test("a rail read out while the reader marked draws the newest numbers, never the old ones back", async () => {
  const held: ((rail: PageRail) => void)[] = [];
  const numbers: ((unread: UnreadCount[]) => void)[] = [];
  const rails = new PageRails({
    pageRail: () => new Promise((resolve) => held.push(resolve)),
    pageRailDrawn: () => Promise.resolve(RAIL),
    pageUnread: () => new Promise((resolve) => numbers.push(resolve)),
  });
  const now = () => rails.answers.get("yard")?.rail?.unread;
  rails.draw("yard", "desk");
  await Promise.resolve();
  expect(now()).toEqual(UNREAD);
  rails.read("yard", "desk");
  rails.again("yard", "desk");
  held[0]!(RAIL);
  await new Promise((done) => setTimeout(done, 0));
  numbers[0]!([]);
  await new Promise((done) => setTimeout(done, 0));
  expect(now(), "the numbers asked after the read was").toEqual([]);
  rails.read("yard", "desk");
  held[1]!(RAIL);
  await new Promise((done) => setTimeout(done, 0));
  expect(now(), "a read asked since brings its own").toEqual(UNREAD);

  // The numbers first, then the rail that was out before the mark.
  rails.read("yard", "desk");
  rails.again("yard", "desk");
  numbers[1]!([]);
  await new Promise((done) => setTimeout(done, 0));
  held[2]!(RAIL);
  await new Promise((done) => setTimeout(done, 0));
  expect(now(), "an older read landing last draws none of its numbers").toEqual([]);
});
