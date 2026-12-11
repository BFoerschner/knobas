/**
 * *Compare with before* on a loose file (spec #2838, #2848): the two versions, each read as any loose file is and run
 * through the chain in the bar, and what the comparison is made of. Both sides XML, or both JSON, compare by element
 * (`TfDocDiff`, `docs/decisions/2026-11-25-xml-and-json-are-compared-by-element.md`), and by line otherwise; the lines
 * are diffed either way, for the *Lines* view beside the elements. A side whose read or chain failed is named with its
 * reason in place of the diff.
 */
import type { DiffFile, PipeRun, PipeStep } from "../../ipc/entity";
import { knownEndings, typeAfter } from "../../render/defaults";
import { endingOf, JSON_ENDINGS } from "../../render/json-sniff";
import { XML_ENDINGS } from "../../render/languages";
import { isBinary, sized } from "../../render/pipeline";
import { lineDiff } from "../diff/line-diff";

/** One side as it stands: still reading, the text it gave (named, for its kind), or why it gave none. */
export type CompareSide =
  | { kind: "reading" }
  | { kind: "text"; text: string; name: string; contentType: string | null }
  | { kind: "failed"; why: string };

/** What the comparison draws. `as` is the kind both sides are compared by element as, `null` for lines only. */
export type Comparison =
  | { kind: "waiting" }
  | { kind: "failed"; before: string | null; after: string | null }
  | { kind: "compared"; as: "xml" | "json" | null; before: string; after: string; lines: DiffFile };

/** A last line's newline ends that line, as git reads a file; it is not one more empty line. */
const endless = (text: string) => (text.endsWith("\n") ? text.slice(0, -1) : text);

/** A side whose read was refused, named with the reason. */
export const unread = (why: string): CompareSide => ({ kind: "failed", why: `it could not be read: ${why}` });

/** A side whose chain the app could not run, named with the reason. */
export const unpiped = (why: string): CompareSide => ({ kind: "failed", why: `its pipeline could not read it: ${why}` });

/** A loose file's bytes as read, with no chain: its text, named by its path and content type. */
export function sideOfBytes(bytes: Uint8Array, path: string, contentType: string | null): CompareSide {
  if (isBinary(bytes)) return { kind: "failed", why: "it is binary, with no text to compare: put a step that decodes it on the pipeline" };
  return { kind: "text", text: endless(new TextDecoder().decode(bytes)), name: path, contentType };
}

/** What the chain `steps` gave a file of `contentType`: its text, named as the chain named it, or why it gave none. */
export function sideOfRun(run: PipeRun, steps: readonly PipeStep[], contentType: string | null): CompareSide {
  if (run.outcome === "failed") return { kind: "failed", why: `its pipeline failed at step ${run.failure.index + 1}, ${run.failure.name}: ${run.failure.error}` };
  if (run.output.kind === "bytes") return { kind: "failed", why: `its pipeline gave ${sized(run.output.size)} of bytes, not text` };
  return { kind: "text", text: endless(run.output.text), name: run.name, contentType: typeAfter(steps, contentType) };
}

/** The endings the JSON view opens (`json-sniff.ts`), which the diff's *Rendered* plans as JSON too (`rendered.ts` `docHint`). */
const JSON_NAMED: ReadonlySet<string> = new Set(JSON_ENDINGS);

/**
 * What a side is by element: by its name's ending, as the viewer reads an XML or a JSON file by it, else by its content
 * type, else by its text (#2891), as the viewer knows a file whose path has no ending.
 */
function docKind({ name, contentType, text }: Extract<CompareSide, { kind: "text" }>): "xml" | "json" | null {
  const ending = endingOf(name);
  if (XML_ENDINGS.includes(ending)) return "xml";
  if (JSON_NAMED.has(ending)) return "json";
  if (ending !== "") return null;
  const known = knownEndings({ path: name, binary: false, text }, contentType).find((one) => one === ".xml" || one === ".json");
  return known === ".xml" ? "xml" : known === ".json" ? "json" : null;
}

/** The comparison of `before` and `after`, the loose file at `path` and the one it follows. */
export function compareSides(path: string, before: CompareSide, after: CompareSide): Comparison {
  if (before.kind === "reading" || after.kind === "reading") return { kind: "waiting" };
  if (before.kind === "failed" || after.kind === "failed") {
    return { kind: "failed", before: before.kind === "failed" ? before.why : null, after: after.kind === "failed" ? after.why : null };
  }
  const [was, is] = [docKind(before), docKind(after)];
  return { kind: "compared", as: was === is ? was : null, before: before.text, after: after.text, lines: lineDiff(path, before.text, after.text) };
}
