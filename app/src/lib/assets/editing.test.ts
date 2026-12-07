import { expect, test } from "vitest";

import { parseProperty } from "./editing";

/**
 * **Every kind arrives tagged, and a number arrives as a number.**
 *
 * The number is the one the wire cannot carry wrong: `JSON.stringify(NaN)` is
 * `null`, so an unparsable number sent anyway would arrive as a *cleared*
 * property — a different edit from the one that was made, and one no backend
 * refusal could tell apart from a deliberate clear.
 */
test("each kind is sent tagged, and a number that is not one is refused in place", () => {
  expect(parseProperty("text", "  Debian 13 ")).toEqual({
    value: { kind: "text", value: "Debian 13" },
  });
  expect(parseProperty("number", " 8080 ")).toEqual({
    value: { kind: "number", value: 8080 },
  });
  expect(parseProperty("date", "2026-09-06")).toEqual({
    value: { kind: "date", value: "2026-09-06" },
  });
  // Loopback, because `house-rules.test.ts` refuses any host that could
  // resolve anywhere under `app/src/` — data and comments included.
  expect(parseProperty("url", "http://localhost:3001")).toEqual({
    value: { kind: "url", value: "http://localhost:3001" },
  });

  expect(parseProperty("number", "eight thousand")).toEqual({
    refused: "“eight thousand” is not a number.",
  });
  expect(parseProperty("number", "1e400")).toEqual({
    refused: "“1e400” is not a number.",
  });
});
