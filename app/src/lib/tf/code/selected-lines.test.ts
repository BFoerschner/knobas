/**
 * Pure DOM tests for reading a browser selection in Source's `TfLines` as 1-based line ranges (#2894).
 */
import { afterEach, describe, expect, test } from "vitest";

import { columnAt, placeOf, selectedLines, selectedLinesAt } from "./selected-lines";

const host = document.createElement("div");
document.body.appendChild(host);

afterEach(() => {
  getSelection()?.removeAllRanges();
  host.innerHTML = "";
});

/** Builds a `<pre class="tf-code">` with numbered `.tf-l[data-n]` rows as `TfLines` draws them. */
function makeCode(texts: string[], startLine = 1): HTMLElement {
  const pre = document.createElement("pre");
  pre.className = "tf-code";
  for (let i = 0; i < texts.length; i += 1) {
    const n = startLine + i;
    const row = document.createElement("div");
    row.className = "tf-l";
    row.dataset["n"] = String(n);
    const num = document.createElement("span");
    num.textContent = String(n);
    const body = document.createElement("span");
    body.textContent = texts[i] === "" ? " " : texts[i]!;
    row.append(num, body);
    pre.appendChild(row);
  }
  host.appendChild(pre);
  return pre;
}

const rowOf = (pre: HTMLElement, n: number) => pre.querySelector<HTMLElement>(`.tf-l[data-n="${n}"]`)!;
const bodyOf = (pre: HTMLElement, n: number) => rowOf(pre, n).lastElementChild!;

function setRange(startNode: Node, startOffset: number, endNode: Node, endOffset: number): Selection {
  const range = document.createRange();
  range.setStart(startNode, startOffset);
  range.setEnd(endNode, endOffset);
  const sel = getSelection()!;
  sel.removeAllRanges();
  sel.addRange(range);
  return sel;
}

describe("selectedLines", () => {
  test("returns null when there is no selection or it is collapsed", () => {
    const pre = makeCode(["one", "two", "three"]);
    expect(selectedLines(pre, null)).toBeNull();
    expect(selectedLines(pre, getSelection())).toBeNull();
    const sel = setRange(bodyOf(pre, 1).firstChild!, 1, bodyOf(pre, 1).firstChild!, 1);
    expect(selectedLines(pre, sel)).toBeNull();
  });

  test("maps a single-line and a multi-line selection to 1-based inclusive line numbers", () => {
    const pre = makeCode(Array.from({ length: 20 }, (_, i) => `line ${i + 1} text`));
    const one = setRange(bodyOf(pre, 10).firstChild!, 2, bodyOf(pre, 10).firstChild!, 6);
    expect(selectedLines(pre, one)).toEqual([10, 10]);

    const five = setRange(bodyOf(pre, 10).firstChild!, 0, bodyOf(pre, 14).firstChild!, 7);
    expect(selectedLines(pre, five)).toEqual([10, 14]);
  });

  test("excludes a trailing line whose offset is 0 (drag to start of next line or triple-click)", () => {
    const pre = makeCode(Array.from({ length: 16 }, (_, i) => `line ${i + 1}`));
    // Dragged from line 10 down to offset 0 of line 15's text.
    const dragText = setRange(bodyOf(pre, 10).firstChild!, 0, bodyOf(pre, 15).firstChild!, 0);
    expect(selectedLines(pre, dragText)).toEqual([10, 14]);

    // Triple-click on line 10: browser places end at the start of row 11.
    const triple = setRange(rowOf(pre, 10), 0, rowOf(pre, 11), 0);
    expect(selectedLines(pre, triple)).toEqual([10, 10]);
  });

  test("keeps an empty line drawn as a space when selected through its space", () => {
    const pre = makeCode(["alpha", "beta", "", "delta"], 10);
    // Line 12 is empty (drawn as " "); selecting across its space selects 10..12.
    const sel = setRange(bodyOf(pre, 10).firstChild!, 0, bodyOf(pre, 12).firstChild!, 1);
    expect(selectedLines(pre, sel)).toEqual([10, 12]);
  });

  test("returns null when the selection lies outside the file's lines", () => {
    const pre = makeCode(["alpha", "beta"]);
    const outside = document.createElement("p");
    outside.textContent = "header text";
    host.appendChild(outside);
    const sel = setRange(outside.firstChild!, 0, outside.firstChild!, 6);
    expect(selectedLines(pre, sel)).toBeNull();
  });

  test("when one end left the drawn rows, sends the drawn lines it can still place", () => {
    // Windowed file: only lines 50..55 are drawn, and a top spacer precedes them.
    const pre = makeCode(["a", "b", "c", "d", "e", "f"], 50);
    const gap = document.createElement("div");
    gap.className = "tf-wgap";
    pre.prepend(gap);

    // Start moved onto the top spacer / pre, end is on line 53: places 50..53.
    const sel = setRange(gap, 0, bodyOf(pre, 53).firstChild!, 1);
    expect(selectedLines(pre, sel)).toEqual([50, 53]);

    // End at offset 0 of line 54 from the top spacer: places 50..53 (not 54).
    const selZero = setRange(gap, 0, bodyOf(pre, 54).firstChild!, 0);
    expect(selectedLines(pre, selZero)).toEqual([50, 53]);
  });
});

