import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { expect, test } from "vitest";

import { answerDoc, type Crumb, type DocOpened, type DocSessions, type PartAt, type PartSpan, type Picked, type ValueAt } from "./doc-model";

const EXPORT = readFileSync(resolve(__dirname, "../../../../fixtures/doc/files/tidewater/ledger-api/exports/orders-2026-11.json"), "utf8");
const lineOf = (needle: string) => EXPORT.slice(0, EXPORT.indexOf(needle)).split("\n").length;

function session(text = EXPORT, as: "json" | "jsonl" = "json") {
  const sessions: DocSessions = new Map();
  const opened = answerDoc(sessions, 1, { kind: "open", text, as }) as DocOpened;
  return { opened, ask: (call: Parameters<typeof answerDoc>[2]) => answerDoc(sessions, 1, call) };
}

test("a string's value is taken by its bytes inside its quotes, read as a JSON string; its sibling type says what it is", () => {
  const { ask } = session();
  const line = lineOf('"content": "JVBERi0x');
  const values = (ask({ kind: "values", lines: [line], all: false }) as Record<number, ValueAt[]>)[line]!;
  expect(values).toHaveLength(1);
  const v = values[0]!;
  expect(v.read).toBe("json_string");
  expect(v.said.mime).toBe("application/pdf");
  expect(v.field).toBe("attachments[].content");
  expect(new TextDecoder().decode(new TextEncoder().encode(EXPORT).slice(v.from, v.to)).startsWith("JVBERi0x")).toBe(true);
  // A short string has no chip unless all are asked for.
  const short = lineOf('"currency": "EUR"');
  expect((ask({ kind: "values", lines: [short], all: false }) as Record<number, ValueAt[]>)[short]).toEqual([]);
  expect((ask({ kind: "values", lines: [short], all: true }) as Record<number, ValueAt[]>)[short]).toHaveLength(1);
});

test("a line-delimited file: each line's value is its own, the way down starting at its line", () => {
  const { opened, ask } = session('{"a": {"b": 1,\n"c": 2}}\n{"a": 3}\n', "jsonl");
  expect(opened.error).toBeNull();
  const at = ask({ kind: "at", line: 2 }) as { crumbs: Crumb[] };
  expect(at.crumbs.map((c) => c.name)).toEqual(["line 1", "a", "c"]);
});

test("an object or list written on one line inside a longer JSON document: a press picks the innermost value at its column", () => {
  const doc = '{\n  "meta": {"a": 1, "b": "SGVsbG8gd29ybGQh"},\n  "list": [10, {"c": "d29ybGQ="}],\n  "nested": {"x": {\n\n  }}\n}\n';
  const lines = doc.split("\n");
  const { ask } = session(doc, "json");

  const colA = lines[1]!.indexOf('"a"') + 1;
  const colB = lines[1]!.indexOf("SGVsbG8") + 2;
  const colMeta = lines[1]!.indexOf('"meta"') + 1;
  expect((ask({ kind: "at", line: 2, column: colMeta }) as { picked: Picked }).picked.path).toBe(".meta");
  expect((ask({ kind: "at", line: 2, column: colA }) as { picked: Picked }).picked.path).toBe(".meta.a");
  expect((ask({ kind: "at", line: 2, column: colB }) as { picked: Picked }).picked.path).toBe(".meta.b");
  expect(ask({ kind: "like", line: 2, column: colB })).toBe(".meta.b");

  // Values and parts at column on line 2 find `.meta.b` specifically.
  const valsB = (ask({ kind: "values", lines: [2], all: true, column: colB }) as Record<number, ValueAt[]>)[2]!;
  expect(valsB).toHaveLength(1);
  expect(valsB[0]!.name).toBe("b");
  const partsB = (ask({ kind: "parts", lines: [2], column: colB }) as Record<number, PartAt[]>)[2]!;
  expect(partsB).toHaveLength(1);
  expect(partsB[0]).toMatchObject({ what: "b", read: "json_string" });

  // Spans on line 2 distinguish meta, a, and b synchronously.
  const spans = (ask({ kind: "partSpans", lines: [2] }) as Record<number, PartSpan[]>)[2]!;
  const pickSpan = (col: number) => {
    for (let i = spans.length - 1; i >= 0; i -= 1) if (spans[i]!.from <= col && col < spans[i]!.to) return spans[i]!.parts;
    return null;
  };
  expect(pickSpan(colMeta)?.[0]?.what).toBe("meta");
  expect(pickSpan(colA)?.[0]?.what).toBe("a");
  expect(pickSpan(colB)?.[0]?.what).toBe("b");

  // On line 3's compact array: 10 vs c.
  const col10 = lines[2]!.indexOf("10");
  const colC = lines[2]!.indexOf("d29ybGQ=");
  expect((ask({ kind: "at", line: 3, column: col10 }) as { picked: Picked }).picked.path).toBe(".list[0]");
  expect((ask({ kind: "at", line: 3, column: colC }) as { picked: Picked }).picked.path).toBe(".list[1].c");

  // On a blank line inside a nested object that started later on line 4: line-only finds `.nested.x`, not `.nested`.
  expect((ask({ kind: "at", line: 5 }) as { picked: Picked }).picked.path).toBe(".nested.x");
});
