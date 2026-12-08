/**
 * What the bulk bar offers (#2800, `bulk.ts`): actions matched across rows by their write and fixed values, and the
 * actions' own sentences a bulk's ask draws. The bar's words over the page are `shell/dev/adapter-bulk.test.svelte.ts`'s.
 */
import { expect, test } from "vitest";

import type { TableRow, ViewAction } from "../../ipc/entity";
import { bulkOffers, namedItems, namedSentence, namedWrites, offerLabel, ownSentences } from "./bulk";

const act = (label: string, values: Record<string, string>, more: Partial<ViewAction> = {}): ViewAction => ({
  write_op: "source_action",
  label,
  fields: [],
  confirm: null,
  primary: false,
  danger: false,
  disabled: null,
  with_settings: false,
  values,
  entity: null,
  line_comments: "none",
  bulk: true,
  ...more,
});

const row = (key: string, actions: ViewAction[]): TableRow => ({ key, entity: `s:${key}`, path: null, cells: [], actions }) as unknown as TableRow;

test("one offer for each write and fixed values, whatever the label or the order the values are written in", () => {
  const offers = bulkOffers([
    row("a", [act("Recover", { id: "recover", mode: "same" })]),
    row("b", [act("Recover now", { mode: "same", id: "recover" }), act("Abort…", { id: "abort" })]),
    row("c", [act("Recover", { id: "recover", mode: "fresh" })]),
  ]);
  expect(offers.map((offer) => [offer.action.label, offer.taking.map((one) => one.row.key), offer.left])).toEqual([
    ["Recover", ["a", "b"], 1],
    ["Abort…", ["b"], 2],
    ["Recover", ["c"], 2],
  ]);
});

test("a row acts with its own action, and the offer is drawn as the first row that takes it carries it", () => {
  const offers = bulkOffers([
    row("a", [act("Pause", { id: "pause" }, { disabled: "Waits." })]),
    row("b", [act("Pause", { id: "pause" }, { entity: "s:b-parent" })]),
    row("c", [act("Pause", { id: "pause" })]),
  ]);
  expect(offers).toHaveLength(1);
  expect(offers[0]!.action.entity).toBe("s:b-parent");
  expect(offers[0]!.taking.map((one) => one.action.entity)).toEqual(["s:b-parent", null]);
  expect(offers[0]!.why).toEqual(["Waits."]);
});

test("a row that carries one action twice is acted on once; an action not marked bulk-able is no offer", () => {
  const offers = bulkOffers([row("a", [act("Pause", { id: "pause" }), act("Pause", { id: "pause" }), act("Open", { id: "open" }, { bulk: false })])]);
  expect(offers.map((offer) => [offer.action.label, offer.taking.length, offer.left])).toEqual([["Pause", 1, 0]]);
});

test("a bulk's ask draws the actions' sentence once where they agree, and each where they differ, up to three", () => {
  const said = (confirm: string | null) => act("Retry…", { id: "retry" }, { confirm });
  expect(ownSentences([said("Runs again."), said("Runs again."), said(null)])).toEqual(["Runs again."]);
  expect(ownSentences([said(null)])).toEqual([]);
  expect(ownSentences(["a", "b", "c", "d", "e"].map((one) => said(`Retry ${one}?`)))).toEqual(["Retry a?", "Retry b?", "Retry c?", "And 2 more like them."]);
});

test("one write for each item: a row whose action reaches no item takes no part, nor does an item a row before it took", () => {
  const bare = { ...row("a", [act("Pause", { id: "pause" })]), entity: undefined } as unknown as TableRow;
  const offers = bulkOffers([
    bare,
    row("b", [act("Pause", { id: "pause" }, { entity: "s:yard" })]),
    row("c", [act("Pause", { id: "pause" }, { entity: "s:yard" })]),
    row("d", [act("Pause", { id: "pause" })]),
  ]);
  expect(offers[0]!.taking.map((one) => one.row.key)).toEqual(["b", "d"]);
  expect(offers[0]!.left).toBe(2);
  expect(offers[0]!.why, "each row left out says why").toEqual(["A row that names no item takes no part.", "An item two rows name is acted on once."]);
});

test("on an item's detail, a row whose action names no item acts on the detail's item, once (ADR-0020 rule 4)", () => {
  const bare = (key: string) => ({ ...row(key, [act("Pause", { id: "pause" })]), entity: null }) as unknown as TableRow;
  const [offer] = bulkOffers([bare("a"), bare("b"), row("c", [act("Pause", { id: "pause" })])], "s:lane");
  expect(offer!.taking.map((one) => one.row.key)).toEqual(["a", "c"]);
  expect(offer!.why).toEqual(["An item two rows name is acted on once."]);
});

test("an offer's button always ends in an ellipsis, since a bulk always asks, with the count where it leaves rows out", () => {
  const all = bulkOffers([row("a", [act("Pause", { id: "pause" })]), row("b", [act("Pause", { id: "pause" })])]);
  expect(all.map(offerLabel)).toEqual(["Pause…"]);
  const some = bulkOffers([row("a", [act("Retry…", { id: "retry" })]), row("b", [act("Retry…", { id: "retry" }, { disabled: "Runs." })])]);
  expect(some.map(offerLabel)).toEqual(["Retry 1…"]);
});

test("an action names its items or none, and its ask says the count it names (#2801)", () => {
  expect(namedItems(act("Pause", { id: "pause" }))).toEqual([]);
  expect(namedItems(act("Retry all 2…", { id: "retry" }, { items: ["y:a", "y:b"] }))).toEqual(["y:a", "y:b"]);
  expect(namedSentence("Retry all 2", 2, "Harbour yard")).toBe("Retry all 2 goes to Harbour yard as one write for each of the 2 items it names.");
  expect(namedSentence("Recover all", 1, "Harbour yard")).toBe("Recover all goes to Harbour yard as one write to the item it names.");
});

test("an action that names its items makes one write for each, in the order named, each to its item and naming none (#2801)", () => {
  const all = act("Retry all 2…", { id: "retry" }, { items: ["y:b", "y:a"], confirm: "Again." });
  expect(namedWrites(act("Pause", { id: "pause" }))).toEqual([]);
  expect(namedWrites(all).map(({ id, action }) => [id, action.entity, action.items, action.values, action.confirm])).toEqual([
    ["y:b", "y:b", undefined, { id: "retry" }, "Again."],
    ["y:a", "y:a", undefined, { id: "retry" }, "Again."],
  ]);
});
