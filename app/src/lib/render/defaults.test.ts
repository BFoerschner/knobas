import { describe, expect, test } from "vitest";

import type { NamedPipeline } from "../ipc/app";
import { defaultPipeline, makeDefaultPattern, openLoose, openWith, scoped, textEnding, typeAfter, withDefault, type RendererDefault } from "./defaults";
import { allRenderers, IMAGE, MARKDOWN, SOURCE, type Renderer } from "./registry";

const PUML: Renderer = {
  id: "command:plantuml",
  name: "PlantUML",
  patterns: ["*.puml"],
  fences: [],
  input: "text",
  output: "svg",
  diff: false,
};

const BUILT_IN = [IMAGE, MARKDOWN, SOURCE];
const text = (path: string) => ({ path, binary: false });

describe("openWith", () => {
  test("a file matched by two patterns uses the more specific one, whatever their order", () => {
    const both: RendererDefault[] = [
      { pattern: "*.md", renderer: "source", pipeline: null },
      { pattern: "docs/*.md", renderer: "markdown", pipeline: null },
    ];
    expect(openWith(text("docs/plan.md"), BUILT_IN, both).renderer).toBe(MARKDOWN);
    expect(openWith(text("docs/plan.md"), BUILT_IN, [...both].reverse()).renderer).toBe(MARKDOWN);
    expect(openWith(text("README.md"), BUILT_IN, both).renderer).toBe(SOURCE);
    const named: RendererDefault[] = [
      { pattern: "*.md", renderer: "markdown", pipeline: null },
      { pattern: "CHANGELOG.md", renderer: "source", pipeline: null },
    ];
    expect(openWith(text("CHANGELOG.md"), BUILT_IN, named).pattern).toBe("CHANGELOG.md");
  });

  test("a renderer that is deleted falls back to the built-in default for its patterns", () => {
    const mapped: RendererDefault[] = [{ pattern: "*.md", renderer: PUML.id, pipeline: null }];
    expect(openWith(text("README.md"), [IMAGE, MARKDOWN, PUML, SOURCE], mapped).renderer).toBe(PUML);
    // PlantUML deleted: the registry no longer holds it.
    expect(openWith(text("README.md"), BUILT_IN, mapped)).toEqual({ offered: [MARKDOWN, SOURCE], renderer: MARKDOWN, pattern: null });
  });
});

describe("defaultPipeline (#2265)", () => {
  const gz = { id: "gz-json", name: "Gzipped JSON", steps: [{ step: "gunzip" as const }, { step: "jq" as const, filter: "." }] };
  const b64 = { id: "b64", name: "Base64", steps: [{ step: "base64_decode" as const }] };
  const row = (pattern: string, pipeline: string | null, renderer = ""): RendererDefault => ({ pattern, renderer, pipeline });

  test("the most specific pattern naming a pipeline decides; a row naming none, or a deleted one, is passed over", () => {
    const list = [row("*.gz", "b64"), row("events.json.gz", null, "source"), row("*.json.gz", "gone"), row("logs/*.json.gz", "gz-json")];
    expect(defaultPipeline("logs/events.json.gz", list, [gz, b64])?.pipeline).toBe(gz);
    expect(defaultPipeline("events.json.gz", list, [gz, b64])).toEqual({ pipeline: b64, pattern: "*.gz", scope: null });
  });
});

