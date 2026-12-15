/**
 * ***Open with ›*** (#2983): a part of what is drawn opened in the value viewer through a saved pipeline, a fixed step
 * of today, or none. A part is a JSON value, object or list, an XML element, its text or an attribute, a selection or a
 * line of Source, or a whole file from its head; each is a range of the file's bytes, which `Take` cuts in the backend,
 * so the page never sends a value of a file (ADR-0059). A text value of an adapter's page has no file: the value dialog
 * (#2973) hands its text to `text_piped`, as a schema's example does.
 *
 * The saved pipelines are listed last used first, then the rest in their saved order. The order is this machine's, kept
 * in `localStorage` as the ids picked, newest first, at most {@link USED_AT_MOST}; a pipeline deleted since drops out as
 * the list is read (Fable's consult, 2026-12-15). Every saved pipeline is listed, also one that may not fit: knobas
 * can't know before it runs, and one that fails says at which step in the viewer.
 */
import type { NamedPipeline } from "../ipc/app";
import type { PipeRun, PipeStep } from "../ipc/entity";
import { keptValue, windowStorage, type KeptValue } from "../tf/kept-value";
import type { End } from "./value-guess";

/** A fixed step of today's menu. */
export type FixedStep = "base64_decode" | "url_decode" | "unescape" | "jwt";

/** How *Open with ›* opens a part: a saved pipeline, a fixed step, or none (*Another step, or another renderer…*). */
export type OpenHow = { named: NamedPipeline } | { step: FixedStep } | null;

/** A part of what is drawn that a pipeline can open (#2983). */
export interface Opens {
  /** What it is, as the item says it: `details`, `the object`, `the selection`, `line 12`, `the file`. */
  what: string;
  open: (how: OpenHow) => void;
}

/** The fixed steps, in today's words. */
export const FIXED_STEPS: readonly { step: FixedStep; words: string }[] = [
  { step: "base64_decode", words: "base64 decode" },
  { step: "url_decode", words: "URL decode" },
  { step: "unescape", words: "unescape XML or HTML" },
  { step: "jwt", words: "JWT" },
];

/** The most picks kept. */
export const USED_AT_MOST = 20;
/** A submenu with more rows than this has a filter (rules not counted). */
export const FILTER_PAST = 8;

/** The saved pipelines, the ids in `used` first in that order, then the rest in their saved order. */
export function lastUsedFirst(saved: readonly NamedPipeline[], used: readonly string[]): NamedPipeline[] {
  const byId = new Map(saved.map((p) => [p.id, p]));
  const first = used.flatMap((id) => byId.get(id) ?? []);
  const taken = new Set(first.map((p) => p.id));
  return [...first, ...saved.filter((p) => !taken.has(p.id))];
}

/** The picks kept on this machine. */
export interface OpenWithUsed {
  /** The ids picked, newest first, of the pipelines still saved. */
  read(saved: readonly NamedPipeline[]): string[];
  /** `id` picked now: first, once. */
  mark(id: string, saved: readonly NamedPipeline[]): void;
}

export function openWithUsed(kept: KeptValue = keptValue(windowStorage, "knobas.openWith.used")): OpenWithUsed {
  const all = (): string[] => {
    try {
      const read: unknown = JSON.parse(kept.read() ?? "[]");
      return Array.isArray(read) ? read.filter((id): id is string => typeof id === "string") : [];
    } catch {
      return [];
    }
  };
  const read = (saved: readonly NamedPipeline[]) => {
    const ids = new Set(saved.map((p) => p.id));
    return all().filter((id) => ids.has(id));
  };
  return {
    read,
    mark(id, saved) {
      kept.write(JSON.stringify([id, ...read(saved).filter((one) => one !== id)].slice(0, USED_AT_MOST)));
    },
  };
}

/** A row of the submenu: what it opens with, or a rule. */
export type OpenRow = { id: string; label: string; how: OpenHow } | { rule: true };

