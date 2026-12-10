/**
 * *Compare with before* on a loose file (spec #2838, #2848): the two versions, each read as any loose file is and run
 * through the chain in the bar, and what the comparison is made of. Both sides XML, or both JSON, compare by element
 * (`TfDocDiff`, `docs/decisions/2026-11-25-xml-and-json-are-compared-by-element.md`), and by line otherwise; the lines
 * are diffed either way, for the *Lines* view beside the elements. A side whose read or chain failed is named with its
 * reason in place of the diff.
 */
import type { DiffFile, PipeRun } from "../../ipc/entity";
import { contentEnding } from "../../render/defaults";
import { XML_ENDINGS } from "../../render/languages";
import { sized } from "../../render/pipeline";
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
  // A NUL byte is what makes a file binary, as the backend tells one (`file_text::is_binary`).
  if (bytes.includes(0)) return { kind: "failed", why: "it is binary, with no text to compare: put a step that decodes it on the pipeline" };
  return { kind: "text", text: endless(new TextDecoder().decode(bytes)), name: path, contentType };
}

/** What a chain gave: its text, named as the chain named it, or why it gave none. */
export function sideOfRun(run: PipeRun): CompareSide {
  if (run.outcome === "failed") return { kind: "failed", why: `its pipeline failed at step ${run.failure.index + 1}, ${run.failure.name}: ${run.failure.error}` };
  if (run.output.kind === "bytes") return { kind: "failed", why: `its pipeline gave ${sized(run.output.size)} of bytes, not text` };
  return { kind: "text", text: endless(run.output.text), name: run.name, contentType: null };
}

/** The endings a JSON document is named by, as the diff's *Rendered* plans one (`rendered.ts` `docHint`). */
const JSON_ENDINGS: readonly string[] = ["json", "geojson", "webmanifest", "har"];

/** What a side is by element: by its name's ending, as the viewer reads an XML file by it, else by its content type. */
function docKind(name: string, contentType: string | null): "xml" | "json" | null {
  const base = name.slice(name.lastIndexOf("/") + 1);
  const dot = base.lastIndexOf(".");
  const ending = dot > 0 ? base.slice(dot + 1).toLowerCase() : null;
  if (ending !== null && XML_ENDINGS.includes(ending)) return "xml";
  if (ending !== null && JSON_ENDINGS.includes(ending)) return "json";
  if (ending !== null) return null;
  const typed = contentEnding(contentType);
  return typed === ".xml" ? "xml" : typed === ".json" ? "json" : null;
}

/** The comparison of `before` and `after`, the loose file at `path` and the one it follows. */
export function compareSides(path: string, before: CompareSide, after: CompareSide): Comparison {
  if (before.kind === "reading" || after.kind === "reading") return { kind: "waiting" };
  if (before.kind === "failed" || after.kind === "failed") {
    return { kind: "failed", before: before.kind === "failed" ? before.why : null, after: after.kind === "failed" ? after.why : null };
  }
  const [was, is] = [docKind(before.name, before.contentType), docKind(after.name, after.contentType)];
  return { kind: "compared", as: was === is ? was : null, before: before.text, after: after.text, lines: lineDiff(path, before.text, after.text) };
}