describe("openLoose", () => {
  // A message with no ending and no XML declaration (#2842): only its content type says it is XML.
  const invoice = { path: "Load/invoiceOut", binary: false, text: '<invoice number="INV-0042"><total>1840.00</total></invoice>\n' };
  const ALL = allRenderers();

  test("with no default for its path, a loose file opens with the renderer its content type names", () => {
    expect(openWith(invoice, ALL, []).renderer?.id).toBe("source");
    const opened = openLoose(invoice, "application/xml", ALL, []);
    expect(opened.renderer?.id).toBe("xml");
    expect(opened.offered.map((r) => r.id)).toContain("source");
    expect(openLoose(invoice, "application/vnd.invoice+xml; charset=utf-8", ALL, []).renderer?.id).toBe("xml");
  });

  test("a default whose pattern takes its path comes before its content type", () => {
    const mine: RendererDefault[] = [{ pattern: "Load/*", renderer: "source", pipeline: null }];
    expect(openLoose(invoice, "application/xml", ALL, mine)).toMatchObject({ renderer: { id: "source" }, pattern: "Load/*" });
  });

  test("a content type that names nothing the file can be drawn as leaves it to its path", () => {
    const edifact = { path: "Load/ordersOut", binary: false, text: "UNA:+.? 'UNB+UNOC:3'" };
    expect(openLoose(edifact, "application/edifact", ALL, []).renderer?.id).toBe("source");
    expect(openLoose(edifact, null, ALL, []).renderer?.id).toBe("source");
    // JSON named for text that is no JSON is not drawn as JSON.
    expect(openLoose(edifact, "application/json", ALL, []).renderer?.id).toBe("source");
  });

  test("a file with no ending and no type that says more is known as XML or JSON by its text (#2891)", () => {
    const opens = (text: string, path = "Load/statusIn", type: string | null = null) => openLoose({ path, binary: false, text }, type, ALL, []);
    expect(opens(invoice.text).renderer?.id).toBe("xml");
    expect(opens('{"status":"delivered"}\n').renderer?.id).toBe("json");
    expect(opens('{"status":"delivered"}\n').offered.map((r) => r.id)).toContain("source");
    expect(opens("<a/>", "Load/statusIn", "text/plain").renderer?.id).toBe("xml");
    // A path with an ending says what it is.
    expect(opens('{"status":"delivered"}', "Load/statusIn.txt").renderer?.id).toBe("source");
    // A piece of a page, HTML by its type, is no XML.
    expect(opens("<p>Held at<br>the quay</p>", "Load/noteIn", "text/html").renderer?.id).toBe("source");
    for (const text of ["[2026-12-01] started [ok]", "{braces} in words}", "<html><body></body></html>", "<mara@harbour.example> wrote:", "[", "{", ""]) {
      expect([text, opens(text).renderer?.id]).toEqual([text, "source"]);
    }
  });

  test("a value a line is known as JSON Lines by its text, and one document over several lines is not (#2891)", () => {
    const ending = (text: string) => textEnding(text);
    expect(ending('{"a":1}\r\n{"a":2}\r\n')).toBe(".ndjson");
    expect(ending("[1]\n\n[2]")).toBe(".ndjson");
    for (const text of ['{"a":1}', '{\n  "a": [1]\n}', '[{"a":1},\n{"a":2}]', "[[1]\n,[2]]", "[\n[1]]", '{"a": {"b":1}\n}']) expect([text, ending(text)]).toEqual([text, ".json"]);
    expect(openLoose({ path: "Load/events", binary: false, text: '{"a":1}\n{"a":2}' }, null, ALL, []).renderer?.id).toBe("json");
  });

  test("a default for an ending takes a loose file known by it, and Make default still names the file", () => {
    const mine: RendererDefault[] = [{ pattern: "*.json", renderer: "source", pipeline: null }];
    const status = { path: "Load/statusIn", binary: false, text: '{"status":"delivered"}' };
    expect(openLoose(status, null, ALL, mine)).toMatchObject({ renderer: { id: "source" }, pattern: "*.json" });
    expect(makeDefaultPattern(openLoose(status, null, ALL, mine), status.path)).toBe("statusIn");
  });

  test("Make default on a loose file known by its text writes the file's own name, which then decides over the row for the ending", () => {
    const page = "wasm-fixture:survey-desk";
    const kinds: [string, string, string][] = [
      ["*.json", "json", '{"a":1}'],
      ["*.ndjson", "json", '{"a":1}\n{"a":2}'],
      ["*.xml", "xml", "<a>1</a>"],
    ];
    for (const [pattern, id, text] of kinds) {
      const row: RendererDefault[] = [{ pattern, renderer: "source", pipeline: null }];
      const file = { path: "Load/ev", binary: false, text };
      const before = openLoose(file, null, ALL, row, page);
      expect([before.renderer?.id, makeDefaultPattern(before, file.path)]).toEqual(["source", "ev"]);
      const after = openLoose(file, null, ALL, withDefault(row, "ev", id, page), page);
      expect([after.renderer?.id, after.pattern]).toEqual([id, "ev"]);
    }
  });

  test("a default for the name itself decides before one for the name with any ending, whichever was saved first", () => {
    const page = "wasm-fixture:survey-desk";
    const steps = [{ step: "gunzip" as const }];
    const both: NamedPipeline[] = [{ id: "any", name: "Any", steps }, { id: "own", name: "Own", steps }];
    const rows: RendererDefault[] = [
      { pattern: "Shipping/desadvIn.*", renderer: "", pipeline: "any", scope: page },
      { pattern: "Shipping/desadvIn", renderer: "", pipeline: "own", scope: page },
    ];
    for (const list of [rows, [...rows].reverse()]) expect(defaultPipeline("Shipping/desadvIn", list, both, page)?.pipeline.id).toBe("own");
    // And the one for any ending still comes before a broader name.
    expect(defaultPipeline("Shipping/desadvIn", [{ pattern: "*/desadvIn", renderer: "", pipeline: "own" }, rows[0]!], both, page)?.pipeline.id).toBe("any");
  });

  test("only a chain that changes the encoding alone leaves the content type known", () => {
    expect(typeAfter([], "application/xml")).toBe("application/xml");
    expect(typeAfter([{ step: "charset", charset: "windows1252" }], "application/xml")).toBe("application/xml");
    expect(typeAfter([{ step: "charset", charset: "windows1252" }, { step: "gunzip" }], "application/xml")).toBeNull();
  });

  test("a pattern that ends in .* takes a loose file with no ending, and no repository's file", () => {
    const unwrap: NamedPipeline = { id: "unwrap", name: "Unwrap", steps: [{ step: "gunzip" }] };
    const any: RendererDefault[] = [{ pattern: "Shipping/desadvIn.*", renderer: "source", pipeline: "unwrap" }];
    const page = "wasm-fixture:survey-desk";
    expect(defaultPipeline("Shipping/desadvIn", any, [unwrap], page)?.pattern).toBe("Shipping/desadvIn.*");
    expect(defaultPipeline("Shipping/desadvIn", any, [unwrap])).toBeNull();
    expect(openWith({ path: "Shipping/desadvIn", binary: false, text: "x" }, ALL, any).pattern).toBeNull();
    for (const path of ["Shipping/desadvInX", "Billing/desadvIn", "Shipping/desadvOut"]) expect(defaultPipeline(path, any, [unwrap], page)).toBeNull();
  });
});

