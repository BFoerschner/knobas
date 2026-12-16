/**
 * Document model placement and selection mapping (#3021): finding the innermost element at a column, falling back to
 * the first element on a line or the innermost enclosing element by line alone, finding chips across multiple elements
 * on one line, offering parts inside multi-line values, and mapping selections in a laid-out document back to the file's
 * UTF-8 bytes as written.
 */
import { expect, test } from "vitest";

import { wantsLayout } from "./doc-line";
import { answerDoc, type Crumb, type DocCall, type DocOpened, type DocSessions, type PartAt, type PartSpan, type Picked, type ValueAt } from "./doc-model";
import { guess } from "./value-guess";

const enc = (s: string) => new TextEncoder().encode(s).length;
function bytesOf(text: string, piece: string, from = 0): { from: number; to: number } {
  const at = text.indexOf(piece, from);
  expect(at, `fixture holds ${piece}`).toBeGreaterThanOrEqual(0);
  const bom = text.charCodeAt(0) === 0xfeff ? 1 : 0;
  return { from: enc(text.slice(bom, at)), to: enc(text.slice(bom, at + piece.length)) };
}

/** The ticket's SOAP fixture: every tag on one line, base64 wrapped at 76 chars across 4 lines, longest line < 2000. */
const PAYLOAD = JSON.stringify(
  {
    cache_entry: {
      key: "order-2026-11-tidewater-freight",
      status: "ok",
      items: ["alpha", "beta", "gamma", "delta", "epsilon", "zeta"],
    },
  },
  null,
  2,
);
const B64 = Buffer.from(PAYLOAD, "utf8")
  .toString("base64")
  .replace(/.{1,76}/g, "$&\n")
  .trimEnd();
const SOAP = `<?xml version="1.0" encoding="UTF-8"?><ns1:Get xmlns:ns1="urn:x"><ns1:pErr>${B64}</ns1:pErr></ns1:Get>`;
const SOAP_LINES = SOAP.split("\n");

function open(text: string, as: "xml" | "json" = "xml", layout = false) {
  const sessions: DocSessions = new Map();
  const opened = answerDoc(sessions, 1, { kind: "open", text, as }) as DocOpened;
  const laid = layout ? (answerDoc(sessions, 1, { kind: "layout" }) as { text: string; opened: DocOpened }) : null;
  return {
    opened: laid?.opened ?? opened,
    text: laid?.text ?? text,
    ask: (call: DocCall) => answerDoc(sessions, 1, call),
  };
}

test("the SOAP fixture is four lines and is not laid out as written", () => {
  expect(SOAP_LINES.length).toBe(4);
  expect(wantsLayout(SOAP, "xml")).toBe(false);
});

test("SOAP fixture: a press at a column picks the innermost element on every line, and by line alone keeps line-first / enclosing", () => {
  const { ask } = open(SOAP);
  const colGet = SOAP_LINES[0]!.indexOf("<ns1:Get") + 2;
  const colTag = SOAP_LINES[0]!.indexOf("<ns1:pErr>") + 2;
  const colB64 = SOAP_LINES[0]!.indexOf("ewog") + 2;
  const colCloseErr = SOAP_LINES[3]!.indexOf("</ns1:pErr>") + 2;
  const colCloseGet = SOAP_LINES[3]!.indexOf("</ns1:Get>") + 2;

  const at = (line: number, column?: number) => ask({ kind: "at", line, ...(column === undefined ? {} : { column }) }) as { crumbs: Crumb[]; picked: Picked | null };
  const like = (line: number, column?: number) => ask({ kind: "like", line, ...(column === undefined ? {} : { column }) }) as string | null;
  const names = (line: number, column?: number) => ask({ kind: "names", line, ...(column === undefined ? {} : { column }) }) as { ns: string; local: string; line: number }[];

  // Line 1 on ns1:Get tag -> /ns1:Get.
  expect(at(1, colGet).picked?.path).toBe("/ns1:Get");
  expect(at(1, colGet).crumbs.map((c) => c.name)).toEqual(["ns1:Get"]);
  expect(like(1, colGet)).toBe("//ns1:Get");
  expect(names(1, colGet).map((n) => n.local)).toEqual(["Get"]);

  // Line 1 on ns1:pErr tag and in base64 -> /ns1:Get/ns1:pErr.
  for (const col of [colTag, colB64]) {
    const a = at(1, col);
    expect(a.picked?.path).toBe("/ns1:Get/ns1:pErr");
    expect(a.picked?.name).toBe("ns1:pErr");
    expect(a.crumbs.map((c) => c.name)).toEqual(["ns1:Get", "ns1:pErr"]);
    expect(like(1, col)).toBe("//ns1:Get/ns1:pErr");
    expect(names(1, col).map((n) => n.local)).toEqual(["Get", "pErr"]);
  }

  // Lines 2, 3, and 4 in base64 (both by column and by line alone) -> /ns1:Get/ns1:pErr.
  for (const l of [2, 3, 4]) {
    expect(at(l, 2).picked?.path).toBe("/ns1:Get/ns1:pErr");
    expect(at(l, 2).crumbs.map((c) => c.name)).toEqual(["ns1:Get", "ns1:pErr"]);
    expect(like(l, 2)).toBe("//ns1:Get/ns1:pErr");
    expect(at(l).picked?.path).toBe("/ns1:Get/ns1:pErr");
    expect(like(l)).toBe("//ns1:Get/ns1:pErr");
    expect(names(l).map((n) => n.local)).toEqual(["Get", "pErr"]);
  }

  // Line 4 on </ns1:pErr> -> ns1:pErr; on </ns1:Get> -> ns1:Get.
  expect(at(4, colCloseErr).picked?.path).toBe("/ns1:Get/ns1:pErr");
  expect(at(4, colCloseGet).picked?.path).toBe("/ns1:Get");

  // Line 1 by key (no column): first element that starts on line 1.
  expect(at(1).picked?.path).toBe("/ns1:Get");
});