/** The submenu: the saved pipelines as ordered, a rule, the fixed steps, a rule, *Another step, or another renderer…*. */
export function openWithRows(saved: readonly NamedPipeline[]): OpenRow[] {
  const named: OpenRow[] = saved.map((p) => ({ id: `with-p:${p.id}`, label: p.name, how: { named: p } }));
  return [
    ...named,
    ...(named.length > 0 ? [{ rule: true } as const] : []),
    ...FIXED_STEPS.map((f): OpenRow => ({ id: `with-${f.step}`, label: f.words, how: { step: f.step } })),
    { rule: true },
    { id: "with-other", label: "Another step, or another renderer…", how: null },
  ];
}

/** What the value viewer opens on: `named` for a saved pipeline, else `first`, a fixed step or none drawn as text. */
export function viewerStart(how: OpenHow): { named: NamedPipeline | null; first: { steps: PipeStep[]; end: End | null } | null } {
  if (how === null) return { named: null, first: { steps: [], end: "text" } };
  if ("named" in how) return { named: how.named, first: null };
  return { named: null, first: { steps: [{ step: how.step } as PipeStep], end: null } };
}

/** How many UTF-8 bytes `text` holds from `from` to `to`. */
function utf8(text: string, from: number, to: number): number {
  let n = 0;
  for (let i = from; i < to; i += 1) {
    const c = text.charCodeAt(i);
    if (c < 0x80) n += 1;
    else if (c < 0x800) n += 2;
    else if (c >= 0xd800 && c <= 0xdbff) {
      n += 4;
      i += 1;
    } else n += 3;
  }
  return n;
}

/** Characters `from` to `to` of `text` as its UTF-8 bytes, counted from after a byte-order mark, as `Take` counts. */
export function textBytes(text: string, from: number, to: number): { from: number; to: number } {
  const bom = text.charCodeAt(0) === 0xfeff ? 1 : 0;
  const start = utf8(text, bom, Math.max(bom, from));
  return { from: start, to: start + utf8(text, Math.max(bom, from), Math.max(bom, to)) };
}

/** A whole file of `size` bytes: all of it after a byte-order mark, where it starts with one (`marked`). */
export function wholeFile(size: number, marked: boolean): { from: number; to: number } {
  return { from: 0, to: marked ? Math.max(0, size - 3) : size };
}

/**
 * A whole file the page holds as text, `size` bytes: all of it after a byte-order mark. A text decoded with the mark
 * taken off (the working tree's files are) says it by its bytes: `whole`, it is three short of the file.
 */
export function wholeText(size: number, text: string, whole: boolean): { from: number; to: number } {
  return wholeFile(size, text.charCodeAt(0) === 0xfeff || (whole && textBytes(text, 0, text.length).to === size - 3));
}

/** Whether bytes start with UTF-8's byte-order mark. */
export const startsMarked = (bytes: ArrayLike<number>): boolean => bytes[0] === 0xef && bytes[1] === 0xbb && bytes[2] === 0xbf;

/** How a value pipeline runs over the file, `Take` first, and *Download* (`null`: nothing saves it). */
export interface ValuePorts {
  run: (steps: PipeStep[]) => Promise<PipeRun>;
  save: ((steps: PipeStep[], name: string) => Promise<string>) | null;
}

/**
 * A level under the one open, as its head's way down says it (#2983): the part it opened on, its chain in the bar's
 * words or the saved pipeline's name, and what closes every dialog above it.
 */
export interface WayLevel {
  part: string;
  chain: readonly string[];
  back: () => void;
}

/**
 * The ports of a level opened from what a level above the file put out (#2983): its steps run after `before`, that
 * level's `Take` and chain, so its own `Take` cuts from that output, and the whole chain runs from the file in the
 * backend. A failure is counted from its own `Take`, as the first level counts it: the bar marks its own step.
 */
export function nestedPorts(parent: ValuePorts, before: readonly PipeStep[]): ValuePorts {
  const save = parent.save;
  return {
    run: (steps) =>
      parent.run([...before, ...steps]).then((ran) =>
        ran.outcome === "failed" && ran.failure.index > before.length ? { ...ran, failure: { ...ran.failure, index: ran.failure.index - before.length } } : ran,
      ),
    save: save === null ? null : (steps, name) => save([...before, ...steps], name),
  };
}
