/**
 * What the worker reads now (ux31, sections 8, 9 and 12): servers with variables and per operation, security
 * schemes and requirements, links, callbacks, webhooks, 2.0 form bodies, `info`'s facts; and the shape of a schema
 * (`allOf` merged, a choice told), the *Used by* index, a value made from a schema, and a page in one answer.
 */
import { expect, test } from "vitest";

import { SpecFiles, answerCall, type SpecIndex } from "./openapi";
import { DEEP_30_JSON, PETS_30_YAML } from "./openapi-fixture";

function opened(text: string, path = "spec.json"): { files: SpecFiles; index: SpecIndex } {
  const files = new SpecFiles(path);
  const answer = files.open(text);
  if (!answer.ok) throw new Error(answer.error);
  return { files, index: answer.index };
}

test("a schema that holds itself answers its row and stops", () => {
  const { files } = opened(DEEP_30_JSON);
  const charge = files.shape(files.root, { $ref: "#/components/schemas/Charge" });
  const parent = charge.props.find((p) => p.name === "parent")!;
  expect(parent.node).toEqual({ $ref: "#/components/schemas/Charge" });
  const { files: pets } = opened(PETS_30_YAML, "api/openapi.yaml");
  expect(pets.shape(pets.root, { $ref: "#/components/schemas/Pet" }).props.map((p) => p.name)).toContain("parent");
});

test("a schema's example closes where the schema comes round again, and a choice of a schema and empty is that schema", () => {
  const { files } = opened(DEEP_30_JSON);
  const sessions = new Map([[1, files]]);
  const page = answerCall(sessions, 1, { kind: "page", place: "schemas/Charge" }) as { sample: Record<string, unknown> };
  expect(page.sample.parent).toBeNull();
  expect(page.sample.description).toBe("A short description of the charge");
});
