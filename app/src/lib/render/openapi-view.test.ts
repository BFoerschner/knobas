/**
 * What the OpenAPI view draws from an index (ux18): its groups, the filter's rows and a schema's one line; and which
 * files the registry gives the OpenAPI renderer, by what they hold.
 */
import { expect, test } from "vitest";

import { SpecFiles, type SpecIndex } from "./openapi";
import { PETS_30_YAML } from "./openapi-fixture";
import { groupsOf, haystack, rowsOf, terms, type Row } from "./openapi-view";

function indexOf(text: string): SpecIndex {
  const answer = new SpecFiles("spec.yaml").open(text);
  if (!answer.ok) throw new Error(answer.error);
  return answer.index;
}

const none = { ops: new Set<number>(), refs: new Set<string>(), schemas: new Set<string>() };
const hays = (index: SpecIndex) => new Map(index.ops.map((op) => [op, haystack(op)]));
const shape = (rows: Row[]) =>
  rows.map((r) =>
    r.kind === "group" ? `# ${r.group.name} ${r.shown}` : r.kind === "op" ? `${r.op.method} ${r.op.path}` : r.kind === "schema" ? `s ${r.name}` : r.kind === "shead" ? `# Schemas ${r.shown}` : r.kind,
  );

test("the filter keeps the endpoints every word finds in their method, path, summary, tag or operationId, and the schemas it names", () => {
  const index = indexOf(PETS_30_YAML);
  const groups = groupsOf(index);
  const rows = (typed: string) => shape(rowsOf(groups, hays(index), index.schemas, terms(typed), none));
  expect(rows("delete")).toEqual(["# pets 1", "delete /pets/{petId}"]);
  expect(rows("GET petid")).toEqual(["# pets 1", "get /pets/{petId}"]);
  expect(rows("inventory")).toEqual(["# store 1", "get /store/inventory"]);
  expect(rows("listpets")).toEqual(["# pets 1", "get /pets"]);
  expect(rows("store")).toEqual(["# store 1", "get /store/inventory"]);
  expect(rows("owner")).toEqual(["# Schemas 1", "s Owner"]);
  expect(rows("nothing-like-this")).toEqual([]);
});