test("SOAP fixture: line 1 carries the base64 value for its chip, and Look / Open with find ns1:pErr on every line", () => {
  const { ask } = open(SOAP);
  const colGet = SOAP_LINES[0]!.indexOf("<ns1:Get") + 2;
  const colB64 = SOAP_LINES[0]!.indexOf("ewog") + 2;
  const colCloseGet = SOAP_LINES[3]!.indexOf("</ns1:Get>") + 2;
  const expectedB64 = bytesOf(SOAP, B64);

  // Chips (`all: false`): line 1 has ns1:pErr's base64 value; lines 2..4 do not duplicate the chip.
  const chips = ask({ kind: "values", lines: [1, 2, 3, 4], all: false }) as Record<number, ValueAt[]>;
  expect(chips[1]!.map((v) => v.name)).toEqual(["ns1:pErr"]);
  expect({ from: chips[1]![0]!.from, to: chips[1]![0]!.to }).toEqual(expectedB64);
  expect(guess(chips[1]![0]!.head, chips[1]![0]!.said, chips[1]![0]!)?.what).toBe("base64");
  expect(chips[2]).toEqual([]);
  expect(chips[3]).toEqual([]);
  expect(chips[4]).toEqual([]);

  // Look at this value (`all: true`): by column on ns1:pErr -> value; on ns1:Get -> none; lines 2..4 -> ns1:pErr.
  const lookB64 = (ask({ kind: "values", lines: [1], all: true, column: colB64 }) as Record<number, ValueAt[]>)[1]!;
  expect(lookB64).toHaveLength(1);
  expect({ from: lookB64[0]!.from, to: lookB64[0]!.to }).toEqual(expectedB64);
  expect((ask({ kind: "values", lines: [1], all: true, column: colGet }) as Record<number, ValueAt[]>)[1]).toEqual([]);
  for (const l of [2, 3, 4]) {
    const v = (ask({ kind: "values", lines: [l], all: true }) as Record<number, ValueAt[]>)[l]!;
    expect(v).toHaveLength(1);
    expect({ from: v[0]!.from, to: v[0]!.to }).toEqual(expectedB64);
  }

  // Open with (`parts` and `partSpans`): offered on ns1:pErr on lines 2..4 and in base64 on line 1; ns1:Get on its tag.
  for (const l of [2, 3, 4]) {
    const p = (ask({ kind: "parts", lines: [l] }) as Record<number, PartAt[]>)[l]!;
    expect(p).toHaveLength(1);
    expect(p[0]).toMatchObject({ what: "ns1:pErr", read: "xml_text", ...expectedB64 });
  }
  const pGet = (ask({ kind: "parts", lines: [1], column: colGet }) as Record<number, PartAt[]>)[1]!;
  expect(pGet[0]).toMatchObject({ what: "ns1:Get", read: "bytes" });
  const pErr = (ask({ kind: "parts", lines: [1], column: colB64 }) as Record<number, PartAt[]>)[1]!;
  expect(pErr[0]).toMatchObject({ what: "ns1:pErr", read: "xml_text", ...expectedB64 });

  // Spans on line 1 and line 4 distinguish ns1:Get vs ns1:pErr synchronously.
  const spans = ask({ kind: "partSpans", lines: [1, 2, 4] }) as Record<number, PartSpan[]>;
  const pickSpan = (list: PartSpan[], col: number) => {
    for (let i = list.length - 1; i >= 0; i -= 1) if (list[i]!.from <= col && col < list[i]!.to) return list[i]!.parts;
    return null;
  };
  expect(pickSpan(spans[1]!, colGet)?.[0]?.what).toBe("ns1:Get");
  expect(pickSpan(spans[1]!, colB64)?.[0]?.what).toBe("ns1:pErr");
  expect(pickSpan(spans[2]!, 5)?.[0]?.what).toBe("ns1:pErr");
  expect(pickSpan(spans[4]!, 2)?.[0]?.what).toBe("ns1:pErr");
  expect(pickSpan(spans[4]!, colCloseGet)?.[0]?.what).toBe("ns1:Get");
});

