/**
 * The parts on a line that *Open with ›* opens (#2983), as the document worker answers them: a JSON value, object or
 * list as its own bytes, an XML element with its children whole, a leaf's text, an attribute. Each is a range of
 * the file's UTF-8 bytes from after a byte-order mark, so `Take` cuts exactly it.
 */
import { expect, test } from "vitest";

import { answerDoc, type DocSessions, type PartAt } from "./doc-model";

const enc = (s: string) => new TextEncoder().encode(s).length;
/** Where `piece` stands in `text`, as UTF-8 bytes: an independent count of what the worker answers. */
function bytesOf(text: string, piece: string, from = 0): { from: number; to: number } {
  const at = text.indexOf(piece, from);
  expect(at, `the fixture holds ${piece}`).toBeGreaterThanOrEqual(0);
  return { from: enc(text.slice(0, at)), to: enc(text.slice(0, at + piece.length)) };
}

function parts(text: string, as: "json" | "xml", lines: number[], layout = false): Record<number, PartAt[]> {
  const sessions: DocSessions = new Map();
  answerDoc(sessions, 1, { kind: "open", text, as });
  if (layout) answerDoc(sessions, 1, { kind: "layout" });
  return answerDoc(sessions, 1, { kind: "parts", lines }) as Record<number, PartAt[]>;
}

const JSON_TEXT = '{\n  "name": "Zoë Ångström",\n  "payload": {\n    "a": 1\n  },\n  "list": [1, 2],\n  "details": "SGVsbG8gd29ybGQh",\n  "n": 42\n}\n';

test("a JSON object, a list, a string and a number each open as their own bytes, after a character of two bytes", () => {
  const got = parts(JSON_TEXT, "json", [1, 3, 5, 6, 7, 8]);
  expect(got[3]).toEqual([{ what: "payload", line: 3, ...bytesOf(JSON_TEXT, '{\n    "a": 1\n  }'), read: "bytes", name: "payload", field: "payload", length: 16, fileName: null, jsonPath: "payload" }]);
  expect(got[6]![0]).toMatchObject({ what: "list", ...bytesOf(JSON_TEXT, "[1, 2]"), read: "bytes" });
  expect(got[7]![0], "a string is its text, read as a JSON string").toMatchObject({ what: "details", ...bytesOf(JSON_TEXT, "SGVsbG8gd29ybGQh"), read: "json_string" });
  expect(got[8]![0]).toMatchObject({ what: "n", ...bytesOf(JSON_TEXT, "42"), read: "bytes" });
  expect(got[1]![0], "the root").toMatchObject({ what: "the object", from: 0, to: enc(JSON_TEXT.trimEnd()), read: "bytes" });
  expect(got[1]![0], "the root has no path for the way down").not.toHaveProperty("jsonPath");
  expect(got[5], "a line that only closes holds no part").toEqual([]);
});

test("in a JSON file knobas laid out, a part is still the file's bytes as written", () => {
  const text = '\ufeff{"é":{"b":[1]},"s":"x"}';
  const got = parts(text, "json", [1, 2, 3], true);
  const inner = got[2]![0]!;
  expect(inner).toMatchObject({ what: "é", read: "bytes" });
  // The mark is no byte of the file as Take counts it.
  const asWritten = text.slice(1);
  expect({ from: inner.from, to: inner.to }).toEqual(bytesOf(asWritten, '{"b":[1]}'));
});

const XML_TEXT =
  '<?xml version="1.0"?>\n<order note="Größe">\n  <items>\n    <item>Ä</item>\n  </items>\n  <doc href="https://example.com/a/very/long/path" n="1">SGVsbG8=</doc>\n  <empty/>\n</order>\n';

test("an XML element with children opens whole, a leaf by its text, and each attribute by itself, a short one too", () => {
  const got = parts(XML_TEXT, "xml", [3, 4, 6, 7]);
  expect(got[3]).toEqual([{ what: "items", line: 3, ...bytesOf(XML_TEXT, "<items>\n    <item>Ä</item>\n  </items>"), read: "bytes", name: "items", field: "order/items", length: 37, fileName: null }]);
  expect(got[4]).toEqual([{ what: "item", line: 4, ...bytesOf(XML_TEXT, "Ä"), read: "xml_text", name: "item", field: "order/items/item", length: 1, fileName: null }]);
  expect(got[6]!.map((p) => [p.what, p.read, p.from, p.to])).toEqual([
    ["doc", "xml_text", ...Object.values(bytesOf(XML_TEXT, "SGVsbG8="))],
    ["@href", "xml_attribute", ...Object.values(bytesOf(XML_TEXT, "https://example.com/a/very/long/path"))],
    ["@n", "xml_attribute", enc(XML_TEXT.slice(0, XML_TEXT.indexOf(' n="1"') + 4)), enc(XML_TEXT.slice(0, XML_TEXT.indexOf(' n="1"') + 5))],
  ]);
  expect(got[7], "an element with nothing in it").toEqual([]);
});
