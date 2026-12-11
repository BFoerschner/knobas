/**
 * The default renderer per file pattern (#2263, spec #2234 stories 42–43):
 * one global list of `{ pattern, renderer }` the person keeps in Settings ›
 * Renderers and adds to from the file viewer's switcher (*Use … for `*.ext`
 * by default*). It is stored backend-side (`render.defaults`, `renderers.rs`)
 * so it holds across a restart; `defaults.svelte.ts` is the app's copy.
 *
 * - **Which pattern decides**: of the patterns that take the file, the most
 *   specific ({@link specificity}); a tie goes to the one listed first.
 * - **A mapping names a renderer by registry id** (`source`, `markdown`,
 *   `command:<saved id>`). One the registry no longer holds (a deleted
 *   command renderer, a built-in not loaded) is passed over, so the file
 *   falls back to the next pattern, then to the registry's own order: the
 *   built-in default. The row stays, so a renderer saved again under the
 *   same id takes its files back.
 * - **A mapping also makes its renderer take the pattern's files**: mapping
 *   `*.txt` to Markdown draws `.txt` files as Markdown, though Markdown's own
 *   patterns don't name them. A binary file still only goes to a renderer that
 *   reads bytes.
 * - **A mapping may name a pipeline** (#2265): a named pipeline's id, so the
 *   file opens through it ({@link defaultPipeline}). By reference: editing the
 *   pipeline in Settings changes every pattern that names it. A row that only
 *   sets a pipeline has an empty renderer and picks none; the pipeline's output
 *   picks its own by its name.
 * - **A row may be scoped to an adapter page** (spec #2838, #2850, ADR-0059): `scope` names the page it was saved on,
 *   by its custom role, and the row takes only that page's loose files. Every reader here takes the page it reads for
 *   (`page`), `null` for a repository's file, so a file never meets a scoped row; a row with no scope takes both.
 */
import type { NamedPipeline, RendererDefault } from "../ipc/app";
import CONTENT_ENDINGS from "./content-endings.json";
import { endingOf, isJsonFile, isJsonLines } from "./json-sniff";
import type { PipeStep } from "../ipc/entity";
import { accepts, fits, SOURCE, type Renderer } from "./registry";
import { isXmlFile } from "./xml-sniff";

export type { RendererDefault };

export interface Opened {
  /** Every renderer that takes the file, in the registry's order: what the switcher lists. */
  offered: Renderer[];
  /** What the file opens with: a mapping's renderer, else the first offered. */
  renderer: Renderer | null;
  /** The pattern that chose `renderer`; `null` where no mapping did. */
  pattern: string | null;
}

/**
 * How specific a pattern is: its literal characters, so `CHANGELOG.md` and
 * `docs/*.md` beat `*.md`, which beats `*`. Fewer wildcards break a tie.
 */
export function specificity(pattern: string): number {
  const wild = (pattern.match(/[*?]/g) ?? []).length;
  return (pattern.length - wild) * 16 - wild;
}

/**
 * Whether row `d` is kept for a page (#2850): its scope names one. A blank scope names none (#2869), as a page with no
 * custom role would give, so such a row is every file's, as one with no scope is. The one test of it: every reader of
 * a row's scope asks here.
 */
export function scoped(d: RendererDefault): d is RendererDefault & { scope: string } {
  return typeof d.scope === "string" && d.scope !== "";
}

/** Whether row `d` reads on `page`: a row with no scope everywhere, a scoped one only on its page. */
function inScope(d: RendererDefault, page: string | null): boolean {
  return !scoped(d) || d.scope === page;
}

/**
 * The pattern by which `pattern` takes the file at `path`, `null` where it takes it not. A loose file's path may have no
 * ending (spec #2838, #2891), so there (`loose`) a pattern that ends in `.*` takes the name without one too, as the
 * pattern before the `.*` would: `Shipping/desadvIn.*` takes `Shipping/desadvIn`. A repository's file is taken by its
 * own name alone.
 */
function takenBy(pattern: string, path: string, loose: boolean): string | null {
  if (accepts(pattern, path)) return pattern;
  const bare = pattern.slice(0, -2);
  return loose && pattern.endsWith(".*") && endingOf(path) === "" && accepts(bare, path) ? bare : null;
}

/**
 * The rows of `defaults` whose pattern takes `path` on `page`, the one that decides first. Of two equally specific
 * patterns, the page's own row decides before one with no scope: `*.json` made a default on a message wins there over
 * the `*.json` every file shares, which it was saved beside (#2850). Of two still equal, the one that takes the path as
 * it is decides before one that takes it by its `.*` (#2891).
 */
function taking(path: string, defaults: readonly RendererDefault[], page: string | null): RendererDefault[] {
  return defaults
    .flatMap((d, at) => {
      const by = inScope(d, page) ? takenBy(d.pattern, path, page !== null) : null;
      return by === null ? [] : [{ d, at, by }];
    })
    .sort(
      (a, b) =>
        specificity(b.by) - specificity(a.by) ||
        Number(scoped(b.d)) - Number(scoped(a.d)) ||
        Number(b.by === b.d.pattern) - Number(a.by === a.d.pattern) ||
        a.at - b.at,
    )
    .map(({ d }) => d);
}