test("several elements on one line: each picks itself, an attribute still offers the element's attributes, and the chip takes the first recognised value", () => {
  const b64 = Buffer.from('{"ok":true,"status":"ready"}', "utf8").toString("base64");
  const xml = `<root><a id="1" href="https://example.com/x">plain text</a><b code="z">${b64}</b><c/></root>`;
  const { ask } = open(xml);
  const col = (needle: string) => xml.indexOf(needle) + 1;

  expect((ask({ kind: "at", line: 1, column: col("<root>") }) as { picked: Picked }).picked.path).toBe("/root");
  expect((ask({ kind: "at", line: 1, column: col('id="1"') }) as { picked: Picked }).picked.path).toBe("/root/a");
  expect((ask({ kind: "at", line: 1, column: col("plain") }) as { picked: Picked }).picked.path).toBe("/root/a");
  expect((ask({ kind: "at", line: 1, column: col('code="z"') }) as { picked: Picked }).picked.path).toBe("/root/b");
  expect((ask({ kind: "at", line: 1, column: col(b64) }) as { picked: Picked }).picked.path).toBe("/root/b");
  expect((ask({ kind: "at", line: 1, column: col("<c/>") }) as { picked: Picked }).picked.path).toBe("/root/c");

  // On an attribute, Open with offers the element and its attributes.
  const partsA = (ask({ kind: "parts", lines: [1], column: col('id="1"') }) as Record<number, PartAt[]>)[1]!;
  expect(partsA.map((p) => p.what)).toEqual(["a", "@id", "@href"]);
  const partsB = (ask({ kind: "parts", lines: [1], column: col('code="z"') }) as Record<number, PartAt[]>)[1]!;
  expect(partsB.map((p) => p.what)).toEqual(["b", "@code"]);

  // Line 1 values list includes both <a>'s and <b>'s values so the first recognised value (b's base64) gets the chip.
  const vals = (ask({ kind: "values", lines: [1], all: false }) as Record<number, ValueAt[]>)[1]!;
  const firstGuess = vals.find((v) => guess(v.head, v.said, v) !== null);
  expect(firstGuess?.name).toBe("b");
  expect(guess(firstGuess!.head, firstGuess!.said, firstGuess!)?.what).toBe("base64");
});

test("mixed content and indented lines: leading indent picks the line's element, text after a child picks the parent", () => {
  const xml = "<root>\n  <p>hello <b>world</b> bye</p>\n</root>\n";
  const { ask } = open(xml);
  const line2 = xml.split("\n")[1]!;
  const at = (column: number) => (ask({ kind: "at", line: 2, column }) as { picked: Picked }).picked.path;
  expect(at(0), "leading indentation picks <p>, not <root>").toBe("/root/p");
  expect(at(line2.indexOf("hello"))).toBe("/root/p");
  expect(at(line2.indexOf("world"))).toBe("/root/p/b");
  expect(at(line2.indexOf("bye"))).toBe("/root/p");
});

test("range in a laid-out XML document maps back to the file's UTF-8 bytes as written (after a BOM and multi-byte chars)", () => {
  const pad = "x".repeat(2100);
  const xml = `\ufeff<?xml version="1.0"?><ns1:Get xmlns:ns1="urn:x" note="Größe"><ns1:pad>${pad}</ns1:pad><ns1:pErr>${B64}</ns1:pErr></ns1:Get>`;
  expect(wantsLayout(xml, "xml")).toBe(true);
  const { text: laid, ask } = open(xml, "xml", true);
  expect(laid).not.toBe(xml);

  // Full base64 selected in the layout -> exact file bytes.
  const b64At = laid.indexOf(B64);
  expect(b64At).toBeGreaterThan(0);
  const whole = ask({ kind: "range", from: b64At, to: b64At + B64.length }) as { from: number; to: number; length: number; line: number } | null;
  expect(whole).toMatchObject(bytesOf(xml, B64));

  // Part of the base64 selected in the layout -> exact substring bytes.
  const sub = B64.slice(12, 48);
  const subAt = laid.indexOf(sub);
  const part = ask({ kind: "range", from: subAt, to: subAt + sub.length }) as { from: number; to: number } | null;
  expect(part).toMatchObject(bytesOf(xml, sub));

  // An attribute value substring selected in the layout -> exact file bytes.
  const attrVal = "Größe";
  const attrAt = laid.indexOf(attrVal);
  const attrRange = ask({ kind: "range", from: attrAt, to: attrAt + attrVal.length }) as { from: number; to: number } | null;
  expect(attrRange).toMatchObject(bytesOf(xml, attrVal));
});