describe("selectedLinesAt", () => {
  test("returns the selected range only when the pressed line lies within it", () => {
    const pre = makeCode(Array.from({ length: 22 }, (_, i) => `line ${i + 1} body`));
    const sel = setRange(bodyOf(pre, 10).firstChild!, 2, bodyOf(pre, 14).firstChild!, 5);

    expect(selectedLinesAt(pre, bodyOf(pre, 10), sel)).toEqual([10, 14]);
    expect(selectedLinesAt(pre, bodyOf(pre, 12), sel)).toEqual([10, 14]);
    expect(selectedLinesAt(pre, rowOf(pre, 14), sel)).toEqual([10, 14]);
    expect(selectedLinesAt(pre, bodyOf(pre, 9), sel)).toBeNull();
    expect(selectedLinesAt(pre, bodyOf(pre, 15), sel)).toBeNull();
    expect(selectedLinesAt(pre, bodyOf(pre, 20), sel)).toBeNull();
  });

  test("excludes line 15 when the selection ended at offset 0 of line 15", () => {
    const pre = makeCode(Array.from({ length: 16 }, (_, i) => `line ${i + 1}`));
    const sel = setRange(bodyOf(pre, 10).firstChild!, 0, bodyOf(pre, 15).firstChild!, 0);
    expect(selectedLinesAt(pre, bodyOf(pre, 14), sel)).toEqual([10, 14]);
    expect(selectedLinesAt(pre, bodyOf(pre, 15), sel)).toBeNull();
  });
});

describe("placeOf", () => {
  test("clamps offsets to the source line length when lines are supplied (for copyLines)", () => {
    const lines = ["abc", "", "def"];
    const pre = makeCode(lines);
    expect(placeOf(pre, lines, bodyOf(pre, 2).firstChild!, 1)).toEqual({ line: 1, offset: 0 });
    expect(placeOf(pre, null, bodyOf(pre, 2).firstChild!, 1)).toEqual({ line: 1, offset: 1 });
    expect(placeOf(pre, lines, rowOf(pre, 1).firstElementChild!, 0)).toEqual({ line: 0, offset: 0 });
    expect(placeOf(pre, lines, rowOf(pre, 1), 2)).toEqual({ line: 0, offset: 3 });
  });
});

describe("columnAt", () => {
  function makeDocCode(texts: string[]): HTMLElement {
    const pre = document.createElement("pre");
    pre.className = "tf-code tf-lines";
    for (let i = 0; i < texts.length; i += 1) {
      const n = i + 1;
      const row = document.createElement("div");
      row.className = "tf-l";
      row.dataset["n"] = String(n);
      const num = document.createElement("span");
      num.textContent = String(n);
      const body = document.createElement("span");
      body.className = "tf-lt";
      const s1 = document.createElement("span");
      s1.textContent = texts[i]!.slice(0, 4);
      const s2 = document.createElement("span");
      s2.textContent = texts[i]!.slice(4);
      body.append(s1, s2);
      const chip = document.createElement("button");
      chip.className = "tf-xv-chip";
      chip.textContent = "base64";
      row.append(num, body, chip);
      pre.appendChild(row);
    }
    host.appendChild(pre);
    return pre;
  }

  test("reads column via caretPositionFromPoint, caretRangeFromPoint, and child span fallback; returns undefined outside text", () => {
    const lines = ["<a>hello</a>"];
    const pre = makeDocCode(lines);
    const row = rowOf(pre, 1);
    const body = row.querySelector<HTMLElement>(".tf-lt")!;
    const second = body.children[1]!;
    const doc = document as Document & {
      caretPositionFromPoint?: (x: number, y: number) => { offsetNode: Node | null; offset: number } | null;
      caretRangeFromPoint?: (x: number, y: number) => Range | null;
    };

    // Fallback to event.target child span when no caret API is available.
    const evSpan = new MouseEvent("click", { bubbles: true });
    Object.defineProperty(evSpan, "target", { value: second });
    expect(columnAt(pre, lines, evSpan, row)).toBe(4);

    // Click on gutter or chip returns undefined.
    const evGutter = new MouseEvent("click", { bubbles: true });
    Object.defineProperty(evGutter, "target", { value: row.firstElementChild });
    expect(columnAt(pre, lines, evGutter, row)).toBeUndefined();
    const evChip = new MouseEvent("click", { bubbles: true });
    Object.defineProperty(evChip, "target", { value: row.lastElementChild });
    expect(columnAt(pre, lines, evChip, row)).toBeUndefined();

    // caretRangeFromPoint takes precedence over event.target.
    doc.caretRangeFromPoint = () => {
      const r = document.createRange();
      r.setStart(second.firstChild!, 3);
      r.setEnd(second.firstChild!, 3);
      return r;
    };
    try {
      expect(columnAt(pre, lines, evSpan, row)).toBe(7);
    } finally {
      Reflect.deleteProperty(doc, "caretRangeFromPoint");
    }

    // caretPositionFromPoint takes precedence when present.
    doc.caretPositionFromPoint = () => ({ offsetNode: second.firstChild!, offset: 5, getClientRect: () => null });
    try {
      expect(columnAt(pre, lines, evSpan, row)).toBe(9);
    } finally {
      Reflect.deleteProperty(doc, "caretPositionFromPoint");
    }
  });
});
