/**
 * An OpenAPI spec read for its view (ux18): what is recognised as a spec, what its index and operations hold for
 * Swagger 2.0 and OpenAPI 3.0 and 3.1 in YAML and JSON, how refs resolve (in the file, into another file, never to
 * a URL or out of the repository), and what a broken or unsupported file answers.
 */
import { expect, test } from "vitest";

import { SpecFiles, parseDoc, pointer, refTarget, type SpecIndex } from "./openapi";
import { BROKEN_YAML, ITEMS_YAML, ORDER_YAML, PETS_30_YAML, SPLIT_31_YAML } from "./openapi-fixture";

function opened(path: string, text: string): { files: SpecFiles; index: SpecIndex } {
  const files = new SpecFiles(path);
  const answer = files.open(text);
  if (!answer.ok) throw new Error(answer.error);
  return { files, index: answer.index };
}

test("a ref into another file asks for it, then resolves from it; refs inside it are read from there", () => {
  const { files } = opened("api/spec.yaml", SPLIT_31_YAML);
  expect(files.resolve("api/spec.yaml", "./schemas/order.yaml#/Order")).toEqual({ need: "api/schemas/order.yaml" });
  expect(files.addFile("api/schemas/order.yaml", ORDER_YAML)).toEqual({ ok: true });
  const order = files.resolve("api/spec.yaml", "./schemas/order.yaml#/Order");
  expect(order).toMatchObject({ ok: true, base: "api/schemas/order.yaml" });
  // `#/Line` inside order.yaml is order.yaml's.
  expect(files.resolve("api/schemas/order.yaml", "#/Line")).toMatchObject({ ok: true, node: { type: "object" }, base: "api/schemas/order.yaml" });
  expect(files.pathItem({ path: "/items", ref: "./paths/items.yaml" })).toEqual({ need: "api/paths/items.yaml" });
  files.addFile("api/paths/items.yaml", ITEMS_YAML);
  const items = files.pathItem({ path: "/items", ref: "./paths/items.yaml" });
  expect(items).toMatchObject({ ok: true, ops: [{ method: "get", path: "/items", summary: "List items", base: "api/paths/items.yaml" }] });
});

test("a ref to a URL is never followed, and one out of the repository is refused", () => {
  const { files } = opened("api/spec.yaml", SPLIT_31_YAML);
  expect(files.resolve("api/spec.yaml", "https://example.com/schemas/far.json")).toEqual({ ok: false, error: "https://example.com/schemas/far.json is outside the repository; knobas does not fetch it." });
  expect(files.resolve("api/spec.yaml", "../../../outside.yaml#/X")).toEqual({ ok: false, error: "../../../outside.yaml#/X points outside the repository." });
  expect(refTarget("a/b/spec.yaml", "../c/./d.yaml#/X")).toEqual({ ok: true, file: "a/c/d.yaml", pointer: "/X" });
  expect(refTarget("spec.yaml", "/top.yaml")).toEqual({ ok: true, file: "top.yaml", pointer: "" });
});

test("a ref cycle resolves one step at a time: the schema that holds itself is the node it points at", () => {
  const { files } = opened("api/openapi.yaml", PETS_30_YAML);
  const pet = files.resolve("api/openapi.yaml", "#/components/schemas/Pet");
  expect(pet).toMatchObject({ ok: true });
  const parent = (pet as { node: { properties: { parent: { $ref: string } } } }).node.properties.parent;
  expect(files.resolve("api/openapi.yaml", parent.$ref)).toEqual(pet);
  // A JSON pointer reads escaped names.
  expect(pointer({ "a/b": { "c~d": 1 } }, "/a~1b/c~0d")).toBe(1);
});

test("a file that does not parse says why and on which line, YAML or JSON", () => {
  const broken = new SpecFiles("broken.yaml").open(BROKEN_YAML);
  expect(broken).toMatchObject({ ok: false, line: 7 });
  expect(parseDoc(`{\n  "openapi": "3.0.0",\n  "info": {]\n}`, "x.json")).toMatchObject({ ok: false, line: 3 });
});
