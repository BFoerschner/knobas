import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { expect, test } from "vitest";

import { answerDoc, type Crumb, type DocOpened, type DocSessions, type ValueAt } from "./doc-model";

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
