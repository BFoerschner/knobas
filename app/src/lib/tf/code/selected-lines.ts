/**
 * Reading the browser's text selection in Source's `TfLines` as 1-based line numbers (#2894, ruled option A 2026-12-12):
 * shares {@link placeOf} with `TfLines`' copy handler and maps a selection inside the Source view's drawn lines to
 * `[first, last]` for commands (`Run…`, `X`, and right-click inside the selection).
 */
import type { TextPlace } from "../repo/repo";

/**
 * Where `node` at `offset` sits in `code`'s drawn lines: line (from 0) and character offset in its text.
 *
 * When `lines` is supplied, the offset is clamped to the source line's length (for copying, where an empty line is
 * drawn as `" "`). When `null`, the drawn DOM offset is returned so an empty line's `" "` stays distinct from offset 0
 * at the start of the following line.
 */
export function placeOf(code: HTMLElement | null, lines: readonly string[] | null, node: Node | null, offset: number): TextPlace | null {
  if (code === null || node === null) return null;
  const el = node instanceof Element ? node : (node.parentElement ?? null);
  const row = el?.closest<HTMLElement>(".tf-l");
  if (!row || !code.contains(row)) return null;
  const n = Number(row.dataset["n"]) - 1;
  if (!Number.isInteger(n) || n < 0) return null;
  const body = row.querySelector(":scope > .tf-lt") ?? row.lastElementChild;
  if (body === null || !body.contains(node)) {
    const after =
      node === row
        ? offset >= row.childNodes.length
        : body !== null && row.lastElementChild !== body && Boolean(body.compareDocumentPosition(node) & Node.DOCUMENT_POSITION_FOLLOWING);
    return { line: n, offset: after ? (lines?.[n]?.length ?? 1) : 0 };
  }
  const before = document.createRange();
  before.setStart(body, 0);
  before.setEnd(node, offset);
  const raw = before.toString().length;
  return { line: n, offset: lines === null ? raw : Math.min(raw, lines[n]?.length ?? 0) };
}

/**
 * The 1-based inclusive line range `[first, last]` covered by `selection` inside Source's `code` element, or `null`
 * when there is no selection or it lies outside `code`'s drawn lines.
 *
 * When one end of a windowed selection has left the drawn rows, the range narrows to the drawn rows it can still place.
 */
export function selectedLines(code: HTMLElement | null, selection: Selection | null): [number, number] | null {
  if (code === null || selection === null || selection.isCollapsed || selection.rangeCount === 0) return null;
  const first = selection.getRangeAt(0);
  const last = selection.getRangeAt(selection.rangeCount - 1);
  const a = placeOf(code, null, first.startContainer, first.startOffset);
  const b = placeOf(code, null, last.endContainer, last.endOffset);
  if (a !== null && b !== null) {
    const [start, end] = a.line < b.line || (a.line === b.line && a.offset <= b.offset) ? [a, b] : [b, a];
    // Dragging to offset 0 of the next line (or triple-clicking) selects zero characters on that line.
    const endLine = end.line > start.line && end.offset === 0 ? end.line - 1 : end.line;
    return [start.line + 1, endLine + 1];
  }
  const skipEnd = b !== null && b.offset === 0 ? b.line + 1 : -1;
  let lo = Infinity;
  let hi = -Infinity;
  const take = (n: number) => {
    if (n === skipEnd) return;
    if (n < lo) lo = n;
    if (n > hi) hi = n;
  };
  for (const row of code.querySelectorAll<HTMLElement>(".tf-l[data-n]")) {
    const n = Number(row.dataset["n"]);
    if (!Number.isInteger(n) || n <= 0) continue;
    for (let i = 0; i < selection.rangeCount; i += 1) {
      if (selection.getRangeAt(i).intersectsNode(row)) {
        take(n);
        break;
      }
    }
  }
  if (a !== null) take(a.line + 1);
  if (b !== null) take(b.line + 1);
  return Number.isFinite(lo) && Number.isFinite(hi) ? [lo, hi] : null;
}

/**
 * The selected line range when a press or key on `node` lands inside that selection; `null` when it lands outside it
 * (so a right-click on line 20 outside a selection of 10 to 14 keeps line 20).
 */
export function selectedLinesAt(code: HTMLElement | null, node: Element | null, selection: Selection | null): [number, number] | null {
  if (code === null || node === null) return null;
  const row = node.closest<HTMLElement>(".tf-l");
  if (!row || !code.contains(row)) return null;
  const n = Number(row.dataset["n"]);
  if (!Number.isInteger(n) || n <= 0) return null;
  const range = selectedLines(code, selection);
  if (range === null || n < range[0] || n > range[1]) return null;
  return range;
}

/**
 * The 0-based character column in `row`'s text where pointer `event` landed, or `undefined` when the press was not
 * inside the line's text (gutter, chip, or a synthetic click on the row itself with no caret hit-test).
 */
export function columnAt(code: HTMLElement | null, lines: readonly string[] | null, event: MouseEvent, row: HTMLElement): number | undefined {
  if (code === null || !code.contains(row)) return undefined;
  const n = Number(row.dataset["n"]) - 1;
  if (!Number.isInteger(n) || n < 0) return undefined;
  const body = row.querySelector(":scope > .tf-lt");
  if (body === null) return undefined;
  const doc = row.ownerDocument as Document & {
    caretPositionFromPoint?: (x: number, y: number) => { offsetNode: Node | null; offset: number } | null;
    caretRangeFromPoint?: (x: number, y: number) => Range | null;
  };
  let node: Node | null = null;
  let offset = 0;
  if (typeof doc.caretPositionFromPoint === "function") {
    const pos = doc.caretPositionFromPoint(event.clientX, event.clientY);
    if (pos !== null) {
      node = pos.offsetNode;
      offset = pos.offset;
    }
  } else if (typeof doc.caretRangeFromPoint === "function") {
    const range = doc.caretRangeFromPoint(event.clientX, event.clientY);
    if (range !== null) {
      node = range.startContainer;
      offset = range.startOffset;
    }
  }
  if (node !== null && body.contains(node)) {
    const place = placeOf(code, lines, node, offset);
    if (place !== null && place.line === n) return place.offset;
  }
  const target = event.target instanceof Node ? event.target : null;
  if (target !== null && target !== body && body.contains(target)) {
    const place = placeOf(code, lines, target, 0);
    if (place !== null && place.line === n) return place.offset;
  }
  return undefined;
}
