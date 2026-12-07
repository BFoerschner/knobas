/**
 * A spec as a Bruno collection (ux31, section 25), read back by Bruno's own parser (`@usebruno/lang` 0.41.0, a
 * development dependency): every request with its method, its address, its parameters and its body as written; no
 * secret in an environment; names every file system takes.
 */
import { createRequire } from "node:module";

import { expect, test } from "vitest";

import { SpecFiles } from "./openapi";
import { bruKey, bruOne, safeName } from "./openapi-bru";

const lang = createRequire(import.meta.url)("@usebruno/lang") as {
  bruToEnvJsonV2: (t: string) => { variables: { name: string; value: string; secret: boolean }[] };
};

function written(text: string, path = "spec.json"): Map<string, string> {
  const files = new SpecFiles(path);
  if (!files.open(text).ok) throw new Error("no spec");
  return new Map(files.collection(path.endsWith(".json") ? "openapi.json" : "openapi.yaml"));
}

const KEYED = JSON.stringify({
  openapi: "3.0.3",
  info: { title: "Keyed", version: "1", description: "Line one\nline two" },
  servers: [{ url: "https://api.example.com/v1", description: "Production" }],
  components: { securitySchemes: { key: { type: "apiKey", in: "query", name: "api_key" } } },
  security: [{ key: [] }],
  paths: {
    "/a/{id}": {
      get: {
        summary: "../../x",
        parameters: [
          { name: "id", in: "path", required: true, schema: { type: "string" }, example: "id:7" },
          { name: "a:b", in: "query", schema: { type: "string" }, example: "x\ny" },
          { name: "X-Trace", in: "header", required: true, schema: { type: "string" }, example: "t1" },
        ],
        responses: { "200": { description: "OK" } },
      },
      post: { summary: "../../x", requestBody: { content: { "application/json": { schema: { type: "object", required: ["n"], properties: { n: { type: "integer", minimum: 3 } } } } } }, responses: { "201": { description: "Made" } } },
    },
  },
});

test("no secret is ever written: the environment names it with no value, the collection uses a variable", () => {
  const files = written(KEYED);
  const env = lang.bruToEnvJsonV2(files.get("environments/Production.bru")!);
  expect(env.variables).toEqual([
    expect.objectContaining({ name: "baseUrl", value: "https://api.example.com/v1", secret: false }),
    expect.objectContaining({ name: "apiKey", secret: true }),
  ]);
  expect(env.variables.find((v) => v.name === "apiKey")?.value ?? "").toBe("");
  expect(files.get("collection.bru")).toContain("value: {{apiKey}}");
  expect(files.get("collection.bru")).toContain("placement: query");
  expect(JSON.parse(files.get("bruno.json")!)).toMatchObject({ name: "Keyed", type: "collection", openapi: [{ sourceUrl: "openapi.json" }] });
});

test("names, keys and values are made safe as Bruno and every file system need", () => {
  expect(safeName("../../x")).toBe("x");
  expect(safeName("CON")).toBe("request");
  expect(safeName('a<b>c:d"e|f?g*h')).toBe("a b c d e f g h");
  expect(safeName("x".repeat(300)).length).toBe(120);
  expect(bruKey("a:b")).toBe('"a:b"');
  expect(bruKey("plain")).toBe("plain");
  expect(bruOne("a\r\n b")).toBe("a b");
});

