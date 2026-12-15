/**
 * *Open with ›* (#2983): its rows in order, the kept order of the saved pipelines last used first, what the value
 * viewer opens on for each row, and the bytes a part of a text names.
 */
import { expect, test } from "vitest";

import type { NamedPipeline } from "../ipc/app";
import type { KeptStorage } from "../tf/kept-value";
import { keptValue } from "../tf/kept-value";
import { FILTER_PAST, lastUsedFirst, openWithRows, openWithUsed, startsMarked, textBytes, viewerStart, wholeFile, wholeText } from "./open-with";

const pipe = (id: string, name = id): NamedPipeline => ({ id, name, steps: [{ step: "base64_decode" }], end: "json" });
const SAVED = [pipe("decode", "Decode payload"), pipe("jwt", "Read the token"), pipe("tidy", "Tidy")];

function memory(): KeptStorage & { held: Map<string, string> } {
  const held = new Map<string, string>();
  return { held, getItem: (k) => held.get(k) ?? null, setItem: (k, v) => void held.set(k, v), removeItem: (k) => void held.delete(k) };
}

test("the saved pipelines come last used first, then the rest in their saved order", () => {
  expect(lastUsedFirst(SAVED, ["tidy"]).map((p) => p.id)).toEqual(["tidy", "decode", "jwt"]);
  expect(lastUsedFirst(SAVED, ["jwt", "tidy"]).map((p) => p.id)).toEqual(["jwt", "tidy", "decode"]);
  expect(lastUsedFirst(SAVED, []).map((p) => p.id)).toEqual(["decode", "jwt", "tidy"]);
});

test("a pick is kept newest first on this machine, at most 20, and a pipeline gone is dropped as the list is read", () => {
  const storage = memory();
  const used = openWithUsed(keptValue(() => storage, "knobas.openWith.used"));
  used.mark("jwt", SAVED);
  used.mark("tidy", SAVED);
  expect(used.read(SAVED)).toEqual(["tidy", "jwt"]);
  used.mark("jwt", SAVED);
  expect(used.read(SAVED), "used again: first, once").toEqual(["jwt", "tidy"]);
  expect(used.read([SAVED[0]!, SAVED[2]!]), "a pipeline deleted is gone from the order").toEqual(["tidy"]);
  const many = Array.from({ length: 25 }, (_, i) => pipe(`p${i}`));
  for (const one of many) used.mark(one.id, many);
  expect(used.read(many)).toEqual(many.slice(5).map((p) => p.id).reverse());
  storage.held.set("knobas.openWith.used", "not json");
  expect(used.read(SAVED), "what cannot be read is nothing kept").toEqual([]);
});

test("the rows: the saved pipelines by name, a rule, the four fixed steps in today's words, a rule, Another", () => {
  const rows = openWithRows(lastUsedFirst(SAVED, ["tidy"]));
  expect(rows.map((r) => ("rule" in r ? "—" : r.label))).toEqual([
    "Tidy",
    "Decode payload",
    "Read the token",
    "—",
    "base64 decode",
    "URL decode",
    "unescape XML or HTML",
    "JWT",
    "—",
    "Another step, or another renderer…",
  ]);
  const first = rows[0]!;
  expect("how" in first && first.how).toEqual({ named: SAVED[2] });
  const jwt = rows.find((r) => "label" in r && r.label === "JWT")!;
  expect("how" in jwt && jwt.how).toEqual({ step: "jwt" });
  expect(rows.at(-1)).toMatchObject({ how: null });
  expect(openWithRows([]).filter((r) => "rule" in r), "with nothing saved, no rule before the fixed steps").toHaveLength(1);
  expect(FILTER_PAST).toBe(8);
});

test("the viewer opens on a saved pipeline, on a fixed step, or on nothing and as text", () => {
  expect(viewerStart({ named: SAVED[0]! })).toEqual({ named: SAVED[0], first: null });
  expect(viewerStart({ step: "url_decode" })).toEqual({ named: null, first: { steps: [{ step: "url_decode" }], end: null } });
  expect(viewerStart(null)).toEqual({ named: null, first: { steps: [], end: "text" } });
});

test("a part of a text is its UTF-8 bytes, counted from after a byte-order mark", () => {
  // "é" is two bytes, "€" three, "😀" four (two UTF-16 units).
  const text = "aé€😀\nxyz";
  expect(textBytes(text, 0, 1)).toEqual({ from: 0, to: 1 });
  expect(textBytes(text, 1, 3)).toEqual({ from: 1, to: 6 });
  expect(textBytes(text, 6, 9)).toEqual({ from: 11, to: 14 });
  const marked = "\ufeffé{}";
  expect(textBytes(marked, 2, 4)).toEqual({ from: 2, to: 4 });
  expect(textBytes(marked, 0, 2), "the mark itself is no byte of the file as Take counts it").toEqual({ from: 0, to: 2 });
});

test("a whole file is all of its bytes after a byte-order mark", () => {
  expect(wholeFile(12, false)).toEqual({ from: 0, to: 12 });
  expect(wholeFile(15, true)).toEqual({ from: 0, to: 12 });
  expect(startsMarked(new Uint8Array([0xef, 0xbb, 0xbf, 0x61]))).toBe(true);
  expect(startsMarked(new TextEncoder().encode("é"))).toBe(false);
});

test("a whole file held as text: after its mark, whether the text kept the mark or the decoder took it off", () => {
  // `{"a":"é"}` is 10 bytes, 13 with the mark.
  expect(wholeText(10, '{"a":"é"}', true)).toEqual({ from: 0, to: 10 });
  expect(wholeText(13, '\ufeff{"a":"é"}', true), "the text kept the mark").toEqual({ from: 0, to: 10 });
  expect(wholeText(13, '{"a":"é"}', true), "a TextDecoder took the mark off").toEqual({ from: 0, to: 10 });
  expect(wholeText(13, '{"a":"é', false), "a text cut short says nothing of a mark").toEqual({ from: 0, to: 13 });
});