/**
 * The named pipeline the file at `path` opens through (#2265), and the pattern that chose it: the most specific
 * pattern that names a pipeline still in `pipelines`; `null` where none does. For the file viewer and for a diff's
 * sides (#2270). `page` is the adapter page a loose file is read on (#2850), and the row's `scope` comes back with it.
 */
export function defaultPipeline(
  path: string,
  defaults: readonly RendererDefault[],
  pipelines: readonly NamedPipeline[],
  page: string | null = null,
): { pipeline: NamedPipeline; pattern: string; scope: string | null } | null {
  for (const d of taking(path, defaults, page)) {
    const pipeline = d.pipeline === null ? undefined : pipelines.find((p) => p.id === d.pipeline);
    if (pipeline !== undefined) return { pipeline, pattern: d.pattern, scope: scoped(d) ? d.scope : null };
  }
  return null;
}

/** What `file` opens with under `defaults`, among `all` (the registry, in order); `page` as {@link defaultPipeline}'s. */
export function openWith(
  file: { path: string; binary: boolean; text?: string },
  all: readonly Renderer[],
  defaults: readonly RendererDefault[],
  page: string | null = null,
): Opened {
  const matching = taking(file.path, defaults, page);
  // A renderer that recognises its files by content (`sniff`) is held to it under a mapping too: `*.yaml` mapped to
  // OpenAPI draws a spec as one and every other YAML file as before.
  const offered = all.filter(
    (r) => fits(r, file) && (r.patterns.some((p) => accepts(p, file.path)) || matching.some((d) => d.renderer === r.id)),
  );
  for (const d of matching) {
    const renderer = offered.find((r) => r.id === d.renderer);
    if (renderer) return { offered, renderer, pattern: d.pattern };
  }
  return { offered, renderer: offered[0] ?? null, pattern: null };
}

/**
 * The ending a content type names (spec #2838, #2842): the one a file of that type would have. It picks the renderer a
 * loose file opens with where no default takes its path, and *Download* ends its name in it (#2891): the backend's
 * `content_ending` reads the same `content-endings.json`. A structured suffix (`+xml`, `+json`) names its format;
 * parameters (`; charset=…`) are left out. `null` for a type that names none.
 */
export function contentEnding(contentType: string | null): string | null {
  if (contentType === null) return null;
  const type = contentType.split(";")[0]!.trim().toLowerCase();
  const known = (CONTENT_ENDINGS as Readonly<Record<string, string>>)[type];
  if (known !== undefined) return known;
  if (type.endsWith("+xml")) return ".xml";
  if (type.endsWith("+json")) return ".json";
  if (type.startsWith("image/")) return `.${type.slice("image/".length)}`;
  return null;
}

/**
 * The ending `text` shows it would have (#2891), for a file whose path has none: `.xml` where it starts with a tag or an
 * XML declaration and ends with `>`, `.json` where it starts as an object or an array and ends as one, `.ndjson` where
 * it holds one a line. Only its start, its end and where its first line ends are looked at. A page of HTML is no XML
 * document. `null` for any other text.
 */
export function textEnding(text: string): ".xml" | ".json" | ".ndjson" | null {
  const last = text.trimEnd().at(-1);
  if (last === ">") return isXmlFile(text, "loose.xml") && !/^\s*(<!doctype\s+html|<html)\b/i.test(text.slice(0, 256)) ? ".xml" : null;
  if (last !== "}" && last !== "]") return null;
  // `[2026-12-01] started [ok]` is a log's line: what follows the bracket has to start a value.
  const opens = isJsonFile(text, "loose.json") && /^\ufeff?\s*(\{\s*["}]|\[\s*([\]{["-]|-?\d+(\.\d+)?([eE][+-]?\d+)?\s*[,\]]|true\b|false\b|null\b))/.test(text.slice(0, 4096));
  return !opens ? null : isJsonLines(text) ? ".ndjson" : ".json";
}

/** The content type of what `steps` gave a file of `contentType` (#2891): its own where they change the encoding alone, else unknown. */
export function typeAfter(steps: readonly PipeStep[], contentType: string | null): string | null {
  return steps.every((step) => step.step === "charset") ? contentType : null;
}

/**
 * The endings a loose file is known by beside its path, the one that decides first: its content type's, then, where its
 * path has none, its text's (#2891). HTML by its type is no XML, though a piece of a page may look like some.
 */
export function knownEndings(file: { path: string; binary: boolean; text?: string }, contentType: string | null): string[] {
  const typed = contentEnding(contentType);
  const said = endingOf(file.path) === "" && typed !== ".html" && !file.binary && file.text !== undefined ? textEnding(file.text) : null;
  return [typed, said].filter((ending) => ending !== null);
}

