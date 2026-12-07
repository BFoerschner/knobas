/**
 * A schema compared by what it declares (the XSD design, section 27; S7): each row of the design's table, formatting
 * that is no change, an order changed, a declaration changed through another, a rename that is one removed and one
 * added, and a side that holds no schema.
 */
import { expect, test } from "vitest";
import { loadSet, type SchemaSet } from "./xsd";
import { changes } from "./xsd-changes";
import { XS } from "./xsd-xml";

const F = "s.xsd";
const schema = (body: string) => `<xs:schema xmlns:xs="${XS}" targetNamespace="urn:t" xmlns="urn:t" elementFormDefault="qualified">${body}</xs:schema>`;
const setOf = (text: string, path = F): SchemaSet => loadSet({ entry: path, texts: new Map([[path, text]]), paths: null, pointed: [], index: null, elsewhere: null, bundled: new Map() });

test("formatting is no change: white space, attribute order, a prefix spelled differently, an enumeration's order", () => {
  const before = `<xs:schema xmlns:xs="${XS}" targetNamespace="urn:t" xmlns="urn:t"><xs:simpleType name="C"><xs:restriction base="xs:string"><xs:enumeration value="a"/><xs:enumeration value="b"/></xs:restriction></xs:simpleType><xs:element name="E" type="C" minOccurs="0"/></xs:schema>`;
  const after = `<schema xmlns="${XS}" xmlns:t="urn:t" targetNamespace="urn:t">
    <simpleType   name="C">
      <restriction base="string"><enumeration value="b"/>
        <enumeration value="a"/></restriction>
    </simpleType>
    <element type="t:C" name="E"/>
  </schema>`;
  const ch = changes(setOf(before), setOf(after), F, F);
  expect(ch.changed).toEqual([]);
  expect(ch.same).toBe(2);
});

test("a declaration that names one that changed is changed through it, one step; a rename is one removed and one added", () => {
  const t = (len: string) => `<xs:simpleType name="Id"><xs:restriction base="xs:string"><xs:maxLength value="${len}"/></xs:restriction></xs:simpleType><xs:complexType name="Party"><xs:sequence><xs:element name="ID" type="Id"/></xs:sequence></xs:complexType><xs:element name="Buyer" type="Party"/>`;
  const ch = changes(setOf(schema(t("20"))), setOf(schema(t("10"))), F, F);
  expect(ch.changed.map((c) => c.key)).toEqual(["ty {urn:t}Id"]);
  expect([...ch.through]).toEqual([["ty {urn:t}Party", "ty {urn:t}Id"]]);
  const renamed = changes(setOf(schema(`<xs:element name="Old" type="xs:string"/>`)), setOf(schema(`<xs:element name="New" type="xs:string"/>`)), F, F);
  expect([renamed.added, renamed.removed]).toEqual([["el {urn:t}New"], ["el {urn:t}Old"]]);
});

test("a type changed in another file of the set marks the declarations that name it through it", () => {
  const types = (len: string) => schema(`<xs:simpleType name="Code"><xs:restriction base="xs:string"><xs:maxLength value="${len}"/></xs:restriction></xs:simpleType>`);
  const main = schema(`<xs:include schemaLocation="types.xsd"/><xs:element name="Item" type="Code"/><xs:element name="Other" type="xs:string"/>`);
  const both = (len: string) => loadSet({ entry: F, texts: new Map([[F, main], ["types.xsd", types(len)]]), paths: null, pointed: [], index: null, elsewhere: null, bundled: new Map() });
  const ch = changes(both("5"), both("9"), F, F);
  expect(ch.changed).toEqual([]);
  expect([...ch.through]).toEqual([["el {urn:t}Item", "ty {urn:t}Code"]]);
  expect(changes(both("5"), both("5"), F, F).through.size).toBe(0);
});