test("range in a laid-out JSON document maps back to the file's UTF-8 bytes as written", () => {
  const json = '\ufeff{"name":"Zoë","payload":"SGVsbG8gd29ybGQh"}';
  expect(wantsLayout(json, "json")).toBe(true);
  const { text: laid, ask } = open(json, "json", true);
  const piece = "SGVsbG8gd29ybGQh";
  const at = laid.indexOf(piece);
  expect(at).toBeGreaterThan(0);
  expect(ask({ kind: "range", from: at, to: at + piece.length })).toMatchObject(bytesOf(json, piece));
  const sub = "bG8gd29y";
  const subAt = laid.indexOf(sub);
  expect(ask({ kind: "range", from: subAt, to: subAt + sub.length })).toMatchObject(bytesOf(json, sub));
});

test("right edge of a line, empty lines inside a value, CRLF, BOM at offset 0, surrogate pairs, empty and cross-element ranges", () => {
  // Right edge (`col === line.length`) on SOAP lines 1 and 4 agrees between `at` and `partSpans`.
  const soap = open(SOAP);
  const len1 = SOAP_LINES[0]!.length;
  const len4 = SOAP_LINES[3]!.length;
  const spans1 = (soap.ask({ kind: "partSpans", lines: [1, 4] }) as Record<number, PartSpan[]>);
  const pickAt = (list: PartSpan[], lineText: string, col: number) => {
    const len = lineText.replace(/\r$/, "").length;
    let first = 0;
    while (first < len && lineText.charCodeAt(first) <= 32) first += 1;
    const at = first < len ? Math.max(first, Math.min(len - 1, Math.max(0, col))) : len;
    for (let i = list.length - 1; i >= 0; i -= 1) if (list[i]!.from <= at && at < list[i]!.to) return list[i]!.parts;
    return null;
  };
  expect((soap.ask({ kind: "at", line: 1, column: len1 }) as { picked: Picked }).picked.path).toBe("/ns1:Get/ns1:pErr");
  expect(pickAt(spans1[1]!, SOAP_LINES[0]!, len1)?.[0]?.what).toBe("ns1:pErr");
  expect((soap.ask({ kind: "at", line: 4, column: len4 }) as { picked: Picked }).picked.path).toBe("/ns1:Get");
  expect(pickAt(spans1[4]!, SOAP_LINES[3]!, len4)?.[0]?.what).toBe("ns1:Get");

  // Empty line inside a multi-line value still hits its enclosing span at column 0.
  const blank = open("<ns1:Get><ns1:pErr>ewog\n\nCn0=</ns1:pErr></ns1:Get>");
  const blankSpans = (blank.ask({ kind: "partSpans", lines: [2] }) as Record<number, PartSpan[]>)[2]!;
  expect(pickAt(blankSpans, "", 0)?.[0]?.what).toBe("ns1:pErr");

  // CRLF file: `at`, `parts`, and `range` with BOM at offset 0 and 4-byte emoji.
  const crlf = `\ufeff<root note="🚢"><pErr>ewog\r\nICJj\r\nCn0=</pErr></root>`;
  const crlfDoc = open(crlf);
  expect((crlfDoc.ask({ kind: "at", line: 2, column: 2 }) as { picked: Picked }).picked.path).toBe("/root/pErr");
  expect(crlfDoc.ask({ kind: "range", from: 0, to: 10 })).toMatchObject({ from: 0 });
  expect(crlfDoc.ask({ kind: "range", from: 5, to: 5 })).toBeNull();
  const crlfPiece = "ewog\r\nICJj\r\nCn0=";
  const crlfAt = crlf.indexOf(crlfPiece);
  expect(crlfDoc.ask({ kind: "range", from: crlfAt, to: crlfAt + crlfPiece.length })).toMatchObject(bytesOf(crlf, crlfPiece));

  // Selection spanning two elements in a laid-out XML document maps to the exact original file span.
  const pad = "x".repeat(2100);
  const big = `<root><a note="🚢">${pad}</a><b>${B64}</b></root>`;
  const laidDoc = open(big, "xml", true);
  const spanFrom = laidDoc.text.indexOf("xxx");
  const spanTo = laidDoc.text.indexOf("</b>") + 4;
  const origSpan = big.slice(big.indexOf("xxx"), big.indexOf("</b>") + 4);
  expect(laidDoc.ask({ kind: "range", from: spanFrom, to: spanTo })).toMatchObject(bytesOf(big, origSpan));
});
