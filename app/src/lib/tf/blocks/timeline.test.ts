/** The *Timeline* block's own reading (#2794, #2860, #2861), where the page tests over the fake draw no layout. */
import { expect, test } from "vitest";

import { buildValueDialog } from "./value-dialog";
import { firstPart, holdInView, roomOf, timelineValues, valueLine } from "./timeline";

test("a value's line ends in an ellipsis where the source cut it, however short it is", () => {
  expect(valueLine({ type: "text", text: "a\n  b" })).toBe("a b");
  expect(valueLine({ type: "text", text: "a\n  b", cut: true })).toBe("a b…");
});

test("a list held in view read after read does not creep by the part of a px its scroller cannot stand on", () => {
  const scroller = document.createElement("div");
  scroller.style.overflowY = "auto";
  const list = document.createElement("ol");
  scroller.append(list);
  document.body.append(scroller);
  // Each entry is 20.3 px high, and the scroller stands on whole px, as a browser's does.
  let top = 1015;
  Object.defineProperty(scroller, "scrollTop", { get: () => top, set: (to: number) => (top = Math.round(to)) });
  const box = (y: number, height: number) => ({ top: y, bottom: y + height, height }) as DOMRect;
  scroller.getBoundingClientRect = () => box(0, 100);
  list.getBoundingClientRect = () => box(-top, 2030);
  const entry = () => {
    const li = document.createElement("li");
    li.getBoundingClientRect = () => box([...list.children].indexOf(li) * 20.3 - top, 20.3);
    return li;
  };
  list.append(...Array.from({ length: 100 }, entry));
  const read = list.children[52]!;
  const stood = read.getBoundingClientRect().top;
  for (let n = 0; n < 40; n++) {
    const putBack = holdInView(list);
    list.children[0]!.remove();
    list.append(entry());
    putBack();
    expect(Math.abs(read.getBoundingClientRect().top - stood)).toBeLessThan(1);
  }
});

test("entries not drawn take the room they are drawn in, within a few px", () => {
  const change = { name: "status", after: { type: "text" as const, text: "lifting" } };
  const one = (changes: number, heading = false) => [{ at: "2026-12-01T12:00:00.000Z", tone: "ok" as const, label: "Lift", text: "Step 2", ...(heading ? { heading } : {}), changes: Array.from({ length: changes }, () => change) }];
  // Measured in Chrome at 1440 px (2026-12-18), a heading's 6 px margin with it.
  for (const [entries, px] of [[one(0), 26.8], [one(1), 52.8], [one(2), 75.7], [one(1, true), 63.8], [one(2, true), 86.7], [one(6, true), 181.4]] as const) {
    expect(Math.abs(roomOf(entries) - px), `${px} px`).toBeLessThan(3);
  }
});

test("the first frame draws a trace from its top for an entry near it, and around one further down", () => {
  expect(firstPart(3, 500, 60, 32)).toEqual({ from: 0, to: 60 });
  expect(firstPart(50, 500, 60, 32)).toEqual({ from: 0, to: 82 });
  expect(firstPart(245, 500, 60, 32)).toEqual({ from: 217, to: 277 });
  expect(firstPart(499, 500, 60, 32)).toEqual({ from: 440, to: 500 });
});

test("a trace's changes open in the value dialog as a block's writes, an entry a column at its place in the whole (#2973)", () => {
  const text = (words: string) => ({ type: "text" as const, text: words });
  const order = { type: "file" as const, file: { key: "m-412", path: "Order/orderMessage" }, opens: { label: "orderMessage", path: "transfer/7", state: {} }, tag: "412" };
  const entries = [
    { at: "2026-12-01T12:00:00.000Z", tone: "ok" as const, label: "Pick", text: "Step 1", changes: [{ name: "status", after: text("picking") }] },
    { at: "2026-12-01T12:00:01.000Z", tone: "ok" as const, label: "Log", text: "Nothing changed" },
    { at: "2026-12-01T12:00:02.000Z", tone: "ok" as const, label: "Lift", text: "Step 2", changes: [{ name: "status", before: text("picking"), after: text("lifting") }, { name: "orderMessage", after: order }, { name: "body", local: "local to Lift", after: order }] },
  ];
  const block = timelineValues(entries, 27);
  expect(block.columns.map(({ label, first }) => [label, first])).toEqual([["Pick", 27], ["Lift", 29]]);
  const status = buildValueDialog(block, { kind: "name", name: "status", write: block.writes[1]! }, "transfer");
  expect(status.entries.map(({ step }) => step)).toEqual(["Pick", "Lift"]);
  expect(status.picked).toBe(1);
  const message = buildValueDialog(block, { kind: "file", file: order, write: block.writes[2]! }, "transfer");
  expect([message.title, message.tag, message.entries.map(({ role }) => role)]).toEqual(["orderMessage", "412", ["set orderMessage", "set body"]]);
});
