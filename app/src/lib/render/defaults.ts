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
 */
import type { NamedPipeline, RendererDefault } from "../ipc/app";
import { accepts, fits, SOURCE, type Renderer } from "./registry";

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

/** The rows of `defaults` whose pattern takes `path`, the one that decides first. */
function taking(path: string, defaults: readonly RendererDefault[]): RendererDefault[] {
  return defaults
    .map((d, at) => ({ d, at }))
    .filter(({ d }) => accepts(d.pattern, path))
    .sort((a, b) => specificity(b.d.pattern) - specificity(a.d.pattern) || a.at - b.at)
    .map(({ d }) => d);
}

/**
 * The named pipeline the file at `path` opens through (#2265), and the pattern that chose it: the most specific
 * pattern that names a pipeline still in `pipelines`; `null` where none does. For the file viewer and for a diff's
 * sides (#2270).
 */
export function defaultPipeline(
  path: string,
  defaults: readonly RendererDefault[],
  pipelines: readonly NamedPipeline[],
): { pipeline: NamedPipeline; pattern: string } | null {
  for (const d of taking(path, defaults)) {
    const pipeline = d.pipeline === null ? undefined : pipelines.find((p) => p.id === d.pipeline);
    if (pipeline !== undefined) return { pipeline, pattern: d.pattern };
  }
  return null;
}

/** What `file` opens with under `defaults`, among `all` (the registry, in order). */
export function openWith(
  file: { path: string; binary: boolean; text?: string },
  all: readonly Renderer[],
  defaults: readonly RendererDefault[],
): Opened {
  const matching = taking(file.path, defaults);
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
 * The ending a content type names (spec #2838, #2842): the one a file of that type would have, which picks the renderer
 * a loose file opens with where no default takes its path. A structured suffix (`+xml`, `+json`) names its format;
 * parameters (`; charset=…`) are left out. `null` for a type that names none knobas draws by.
 */
export function contentEnding(contentType: string | null): string | null {
  if (contentType === null) return null;
  const type = contentType.split(";")[0]!.trim().toLowerCase();
  const known = CONTENT_ENDINGS[type];
  if (known !== undefined) return known;
  if (type.endsWith("+xml")) return ".xml";
  if (type.endsWith("+json")) return ".json";
  if (type.startsWith("image/")) return `.${type.slice("image/".length)}`;
  return null;
}

const CONTENT_ENDINGS: Readonly<Record<string, string>> = {
  "application/xml": ".xml",
  "text/xml": ".xml",
  "application/json": ".json",
  "application/x-ndjson": ".ndjson",
  "application/pdf": ".pdf",
  "text/markdown": ".md",
  "text/html": ".html",
  "application/java-archive": ".jar",
  "image/svg+xml": ".svg",
  "image/jpeg": ".jpg",
};

/**
 * What a loose file opens with (spec #2838, #2842): the default whose pattern takes its path best, as a file does;
 * where none does, the renderer its content type names ({@link contentEnding}), if that one takes the file as read;
 * else what its path alone opens it with. The content type's renderer joins the switcher's list first.
 */
export function openLoose(
  file: { path: string; binary: boolean; text?: string },
  contentType: string | null,
  all: readonly Renderer[],
  defaults: readonly RendererDefault[],
): Opened {
  const opened = openWith(file, all, defaults);
  if (opened.pattern !== null) return opened;
  const ending = contentEnding(contentType);
  if (ending === null) return opened;
  // Source takes any text whatever its type: it is no renderer the type names.
  const named = openWith({ ...file, path: `loose${ending}` }, all, []).renderer;
  if (named === null || named.id === SOURCE.id) return opened;
  const offered = opened.offered.includes(named) ? opened.offered : [named, ...opened.offered];
  return { offered, renderer: named, pattern: null };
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
 * become "Markdown for every file": the switcher's offer is per `*.ext`.
 */
export function makeDefaultPattern(opened: Opened, path: string): string {
  const own = defaultPattern(path);
  if (opened.pattern === null || specificity(opened.pattern) < specificity(own)) return own;
  return opened.pattern;
}

/** `list` with `pattern` mapped to `renderer`: the existing row (same pattern, any case) changed in place, else one more at the end. */
export function withDefault(list: readonly RendererDefault[], pattern: string, renderer: string): RendererDefault[] {
  return withRow(list, pattern, { renderer });
}

/** `list` with `pattern`'s files opened through named pipeline `pipeline` (#2265): its row's renderer kept, or one more row with none. */
export function withPipeline(list: readonly RendererDefault[], pattern: string, pipeline: string): RendererDefault[] {
  return withRow(list, pattern, { pipeline });
}

function withRow(list: readonly RendererDefault[], pattern: string, change: Partial<RendererDefault>): RendererDefault[] {
  const key = pattern.toLowerCase();
  const at = list.findIndex((d) => d.pattern.toLowerCase() === key);
  if (at === -1) return [...list, { pattern, renderer: "", pipeline: null, ...change }];
  return list.map((d, i) => (i === at ? { ...d, ...change } : d));
}

/** A page in a generated folder opens as one, after the person's own defaults (ADR-0046); a comparison's generated files too (ux26). */
export const MADE_DEFAULTS: readonly RendererDefault[] = [
  { pattern: "*.html", renderer: "html", pipeline: null },
  { pattern: "*.htm", renderer: "html", pipeline: null },
];
