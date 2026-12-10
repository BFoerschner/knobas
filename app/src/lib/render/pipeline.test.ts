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

describe("the Windows-1252 offer (#2841)", () => {
  /** `text` as ISO 8859-1 bytes: one byte a character. */
  const latin1 = (text: string) => Uint8Array.from(text, (c) => c.charCodeAt(0));
  /** The file as a source reads it: the bytes UTF-8 does not read stand as U+FFFD. */
  const lossy = (bytes: Uint8Array) => ({ binary: false, text: new TextDecoder().decode(bytes) });
  const windows1252 = { step: { step: "charset", charset: "windows1252" }, kind: "windows-1252" };

  test("text whose bytes are not UTF-8 offers reading them as Windows-1252", () => {
    const edi = latin1("UNB+UNOC:3+SENDER+RECEIVER'NAD+BY+++Müller GmbH'");
    expect(lossy(edi).text).toContain("M\uFFFDller");
    expect(suggestion(lossy(edi), edi)).toEqual(windows1252);
  });
  test("valid UTF-8, a NUL byte, and a format known by its first bytes offer no character set", () => {
    const utf8 = new TextEncoder().encode("NAD+BY+++Müller GmbH'");
    expect(suggestion(lossy(utf8), utf8)).toBeNull();
    const nul = latin1("Müller\u0000GmbH");
    expect(suggestion(lossy(nul), nul)).toBeNull();
    const pdf = latin1("%PDF-1.4\n%âãÏÓ\n1 0 obj\n");
    expect(suggestion(lossy(pdf), pdf)).toBeNull();
    const png = Uint8Array.of(0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0xff);
    expect(suggestion(lossy(png), png)).toBeNull();
    const zip = latin1("PK\u0003\u0004ü");
    expect(suggestion(lossy(zip), zip)).toBeNull();
    const gz = Uint8Array.of(0x1f, 0x8b, 0x08, 0xfc);
    expect(suggestion(lossy(gz), gz)).toBeNull();
    const zst = Uint8Array.of(0x28, 0xb5, 0x2f, 0xfd, 0xfc);
    expect(suggestion(lossy(zst), zst)).toBeNull();
    // A binary file (a NUL seen in its head) never offers a character set.
    expect(suggestion({ binary: true, text: "" }, latin1("Müller"))).toBeNull();
  });
});
