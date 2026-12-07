/** XPath 1.0 over the outline (the XML view's design, 2026-11-23, sections 20 and 21). */
import { expect, test } from "vitest";

import { fixture } from "./doc-fixture";
import { readXml, nameOf, stringOf } from "./xml-outline";
import { XPathError, compile, run, type Answer } from "./xml-xpath";

const ORDER = readXml(fixture("order-4711.xml"));
const SMALL = readXml(
  [
    '<lib xmlns="urn:lib" xmlns:p="urn:p" xmlns:q="urn:p">',
    '  <book id="b1" xml:lang="en-GB"><title>One</title><price>10.5</price></book>',
    '  <book id="b2"><title>Two</title><price>20</price><!-- c --></book>',
    '  <p:note>n1</p:note>',
    '  <q:note>n2</q:note>',
    "  <?pi data?>",
    "</lib>",
  ].join("\n"),
);

const ask = (o: typeof SMALL, src: string, strict = false): Answer => run(o, compile(src), { strict });
const names = (o: typeof SMALL, src: string, strict = false) => {
  const a = ask(o, src, strict);
  if (a.type !== "nodes") throw new Error(`not nodes: ${a.type}`);
  return a.ids.map((id) => nameOf(o, id) || stringOf(o, id));
};
const value = (o: typeof SMALL, src: string) => {
  const a = ask(o, src);
  return a.type === "nodes" ? null : a.text;
};
const refused = (src: string): { message: string; at: number } => {
  try {
    run(SMALL, compile(src));
  } catch (cause) {
    if (cause instanceof XPathError) return { message: cause.message, at: cause.at };
    throw cause;
  }
  throw new Error(`${src} answered`);
};

test("a name matches as the document writes it; strictly, XPath's own rule finds nothing under a default namespace", () => {
  expect(names(ORDER, "//ORDER_ITEM")).toEqual(["ORDER_ITEM", "ORDER_ITEM"]);
  expect(names(ORDER, "//ORDER_ITEM", true)).toEqual([]);
  expect(value(ORDER, "count(//ORDER_ITEM[QUANTITY > 10]/LINE_ITEM_ID)")).toBe(String(names(ORDER, "//ORDER_ITEM[QUANTITY > 10]/LINE_ITEM_ID").length));
});

test("a prefix finds its namespace's elements whatever prefix the document wrote for it", () => {
  expect(names(SMALL, "//p:note")).toEqual(["p:note", "q:note"]);
  expect(names(SMALL, "//q:*")).toEqual(["p:note", "q:note"]);
  expect(refused("//z:note").message).toBe("The document binds no prefix z:. It binds xml:, p:, q:.");
});

test("each axis, in document order, a reverse axis counted nearest first", () => {
  expect(names(SMALL, "//book[2]/preceding-sibling::*[1]/@id")).toEqual(["id"]);
  expect(value(SMALL, "string(//book[2]/preceding-sibling::*[1]/@id)")).toBe("b1");
  expect(names(SMALL, "//title[.='Two']/ancestor::*")).toEqual(["lib", "book"]);
  expect(value(SMALL, "name(//title[.='Two']/ancestor::*[1])")).toBe("book");
  expect(names(SMALL, "//book[1]/following::title")).toEqual(["title"]);
  expect(names(SMALL, "//price[.='20']/preceding::title")).toEqual(["title", "title"]);
  expect(names(SMALL, "//book[1]/following-sibling::book/title")).toEqual(["title"]);
  expect(names(SMALL, "/lib/book/self::book")).toHaveLength(2);
  expect(names(SMALL, "//title/..")).toEqual(["book", "book"]);
  expect(names(SMALL, "//book[1]/descendant-or-self::*")).toEqual(["book", "title", "price"]);
  expect(names(SMALL, "//book/@*")).toEqual(["id", "xml:lang", "id"]);
  expect(names(SMALL, "/lib/@*")).toEqual([]);
  expect(names(SMALL, "//comment()")).toEqual([" c "]);
  expect(names(SMALL, "//processing-instruction('pi')")).toEqual(["pi"]);
  expect(names(SMALL, "(//title | //price)")).toEqual(["title", "price", "title", "price"]);
  expect(names(SMALL, "//book[last()]/title")).toEqual(["title"]);
  expect(value(SMALL, "string(//book[position() = 2]/title)")).toBe("Two");
});

test("//x[1] is the first x of each parent, not the first of the document", () => {
  expect(names(SMALL, "//title[1]")).toHaveLength(2);
  expect(names(SMALL, "(//title)[1]")).toHaveLength(1);
});

test("a query stops at its budget and says so", () => {
  let stopped: XPathError | null = null;
  try {
    run(ORDER, compile("//*[. = //bmecat:CITY]"), { budget: 100_000 });
  } catch (cause) {
    stopped = cause as XPathError;
  }
  expect(stopped?.budget).toBe(true);
  expect(stopped?.message).toBe("Stopped: the query looked at more of the document than knobas lets one query look at.");
});
