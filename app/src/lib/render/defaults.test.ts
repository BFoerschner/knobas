import { describe, expect, test } from "vitest";

import { defaultPipeline, openLoose, openWith, scoped, withDefault, type RendererDefault } from "./defaults";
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
    expect(openLoose(invoice, "application/edifact", ALL, []).renderer?.id).toBe("source");
    expect(openLoose(invoice, null, ALL, []).renderer?.id).toBe("source");
    // JSON named for text that is no JSON is not drawn as JSON.
    expect(openLoose(invoice, "application/json", ALL, []).renderer?.id).toBe("source");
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
