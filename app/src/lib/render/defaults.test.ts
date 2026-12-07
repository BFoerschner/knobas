import { describe, expect, test } from "vitest";

import { defaultPipeline, openWith, type RendererDefault } from "./defaults";
import { IMAGE, MARKDOWN, SOURCE, type Renderer } from "./registry";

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
    expect(defaultPipeline("events.json.gz", list, [gz, b64])).toEqual({ pipeline: b64, pattern: "*.gz" });
  });
});
