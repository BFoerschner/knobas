import { describe, expect, test } from "vitest";

import { nameAfter, suggestion } from "./pipeline";

test("an unwrap step takes its extension off the name, as the backend renames the output", () => {
  expect(nameAfter("fixtures/events.json.gz", [{ step: "gunzip" }])).toBe("fixtures/events.json");
  expect(nameAfter("a.tgz", [{ step: "gunzip" }])).toBe("a.tar");
  expect(nameAfter("hooks.json.b64", [{ step: "base64_decode" }])).toBe("hooks.json");
  expect(nameAfter("a.json.gz", [{ step: "unxz" }])).toBe("a.json.gz");
});

describe("suggestion (#2265)", () => {
  const gz = Uint8Array.of(0x1f, 0x8b, 0x08, 0, 0);
  const zst = Uint8Array.of(0x28, 0xb5, 0x2f, 0xfd, 0);
  test("gzip and zstd bytes suggest their unwrap", () => {
    expect(suggestion({ binary: true, text: "" }, gz)).toEqual({ step: { step: "gunzip" }, kind: "gzip-compressed" });
    expect(suggestion({ binary: true, text: "" }, zst)).toEqual({ step: { step: "unzstd" }, kind: "zstd-compressed" });
    expect(suggestion({ binary: true, text: "" }, Uint8Array.of(0x89, 0x50, 0x4e, 0x47))).toBeNull();
    expect(suggestion({ binary: true, text: "" }, null)).toBeNull();
  });
  test("text that is all base64 suggests decoding it; prose, hex and short words do not", () => {
    const b64 = btoa(JSON.stringify({ events: [{ at: "08:14", level: "info" }] }));
    expect(suggestion({ binary: false, text: `${b64}\n` }, null)).toEqual({ step: { step: "base64_decode" }, kind: "base64" });
    expect(suggestion({ binary: false, text: `${b64.slice(0, 40)}\n${b64.slice(40)}` }, null)?.kind).toBe("base64");
    expect(suggestion({ binary: false, text: "hello world, this is prose\n" }, null)).toBeNull();
    expect(suggestion({ binary: false, text: "deadbeefdeadbeefdeadbeefdeadbeef" }, null)).toBeNull();
    expect(suggestion({ binary: false, text: "abcd" }, null)).toBeNull();
    expect(suggestion({ binary: false, text: "SGVsbG8gV29ybGQ" }, null)).toBeNull();
  });
});

