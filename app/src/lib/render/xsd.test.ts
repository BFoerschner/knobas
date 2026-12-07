import { describe, expect, test } from "vitest";

import { childElements, elType, keyOfPlace, labelOfKey, placeOf, shape, type ElementDecl } from "./xsd";
import { family, loadAll } from "./xsd-fixture";
import { ns } from "./xml-names";

describe("what an element holds, merged and in order (section 10)", () => {
  test("ORDER holds its header, its list of items and its summary, each once, and its attributes first", () => {
    const set = family("opentrans-2.1");
    const order = set.comps.get(keyOfPlace(set, "el/ORDER")!) as ElementDecl;
    const s = shape(set, elType(set, order).def)!;
    expect(s.attrs.map((a) => ("at" in a ? a.at.name : "?"))).toEqual(["version", "type"]);
    expect(childElements(set, s.content).map((c) => [labelOfKey(set, `el ${c.el.ref}`), c.min, c.max])).toEqual([
      ["ORDER_HEADER", 1, 1],
      ["ORDER_ITEM_LIST", 1, 1],
      ["ORDER_SUMMARY", 1, 1],
    ]);
  });
});

describe("places", () => {
  test("a place with a prefix round trips, and a name the set does not have answers nothing", () => {
    const set = family("opentrans-2.1");
    for (const place of ["el/ORDER", "el/bmecat:PRODUCT_DETAILS", "type/bmecat:dtSTRING", "type/typeOPENTRANS_version"]) {
      const key = keyOfPlace(set, place);
      expect(key, place).not.toBeNull();
      expect(placeOf(set, key!)).toBe(place);
    }
    expect(keyOfPlace(set, "el/NO_SUCH_ELEMENT")).toBeNull();
    expect(keyOfPlace(set, "el/nope:ORDER")).toBeNull();
  });
});

describe("files with no namespace, cycles and redefinitions (section 18)", () => {
  const xs = `xmlns:xs="${ns("www.w3.org/2001/XMLSchema")}"`;
  test("a chameleon include takes its includer's namespace, its unprefixed names with it", () => {
    const files = new Map([
      ["main.xsd", `<xs:schema ${xs} xmlns="urn:a" targetNamespace="urn:a"><xs:include schemaLocation="c.xsd"/><xs:element name="root" type="T"/></xs:schema>`],
      ["c.xsd", `<xs:schema ${xs}><xs:complexType name="T"><xs:sequence><xs:element name="x" type="xs:string"/></xs:sequence></xs:complexType></xs:schema>`],
    ]);
    const { set } = loadAll(files, "main.xsd");
    expect(set.comps.has("ty {urn:a}T")).toBe(true);
    expect(set.missing.size).toBe(0);
  });
  test("A imports B imports A: each file read once", () => {
    const files = new Map([
      ["a.xsd", `<xs:schema ${xs} targetNamespace="urn:a"><xs:import namespace="urn:b" schemaLocation="b.xsd"/><xs:element name="a"/></xs:schema>`],
      ["b.xsd", `<xs:schema ${xs} targetNamespace="urn:b"><xs:import namespace="urn:a" schemaLocation="a.xsd"/><xs:element name="b"/></xs:schema>`],
    ]);
    const { set } = loadAll(files, "a.xsd");
    expect(set.docs.map((d) => d.path)).toEqual(["a.xsd", "b.xsd"]);
  });
  test("a redefined type keeps the original it replaced", () => {
    const files = new Map([
      ["main.xsd", `<xs:schema ${xs} targetNamespace="urn:a" xmlns="urn:a"><xs:redefine schemaLocation="base.xsd"><xs:simpleType name="Code"><xs:restriction base="Code"><xs:maxLength value="3"/></xs:restriction></xs:simpleType></xs:redefine></xs:schema>`],
      ["base.xsd", `<xs:schema ${xs} targetNamespace="urn:a"><xs:simpleType name="Code"><xs:restriction base="xs:string"/></xs:simpleType></xs:schema>`],
    ]);
    const { set } = loadAll(files, "main.xsd");
    const code = set.comps.get("ty {urn:a}Code")!;
    expect(code.over).toBe("redefine");
    expect(code.original?.file).toBe("base.xsd");
  });
});

test("an extension of an extension answers three types' rows in order (section 10)", () => {
  const xs = `xmlns:xs="${ns("www.w3.org/2001/XMLSchema")}"`;
  const files = new Map([
    [
      "m.xsd",
      `<xs:schema ${xs} targetNamespace="urn:a" xmlns="urn:a" elementFormDefault="qualified">
  <xs:complexType name="A"><xs:sequence><xs:element name="a" type="xs:string"/></xs:sequence><xs:attribute name="ida"/></xs:complexType>
  <xs:complexType name="B"><xs:complexContent><xs:extension base="A"><xs:sequence><xs:element name="b" type="xs:string"/></xs:sequence><xs:attribute name="idb"/></xs:extension></xs:complexContent></xs:complexType>
  <xs:complexType name="C"><xs:complexContent><xs:extension base="B"><xs:sequence><xs:element name="c" type="xs:string"/></xs:sequence></xs:extension></xs:complexContent></xs:complexType>
  <xs:complexType name="R"><xs:complexContent><xs:restriction base="A"><xs:sequence><xs:element name="a" type="xs:string"/></xs:sequence><xs:attribute name="ida" use="prohibited"/></xs:restriction></xs:complexContent></xs:complexType>
</xs:schema>`,
    ],
  ]);
  const { set } = loadAll(files, "m.xsd");
  const c = shape(set, set.comps.get("ty {urn:a}C") as never)!;
  expect(childElements(set, c.content).map((k) => k.el.name)).toEqual(["a", "b", "c"]);
  expect(c.attrs.map((a) => ("at" in a ? a.at.name : ""))).toEqual(["ida", "idb"]);
  expect(c.chain.map((s) => s.name)).toEqual(["B", "A"]);
  const r = shape(set, set.comps.get("ty {urn:a}R") as never)!;
  expect(childElements(set, r.content).map((k) => k.el.name)).toEqual(["a"]);
  expect(r.attrs).toEqual([]);
});
