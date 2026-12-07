import { expect, test } from "vitest";

import { J_LIT, J_NUM, J_STR, jsonAt, jsonPathOf, jsonValue, readJson, stepsOf } from "./json-outline";

test("a string with an escaped quote, a key with an escape, a number with an exponent, the literals", () => {
  const o = readJson('{"a \\"b\\"": "say \\"hi\\"", "n": -1.5e+3, "t": true, "z": null, "e": [], "o": {}}');
  expect(o.error).toBeNull();
  const k = jsonAt(o, ['a "b"']);
  expect(o.type[k]).toBe(J_STR);
  expect(jsonValue(o, k)).toBe('say "hi"');
  expect(jsonPathOf(o, k)).toBe('["a \\"b\\""]');
  expect(stepsOf(jsonPathOf(o, k))).toEqual(['a "b"']);
  expect(o.type[jsonAt(o, ["n"])]).toBe(J_NUM);
  expect(jsonValue(o, jsonAt(o, ["n"]))).toBe("-1.5e+3");
  expect(o.type[jsonAt(o, ["t"])]).toBe(J_LIT);
  expect(o.kids[jsonAt(o, ["e"])]).toBe(0);
  expect(o.kids[jsonAt(o, ["o"])]).toBe(0);
});

test("a missing comma answers its line; what is still open ends at the file's end", () => {
  const o = readJson('{\n  "a": 1,\n  "b": [1, 2\n  "c": 3\n}\n');
  expect(o.error).toEqual({ message: "A comma or ] is missing.", line: 4 });
  const b = jsonAt(o, ["b"]);
  expect(o.endLine[b]).toBe(o.lines);
  expect(readJson('{"a": tru}').error?.message).toBe("tru is no JSON value.");
  expect(readJson('{"a": "open').error?.message).toBe("A string is not closed.");
});