/**
 * What a loose file, or what its pipeline gave, opens with (spec #2838, #2842), read under its path and under its path
 * with each ending it is known by ({@link knownEndings}, #2891):
 *
 * 1. the default whose pattern takes its path best, as a file does, then one that takes it by a known ending, so
 *    `*.json` takes a file known as JSON;
 * 2. the renderer a known ending names, if it takes the file as read and is more than Source, which takes any text;
 * 3. what its path alone opens it with.
 *
 * The switcher lists what takes it under any of those names.
 */
export function openLoose(
  file: { path: string; binary: boolean; text?: string },
  contentType: string | null,
  all: readonly Renderer[],
  defaults: readonly RendererDefault[],
  page: string | null = null,
): Opened {
  const paths = [file.path, ...knownEndings(file, contentType).map((ending) => `${file.path}${ending}`)];
  const under = paths.map((path) => openWith({ ...file, path }, all, defaults, page));
  const offered = all.filter((r) => under.some((one) => one.offered.includes(r)));
  for (const path of paths) {
    for (const d of taking(path, defaults, page)) {
      const renderer = offered.find((r) => r.id === d.renderer);
      if (renderer) return { offered, renderer, pattern: d.pattern };
    }
  }
  // No default decided, so each `renderer` is the first its name is offered.
  const named = under.slice(1).find((one) => one.renderer !== null && one.renderer.id !== SOURCE.id);
  return { offered, renderer: (named ?? under[0]!).renderer, pattern: null };
}

/** The pattern *Make default* writes for a file: `*.<extension>`, lowercase, or the file's whole name without one. */
export function defaultPattern(path: string): string {
  const name = path.slice(path.lastIndexOf("/") + 1);
  const dot = name.lastIndexOf(".");
  return dot > 0 ? `*${name.slice(dot).toLowerCase()}` : name;
}

/**
 * The pattern *Make default* writes for a file `opened` under the defaults:
 * the one that chose its current default (so a `docs/*.md` row is changed,
 * not shadowed by a `*.md` it outranks), unless that pattern is broader than
 * the file's own {@link defaultPattern}. A `*` row deciding a README must not
 * become "Markdown for every file": the switcher's offer is per `*.ext`. Nor may
 * a `*.json` row that took a loose file with no ending by its type or its text
 * (#2891): its pattern does not take the path, so the file's own name is written.
 */
export function makeDefaultPattern(opened: Opened, path: string): string {
  const own = defaultPattern(path);
  if (opened.pattern === null || takenBy(opened.pattern, path, true) === null || specificity(opened.pattern) < specificity(own)) return own;
  return opened.pattern;
}

/**
 * `list` with `pattern` mapped to `renderer`: the existing row (same pattern, any case, same `scope`) changed in place,
 * else one more at the end. `scope` is the adapter page a row is kept for (#2850), `null` for every file.
 */
export function withDefault(list: readonly RendererDefault[], pattern: string, renderer: string, scope: string | null = null): RendererDefault[] {
  return withRow(list, pattern, scope, { renderer });
}

/** `list` with `pattern`'s files opened through named pipeline `pipeline` (#2265): its row's renderer kept, or one more row with none. */
export function withPipeline(list: readonly RendererDefault[], pattern: string, pipeline: string, scope: string | null = null): RendererDefault[] {
  return withRow(list, pattern, scope, { pipeline });
}

function withRow(list: readonly RendererDefault[], pattern: string, given: string | null, change: Partial<RendererDefault>): RendererDefault[] {
  const key = pattern.toLowerCase();
  const scope = given === "" ? null : given;
  const at = list.findIndex((d) => d.pattern.toLowerCase() === key && (scoped(d) ? d.scope : null) === scope);
  if (at === -1) return [...list, { pattern, renderer: "", pipeline: null, ...(scope === null ? {} : { scope }), ...change }];
  return list.map((d, i) => (i === at ? { ...d, ...change } : d));
}

/**
 * What the bar on a loose file offers to save a pipeline as (spec #2838, #2850), each kept for the page it is read on:
 * its own folder and name (`Restow/desadvOut`), and that name under any folder, its folder a `*`. The words
 * come from the path. A path with no folder offers its name alone.
 */
export function looseSaves(path: string): { pattern: string; words: string }[] {
  const cut = path.lastIndexOf("/");
  const name = path.slice(cut + 1);
  if (cut <= 0) return [{ pattern: name, words: `Save as default for ${name}…` }];
  return [
    { pattern: path, words: `Save as default for ${name} in ${path.slice(0, cut)}…` },
    { pattern: `*/${name}`, words: "…in every folder…" },
  ];
}

/** A page in a generated folder opens as one, after the person's own defaults (ADR-0046); a comparison's generated files too (ux26). */
export const MADE_DEFAULTS: readonly RendererDefault[] = [
  { pattern: "*.html", renderer: "html", pipeline: null },
  { pattern: "*.htm", renderer: "html", pipeline: null },
];
