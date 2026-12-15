import { describe, expect, test } from "vitest";

import { STEP_CHOICES, freeName, nameAfter, pipedBytes, pipedFile, savedAs, stepName, suggestion, usesOf } from "./pipeline";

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

describe("the XPath step (#2901)", () => {
  test("is offered beside jq, with an expression that hands on the whole document until one is typed", () => {
    const choice = STEP_CHOICES.find((c) => c.id === "xpath");
    expect(choice?.label).toBe("XPath");
    expect(choice?.make("order.xml")).toEqual({ step: "xpath", expression: "/" });
    expect(STEP_CHOICES.findIndex((c) => c.id === "xpath")).toBe(STEP_CHOICES.findIndex((c) => c.id === "jq") + 1);
    expect(stepName({ step: "xpath", expression: "//a" })).toBe("XPath");
  });

  test("what a chain gave under a name with no ending is named by its first bytes, so a PDF opens as one", () => {
    const pdf = "%PDF-1.4\n1 0 obj<<>>endobj\n%%EOF\n";
    const asText = pipedFile({ outcome: "done", name: "Shipping/invoiceOut", output: { kind: "text", text: pdf } });
    expect(asText.path).toBe("Shipping/invoiceOut.pdf");
    const png = btoa(String.fromCharCode(0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0));
    expect(pipedFile({ outcome: "done", name: "orders/order-4711", output: { kind: "bytes", base64: png, size: 10 } }).path).toBe("orders/order-4711.png");
    // A name with an ending keeps it, and text that is no known format keeps its name.
    expect(pipedFile({ outcome: "done", name: "a.txt", output: { kind: "text", text: pdf } }).path).toBe("a.txt");
    expect(pipedFile({ outcome: "done", name: "a", output: { kind: "text", text: "SGVsbG8=" } }).path).toBe("a");
  });

  test("a chain's bytes are its text's or its base64's", () => {
    expect([...pipedBytes({ outcome: "done", name: "a", output: { kind: "text", text: "é" } })]).toEqual([0xc3, 0xa9]);
    expect([...pipedBytes({ outcome: "done", name: "a", output: { kind: "bytes", base64: btoa("\u0000\u00ff"), size: 2 } })]).toEqual([0, 255]);
  });
});

describe("a pipeline saved by its name (#2983)", () => {
  const kept = { files: "*.xml", field: "MIME_DATA", end: "pdf" };
  const list = [
    { id: "gz", name: "Gzipped", steps: [{ step: "gunzip" as const }], end: "json" },
    { id: "pdf", name: "Attachment", steps: [{ step: "base64_decode" as const }], fields: [kept] },
  ];

  test("a new one is saved with the renderer it ends in, and every other keeps its own", () => {
    const out = savedAs(list, " Decode payload ", [{ step: "base64_decode" }], "json");
    expect(out.at(-1)).toEqual({ id: null, name: "Decode payload", steps: [{ step: "base64_decode" }], end: "json" });
    expect(out[0]).toEqual({ id: "gz", name: "Gzipped", steps: [{ step: "gunzip" }], end: "json" });
    expect(out[1]!.fields).toEqual([kept]);
  });

  test("one saved over keeps its id and fields, and takes the new renderer where one is given", () => {
    const over = savedAs(list, "attachment", [{ step: "base64_decode" }, { step: "gunzip" }], "xml");
    expect(over).toHaveLength(2);
    expect(over[1]).toEqual({ id: "pdf", name: "Attachment", steps: [{ step: "base64_decode" }, { step: "gunzip" }], fields: [kept], end: "xml" });
    expect(savedAs(list, "Gzipped", [])[0]!.end).toBe("json");
  });

  test("one saved over as the bytes say loses the renderer it held, and keeps its id", () => {
    expect(savedAs(list, "Gzipped", [{ step: "gunzip" }], null)[0]).toEqual({ id: "gz", name: "Gzipped", steps: [{ step: "gunzip" }] });
    expect(savedAs(list, "Gzipped", [{ step: "gunzip" }], "")[0]).not.toHaveProperty("end");
  });

  test("what else uses one: the patterns whose default names it and the fields it is kept for", () => {
    const defaults = [
      { pattern: "*.json.gz", pipeline: "gz" },
      { pattern: "*.md", pipeline: null },
      { pattern: "*.xml", pipeline: "pdf" },
    ];
    expect(usesOf(list[0]!, defaults)).toEqual(["*.json.gz"]);
    expect(usesOf(list[1]!, defaults)).toEqual(["*.xml", "MIME_DATA in *.xml"]);
    expect(usesOf({ id: "none" }, defaults)).toEqual([]);
  });

  test("a new one beside an old one of the same name takes a free name", () => {
    expect(freeName(list, "Decode")).toBe("Decode");
    expect(freeName(list, "gzipped")).toBe("gzipped 2");
    expect(freeName([...list, { name: "Gzipped 2" }], "Gzipped")).toBe("Gzipped 3");
  });
});
