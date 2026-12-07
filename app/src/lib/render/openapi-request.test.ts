/**
 * A request from the API explorer (ux31, sections 14 and 21): the value a field starts with, the address as it goes
 * out, a missing path value named, the body left off a GET, a secret as dots on the line and as a variable in curl,
 * and the curl text surviving the shell.
 */
import { execFileSync } from "node:child_process";

import { expect, test } from "vitest";

import type { Operation, Scheme } from "./openapi";
import {
  MANUAL_API_KEY,
  curl,
  outgoing,
  requestLine,
  resolveScheme,
  shownHeaders,
  startDraft,
  type RequestDraft,
} from "./openapi-request";

const op = (o: Partial<Operation>): Operation => ({
  i: 0, method: "get", path: "/app/rest/builds/{buildLocator}", summary: "", description: "", operationId: null, deprecated: false,
  parameters: [], body: null, responses: [{ status: "200", description: "", content: [{ type: "application/json", schema: null, examples: [] }], headers: [], links: [], ref: null }],
  security: [], servers: [], callbacks: [], externalDocs: null, webhook: false, base: "spec.json", ...o,
});
const scheme = (s: Partial<Scheme>): Scheme => ({ name: "key", type: "apiKey", scheme: "", in: "query", keyName: "api_key", bearerFormat: "", description: "", flows: [], ...s });

test("a GET carries no body; a POST carries its body and its type; a relative or empty server blocks the send", () => {
  const post = op({ method: "post", path: "/v1/charges", body: { description: "", required: true, ref: null, content: [{ type: "application/json", schema: null, examples: [] }] } });
  const draft: RequestDraft = { server: { kind: "spec", index: 0, variables: {} }, scheme: null, params: [], media: "application/json", body: '{"a":1}' };
  const out = outgoing(post, draft, "https://api.example.com", null);
  expect(out.body).toBe('{"a":1}');
  expect(out.headers).toContainEqual(["Content-Type", "application/json"]);
  expect(out.safe).toBe(false);
  expect(out.local).toBe(false);
  expect(outgoing(op({}), draft, "https://api.example.com", null).body).toBeNull();
  expect(outgoing(op({}), draft, "/v2", null).blocked).toMatch(/relative/);
  expect(outgoing(op({}), draft, "", null).blocked).toMatch(/names no server/);
  expect(outgoing(op({}), draft, "http://127.0.0.1:8111", null).local).toBe(true);
  expect(outgoing(op({}), draft, "http://127.evil.example", null).local).toBe(false);
});

test("a query key is dots on the line and $API_KEY in curl; a bearer token and Basic are variables too", () => {
  const draft = startDraft(op({}), {}, "key");
  draft.params = [];
  const withKey = outgoing(op({ path: "/x" }), draft, "https://api.example.com", scheme({}));
  expect(requestLine(withKey)).toBe("GET https://api.example.com/x?api_key=••••••••");
  expect(curl(withKey)).toContain('"https://api.example.com/x?api_key=$API_KEY"');
  const bearer = outgoing(op({ path: "/x" }), draft, "https://api.example.com", scheme({ name: "b", type: "http", scheme: "bearer" }));
  expect(curl(bearer)).toContain('-H "Authorization: Bearer $TOKEN"');
  const basic = outgoing(op({ path: "/x" }), draft, "https://api.example.com", scheme({ name: "u", type: "http", scheme: "basic" }));
  expect(curl(basic)).toContain('-u "$USER:$PASSWORD"');
  const cookie = outgoing(op({ path: "/x" }), draft, "https://api.example.com", scheme({ in: "cookie", keyName: "sid" }));
  expect(curl(cookie)).toContain('-H "Cookie: sid=$API_KEY"');
});

test("a body with a single quote survives the shell as curl writes it", () => {
  const post = op({ method: "post", path: "/x" });
  const draft: RequestDraft = { server: { kind: "spec", index: 0, variables: {} }, scheme: null, params: [], media: "application/json", body: `{"name":"O'Brien","n":"$HOME \\ \`x\`"}` };
  const text = curl(outgoing(post, draft, "https://api.example.com", null));
  const data = text.split("--data ")[1]!;
  // printf through sh -c reads the word back as the body it was.
  expect(execFileSync("sh", ["-c", `printf %s ${data}`]).toString()).toBe(draft.body);
});

test("no writer ever prints a secret's value: an outgoing request holds none to print", () => {
  for (const s of [scheme({}), scheme({ in: "header", keyName: "X-Key" }), scheme({ name: "b", type: "http", scheme: "bearer" }), scheme({ name: "u", type: "http", scheme: "basic" })]) {
    const out = outgoing(op({ path: "/x" }), startDraft(op({}), {}, s.name), "https://api.example.com", s);
    const all = `${requestLine(out)}\n${curl(out)}\n${JSON.stringify(out)}`;
    expect(all).not.toMatch(/tok|secret-value|s3cret/);
    for (const [, v] of out.headers) if (typeof v !== "string") expect(Object.keys(v).sort()).toEqual(v.cookie === undefined ? ["scheme", "secret"] : ["cookie", "scheme", "secret"]);
  }
});

test("manual API key flows through outgoing, requestLine, shownHeaders, and curl, and blocks a blank key name", () => {
  const baseOp = op({ path: "/items" });
  const draft = startDraft(baseOp, {}, MANUAL_API_KEY);
  draft.params = [];

  const hdrScheme = resolveScheme(MANUAL_API_KEY, [], { in: "header", name: "X-API-Key" })!;
  const hdrOut = outgoing(baseOp, draft, "https://api.example.com", hdrScheme);
  expect(hdrOut.blocked).toBeNull();
  expect(shownHeaders(hdrOut)).toContainEqual(["X-API-Key", "••••••••"]);
  expect(curl(hdrOut)).toContain('-H "X-API-Key: $API_KEY"');

  const qryScheme = resolveScheme(MANUAL_API_KEY, [], { in: "query", name: "token" })!;
  const qryOut = outgoing(baseOp, draft, "https://api.example.com", qryScheme);
  expect(qryOut.blocked).toBeNull();
  expect(requestLine(qryOut)).toBe("GET https://api.example.com/items?token=••••••••");
  expect(curl(qryOut)).toContain('"https://api.example.com/items?token=$API_KEY"');

  const blankScheme = resolveScheme(MANUAL_API_KEY, [], { in: "header", name: "   " })!;
  const blankOut = outgoing(baseOp, draft, "https://api.example.com", blankScheme);
  expect(blankOut.blocked).toMatch(/API key name/);
  expect(blankOut.headers.some(([n]) => n === "")).toBe(false);
  expect(blankOut.secretQuery).toBeNull();

  const quotedScheme = resolveScheme(MANUAL_API_KEY, [], { in: "header", name: 'X-"$Key`' })!;
  const quotedOut = outgoing(baseOp, draft, "https://api.example.com", quotedScheme);
  expect(curl(quotedOut)).toContain('-H "X-\\"\\$Key\\`: $API_KEY"');
});
