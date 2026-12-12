/**
 * The query field's engine against the table it shares with the file pipeline's XPath step (#2901,
 * `fixtures/doc/xpath-table.json`): the step is a port of this engine, and the same table runs through it in
 * `crates/knobas-app/src/file_pipeline/xpath/tests.rs`, so both find the same.
 */
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { expect, test } from "vitest";

import { fixture } from "./doc-fixture";
import { CDATA, COMMENT, DOC, EL, PI, TEXT, nameOf, readXml, stringOf, type XmlOutline } from "./xml-outline";
import { XPathError, compile, run } from "./xml-xpath";

interface Case {
  doc: string;
  xpath: string;
  nodes?: string[];
  value?: string;
  error?: string;
  at?: number;
}
interface Table {
  documents: Record<string, string[] | { fixture: string }>;
  cases: Case[];
}

const TABLE = JSON.parse(readFileSync(resolve(__dirname, "../../../../fixtures/doc/xpath-table.json"), "utf8")) as Table;
const docs = new Map(Object.entries(TABLE.documents).map(([name, d]) => [name, readXml(Array.isArray(d) ? d.join("\n") : fixture(d.fixture))]));

/** A node as the table writes it. */
function written(o: XmlOutline, id: number): string {
  if (id >= o.n) return `@${nameOf(o, id)}=${stringOf(o, id)}`;
  const t = o.type[id];
  if (t === EL) return `<${nameOf(o, id)}>`;
  if (t === DOC) return "/";
  if (t === COMMENT) return `<!--${stringOf(o, id)}-->`;
  if (t === PI) return `<?${nameOf(o, id)} ${stringOf(o, id)}?>`;
  if (t === TEXT || t === CDATA) return stringOf(o, id);
  return "?";
}

/** What the field answers for a case, as the table writes it. */
function answered(c: Case): Pick<Case, "nodes" | "value" | "error" | "at"> {
  const o = docs.get(c.doc)!;
  try {
    const a = run(o, compile(c.xpath));
    return a.type === "nodes" ? { nodes: a.ids.map((id) => written(o, id)) } : { value: a.text };
  } catch (cause) {
    if (cause instanceof XPathError) return { error: cause.message, at: cause.at };
    throw cause;
  }
}

test("the table holds cases of every kind it names", () => {
  expect(TABLE.cases.filter((c) => c.nodes !== undefined).length).toBeGreaterThan(20);
  expect(TABLE.cases.filter((c) => c.value !== undefined).length).toBeGreaterThan(20);
  expect(TABLE.cases.filter((c) => c.error !== undefined).length).toBeGreaterThan(4);
});

test.each(TABLE.cases.map((c) => [c.doc, c.xpath, c] as const))("%s: %s", (_doc, _xpath, c) => {
  const want = c.nodes !== undefined ? { nodes: c.nodes } : c.value !== undefined ? { value: c.value } : { error: c.error, at: c.at };
  expect(answered(c)).toEqual(want);
});
