/** The *Timeline* block's own reading (#2794, #2860, #2861), where the page tests over the fake draw no layout. */
import { expect, test } from "vitest";

import { holdInView, valueLine } from "./timeline";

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