describe("a default scoped to a page (#2850)", () => {
  const unwrap = { id: "unwrap", name: "Unwrap", steps: [{ step: "gunzip" as const }] };
  const onPage: RendererDefault[] = [{ pattern: "Restow/desadvOut.idoc", renderer: "source", pipeline: "unwrap", scope: "wasm-fixture:survey-desk" }];

  test("takes a loose file of its page, and neither a repository's file of the same path nor another page's", () => {
    expect(defaultPipeline("Restow/desadvOut.idoc", onPage, [unwrap], "wasm-fixture:survey-desk")).toEqual({
      pipeline: unwrap,
      pattern: "Restow/desadvOut.idoc",
      scope: "wasm-fixture:survey-desk",
    });
    expect(defaultPipeline("Restow/desadvOut.idoc", onPage, [unwrap])).toBeNull();
    expect(defaultPipeline("Restow/desadvOut.idoc", onPage, [unwrap], "other:page")).toBeNull();
    expect(openWith(text("Restow/desadvOut.idoc"), BUILT_IN, onPage).pattern).toBeNull();
    expect(openWith(text("Restow/desadvOut.idoc"), BUILT_IN, onPage, "wasm-fixture:survey-desk").pattern).toBe("Restow/desadvOut.idoc");
  });

  test("on its page it decides before an unscoped row of the same pattern saved before it; elsewhere that row stands", () => {
    const both: RendererDefault[] = [
      { pattern: "*.json", renderer: "markdown", pipeline: null },
      { pattern: "*.json", renderer: "source", pipeline: null, scope: "wasm-fixture:survey-desk" },
    ];
    expect(openWith(text("Restow/statusIn.json"), BUILT_IN, both, "wasm-fixture:survey-desk").renderer?.id).toBe("source");
    expect(openWith(text("Restow/statusIn.json"), BUILT_IN, both).renderer?.id).toBe("markdown");
    expect(withDefault(both, "*.json", "image", "wasm-fixture:survey-desk")).toEqual([both[0], { ...both[1], renderer: "image" }]);
  });

  test("a blank scope names no page (#2869): its row is every file's, and a save given one keeps no scope", () => {
    const blank: RendererDefault[] = [{ pattern: "*.idoc", renderer: "source", pipeline: "unwrap", scope: "" }];
    expect(scoped(blank[0]!)).toBe(false);
    expect(scoped({ ...blank[0]!, scope: "wasm-fixture:survey-desk" })).toBe(true);
    expect(defaultPipeline("Restow/desadvOut.idoc", blank, [unwrap])).toEqual({ pipeline: unwrap, pattern: "*.idoc", scope: null });
    expect(openWith(text("src/a.idoc"), BUILT_IN, blank, "other:page").pattern).toBe("*.idoc");
    expect(withDefault([], "*.edi", "source", "")).toEqual([{ pattern: "*.edi", renderer: "source", pipeline: null }]);
    expect(withDefault(blank, "*.idoc", "image")).toEqual([{ ...blank[0]!, renderer: "image" }]);
  });
});
