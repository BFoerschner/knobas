import { describe, expect, test } from "vitest";

import type { PipeRun } from "../../ipc/entity";
import { compareSides, sideOfBytes, sideOfRun } from "./loose-compare";

const utf8 = (text: string) => new TextEncoder().encode(text);
const done = (name: string, text: string): PipeRun => ({ outcome: "done", name, output: { kind: "text", text } });

describe("a side of the comparison", () => {
  test("a read with no chain is its text, named by the loose file's path and content type", () => {
    expect(sideOfBytes(utf8("<a/>\n"), "Shipping/invoiceOut", "application/xml")).toEqual({
      kind: "text",
      text: "<a/>",
      name: "Shipping/invoiceOut",
      contentType: "application/xml",
    });
  });

  test("a read that holds a NUL byte is binary, with no text to compare", () => {
    expect(sideOfBytes(new Uint8Array([0x1f, 0x8b, 0x08, 0x00]), "Shipping/statusIn", "application/gzip")).toEqual({
      kind: "failed",
      why: "it is binary, with no text to compare: put a step that decodes it on the pipeline",
    });
  });

  test("a chain's text is the side, named by what the chain named it", () => {
    expect(sideOfRun(done("statusIn.json", '{"a":1}\n'), [{ step: "gunzip" }], "application/gzip")).toEqual({ kind: "text", text: '{"a":1}', name: "statusIn.json", contentType: null });
  });

  test("a chain that failed, or gave bytes, says why", () => {
    const failed: PipeRun = {
      outcome: "failed",
      failure: { index: 1, name: "jq", why: "error", error: "not JSON", input: { size: 4, head: "", binary: false } },
    };
    expect(sideOfRun(failed, [], null)).toEqual({ kind: "failed", why: "its pipeline failed at step 2, jq: not JSON" });
    expect(sideOfRun({ outcome: "done", name: "a.bin", output: { kind: "bytes", base64: "AAEC", size: 3 } }, [], null)).toEqual({
      kind: "failed",
      why: "its pipeline gave 3 B of bytes, not text",
    });
  });
});

describe("what two sides compare as", () => {
  test("what gunzip gave two files with no ending compares by element where both are JSON, and their lines are diffed too", () => {
    const unwrapped = (text: string) => sideOfRun(done("Restow/statusIn", text), [{ step: "gunzip" }], "application/gzip");
    const got = compareSides("Restow/statusIn", unwrapped('{"status":"delivered"}'), unwrapped('{"status":"returned"}'));
    expect(got.kind).toBe("compared");
    if (got.kind !== "compared") return;
    expect(got.as).toBe("json");
    expect([got.before, got.after]).toEqual(['{"status":"delivered"}', '{"status":"returned"}']);
    expect(got.lines.hunks.flatMap((hunk) => hunk.lines.map((line) => `${line.kind} ${line.text}`))).toEqual([
      'del {"status":"delivered"}',
      'add {"status":"returned"}',
    ]);
  });

  test("XML named only by its content type compares by element", () => {
    const side = (text: string) => sideOfBytes(utf8(text), "Restow/invoiceOut", "application/xml");
    const got = compareSides("Restow/invoiceOut", side("<a>1</a>"), side("<a>2</a>"));
    expect(got.kind === "compared" && got.as).toBe("xml");
  });

  test("two texts that hold a JSON value a line compare by line: they are no one document", () => {
    const side = (last: string) => sideOfBytes(utf8(`{"a":1}\n{"a":${last}}`), "Restow/eventsOut", null);
    const got = compareSides("Restow/eventsOut", side("2"), side("3"));
    expect(got.kind === "compared" && [got.as, got.lines.additions]).toEqual([null, 1]);
  });

  test("XML read in another character set is the XML its content type says it was", () => {
    const side = (text: string) => sideOfRun(done("Restow/invoiceOut", text), [{ step: "charset", charset: "windows1252" }], "application/xml");
    const got = compareSides("Restow/invoiceOut", side("<a>1</a>"), side("<a>2</a>"));
    expect(got.kind === "compared" && got.as).toBe("xml");
  });

  test("an ending the viewer reads as XML or JSON names the kind before the content type does", () => {
    const named = (name: string, type: string | null) => compareSides(name, sideOfBytes(utf8("<a/>"), name, type), sideOfBytes(utf8("<a/>"), name, type));
    expect(named("Shipping/app.config", null)).toMatchObject({ as: "xml" });
    expect(named("Shipping/order.geojson", "application/xml")).toMatchObject({ as: "json" });
    expect(named("Shipping/order.txt", "application/xml")).toMatchObject({ as: null });
    // The JSON view's endings, every one of them (#2869): a notebook opens in it, so it compares by element too.
    expect(named("Shipping/report.ipynb", null)).toMatchObject({ as: "json" });
    expect(named("Shipping/events.NDJSON", null)).toMatchObject({ as: "json" });
  });

  test("anything else, or XML beside JSON, compares by line", () => {
    const plain = (text: string) => sideOfBytes(utf8(text), "Restow/desadvOut", "text/plain");
    const got = compareSides("Restow/desadvOut", plain("EDI_DC40 1"), plain("EDI_DC40 2"));
    expect(got.kind === "compared" && got.as).toBeNull();
    const mixed = compareSides("x", sideOfRun(done("a.xml", "<a/>"), [], null), sideOfRun(done("a.json", "{}"), [], null));
    expect(mixed.kind === "compared" && mixed.as).toBeNull();
  });

  test("a side that failed is named with its reason in place of the diff, once both have answered", () => {
    const ok = sideOfRun(done("a.json", "{}"), [], null);
    const bad = { kind: "failed", why: "it could not be read: gone" } as const;
    expect(compareSides("a", bad, { kind: "reading" })).toEqual({ kind: "waiting" });
    expect(compareSides("a", bad, ok)).toEqual({ kind: "failed", before: "it could not be read: gone", after: null });
    expect(compareSides("a", ok, bad)).toEqual({ kind: "failed", before: null, after: "it could not be read: gone" });
  });
});
