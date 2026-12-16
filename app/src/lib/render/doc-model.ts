/**
 * The document worker's half of the XML view (its design, 2026-11-23, sections 7 to 9 and 27): each open document's
 * outline, kept by its text, and the answers the view asks of it. The view holds a `DocSession` (`doc-port.ts`); this
 * runs in `doc.worker.ts`, and on the page's thread in tests and where a worker cannot start.
 *
 * What crosses to the page is small and asked for: once, the fold table (a few columns); on a pick, the way down and
 * what the picked element holds; on leaving a file, its folds' names. The outline itself never crosses.
 */
import { jsonAtPlace, jsonByLine, jsonCrumbs, jsonExamples, jsonFoldRows, jsonFoldTable, jsonPartSpansOn, jsonPartsOn, jsonPicked, jsonRow, jsonValuesOn, layOutJson, mapJsonPos } from "./doc-json";
import { jsonAt, jsonPathOf, jsonValue, readJson, stepsOf, type JsonOutline } from "./json-outline";
import { XSI_NS } from "./xml-names";
import { layOutXml } from "./doc-line";
import { compareDocs } from "./doc-compare";
import { CHARACTERS, ELEMENTS, LINES, type FoldTable } from "./doc-folds";
import { COMMENT, EL, TEXT, CDATA, PI, decode, lineOfNode, nameOf, namePathOf, nodeAtPath, pathOf, readXml, stepOf, stringOf, type XmlOutline } from "./xml-outline";
import { counted, readsAsBase64 } from "./value-guess";
import { XPathError, compile, describe, prefixesOf, run, type Answer } from "./xml-xpath";

/** One crumb of the way down: a name, and the line it stands on. */
export interface Crumb {
  name: string;
  line: number;
}

/** What the picked line holds (section 9). */
export interface Picked {
  /** Its row. */
  node: number;
  name: string;
  /** *Element*, *Comment*, … */
  what: string;
  line: number;
  /** An XPath that finds it alone. */
  path: string;
  namespace: string | null;
  attributes: { name: string; value: string }[];
  /** What it holds, counted by name: the first fourteen names, and how many more. */
  holds: { name: string; count: number }[];
  holdsMore: number;
  /** Its value cut at 240 characters, and how long it is; `null` where it holds elements. */
  value: string | null;
  valueLength: number;
}

/** What `open` answers: the document's shape, the fold table, and what its root says. */
export interface DocOpened {
  lines: number;
  nodes: number;
  folds: FoldTable;
  error: { message: string; line: number } | null;
  /** The root's name, its namespace, and where it says its schema is. */
  root: { name: string; namespace: string; location: string | null; prefixes: Record<string, string> } | null;
  /** Whether the root stands under a default namespace (the query's hint, section 21). */
  defaultNs: boolean;
}

/** Which reader a document is read by. */
export type DocKind = "xml" | "json" | "jsonl";

/** One call of a session. */
export type DocCall =
  /** `as`: the reader, the XML view's by default; `jsonl` reads a value a line. */
  | { kind: "open"; text: string; as?: DocKind }
  | { kind: "at"; line: number; column?: number }
  | { kind: "keys"; lines: number[] }
  | { kind: "find"; keys: string[] }
  | { kind: "query"; source: string }
  | { kind: "results"; from: number; count: number }
  | { kind: "copy"; what: CopyWhat }
  | { kind: "examples" }
  | { kind: "like"; line: number; column?: number }
  | { kind: "values"; lines: number[]; all: boolean; column?: number }
  /** The parts *Open with ›* opens on these lines (#2983); with `column`, at that place on the line. */
  | { kind: "parts"; lines: number[]; column?: number }
  /** The clickable spans of parts on each line (#3021), so right-click picks the innermost element synchronously. */
  | { kind: "partSpans"; lines: number[] }
  /** Maps a selection range in the shown text (as written or laid out) to the file's UTF-8 bytes (#3021). */
  | { kind: "range"; from: number; to: number }
  | { kind: "layout" }
  /** The lines of the nodes libxml2's findings name by their paths (the XML view's section 12): -1 where none. */
  | { kind: "places"; paths: (string | null)[] }
  /** The element on a line (or at `column`) as names with their namespaces, from the root down: what its declaration is found by. */
  | { kind: "names"; line: number; column?: number }
  /** A jq answer's paths made rows by the outline (the JSON view, section 26): its results, the lines it marks. */
  | { kind: "jsonRows"; paths: (string | number)[][] }
  /** Two texts compared by element (C1): no session of its own. */
  | { kind: "compare"; before: string | null; after: string | null; as: "xml" | "json" }
  | { kind: "close" };

/** One row of a query's results, as the rail draws it. */
export interface ResultRow {
  /** The node: its row, or the row count plus its attribute row. */
  node: number;
  line: number;
  name: string;
  /** Its value cut at {@link VALUE_CUT}, or `null` for an element that holds elements. */
  value: string | null;
  /** How many elements it holds, where it holds some. */
  kids: number;
  /** A JSON array's or object's: what it counts, its items or its members (the XML view counts elements). */
  holds?: "items" | "members";
}

/** What a query answered (section 22). */
export type QueryAnswer =
  | { state: "nodes"; count: number; rows: ResultRow[]; lines: Uint32Array; ms: number }
  | { state: "value"; type: "number" | "string" | "boolean"; text: string; ms: number }
  | { state: "error"; message: string; at: number }
  | { state: "stopped"; message: string; ms: number }
  /** A jq filter that makes new values (section 26): nothing in the document is what it answered. */
  | { state: "values"; count: number; values: string[]; ms: number };

/** A value of the document on a line, where a value pipeline's `Take` finds it (section 16). */
export interface ValueAt {
  line: number;
  node: number;
  /** The element's or attribute's name, as written. */
  name: string;
  /** The names down to it, no positions: what a kept chain is found by. `MIME_EMBEDDED/MIME_DATA`. */
  field: string;
  /** Where its bytes are in the file, counted from after a byte-order mark. */
  from: number;
  to: number;
  read: "xml_text" | "xml_attribute" | "json_string";
  /** Its start, references read: 4 KB at most. */
  head: string;
  /** Its whole length in characters, as the file writes it. */
  length: number;
  /** How many characters it has without its white space, once its references or escapes are read where it may be base64. */
  bare: number;
  /** How many `=` end it (`Whole` in `value-guess.ts`). */
  pad: number;
  /** What the file says of it. */
  said: { mime?: string; base64?: boolean };
  /** A name the document gives beside it: openTRANS's `FILE_NAME`, a `filename` attribute. */
  fileName: string | null;
  /** A JSON value's path from its document's root (`data[0].value`), as the way down says it (#2983); none in XML. */
  jsonPath?: string;
}

/**
 * A part of the document on a line that *Open with ›* opens (#2983): where `Take` cuts it and how it reads it, as the
 * value viewer's `LookedAt` names a value, and `what` it is as the menu says it (`details`, `@href`, `the object`).
 */
export interface PartAt {
  what: string;
  line: number;
  /** Where its bytes are in the file, counted from after a byte-order mark. */
  from: number;
  to: number;
  read: ValueAt["read"] | "bytes";
  name: string;
  field: string | null;
  /** How long it is, in characters. */
  length: number;
  fileName: string | null;
  /** A JSON part's path from its document's root (`data[0].value`), as the way down says it; none for the root or in XML. */
  jsonPath?: string;
}

/** One clickable span of parts on a line (#3021): 0-based character columns `[from, to)` covered by an element or value. */
export interface PartSpan {
  from: number;
  to: number;
  parts: PartAt[];
}

/** A text selection mapped to the file's UTF-8 bytes after any BOM (#3021). */
export interface RangeBytes {
  from: number;
  to: number;
  length: number;
  line: number;
}

/** What *Copy ▾* copies of a query's results. */
export type CopyWhat = "written" | "values" | "lines";

/** Results handed to the page at a time (section 27). */
export const RESULTS_AT_ONCE = 2000;
/** The most of a value a result's row says. */
export const VALUE_CUT = 120;
/** A query may look at 50 rows for every row of the document, at least 4 million, and at most 1.5 s (section 22). */
export const LOOKS_A_ROW = 50;
export const LOOKS_AT_LEAST = 4_000_000;
export const QUERY_MS = 1500;

/** A document kept: its outline and, by line, the first element on each line. */
export interface Kept {
  /** The file as written, where this is its layout (section 6): a value's place is found there, by its row. */
  origin?: Kept;
  /** UTF-8 bytes before every 4,096th character: a character's place made a byte's quickly. */
  bytesAt?: Uint32Array;
  outline: XmlOutline | JsonOutline;
  byLine: Int32Array;
  folds: FoldTable;
  /** Each fold's row. */
  foldRows: Int32Array;
}

/** The outlines read lately, by text, the newest last: a file opened again asks nothing of the reader. */
const recent: { text: string; as: DocKind; kept: Kept }[] = [];
/** Section 32, risk 12: four documents or 256 MB of text, whichever is less. */
const RECENT = 4;
const RECENT_TEXT = 256 * 1024 * 1024;

function keep(text: string, as: DocKind = "xml"): Kept {
  const at = recent.findIndex((r) => r.as === as && r.text.length === text.length && r.text === text);
  if (at !== -1) {
    const [hit] = recent.splice(at, 1);
    recent.push(hit!);
    return hit!.kept;
  }
  let kept: Kept;
  if (as === "xml") {
    const outline = readXml(text);
    const foldRows = foldingRows(outline);
    kept = { outline, byLine: elementsByLine(outline), folds: foldTable(outline, foldRows), foldRows };
  } else {
    const outline = readJson(text, as === "jsonl");
    const foldRows = jsonFoldRows(outline);
    kept = { outline, byLine: jsonByLine(outline), folds: jsonFoldTable(outline, foldRows), foldRows };
  }
  recent.push({ text, as, kept });
  let held = recent.reduce((sum, r) => sum + r.text.length, 0);
  while (recent.length > RECENT || (held > RECENT_TEXT && recent.length > 1)) held -= recent.shift()!.text.length;
  return kept;
}

/** The first element that starts on each line (from 1), or -1. */
function elementsByLine(o: XmlOutline): Int32Array {
  const by = new Int32Array(o.lines + 2).fill(-1);
  for (let i = 1; i < o.n; i += 1) {
    if (o.type[i] !== EL) continue;
    const l = o.line[i]!;
    if (by[l] === -1) by[l] = i;
  }
  return by;
}

/** The rows that fold, in order of their line: the first element or comment that starts on a line and ends on a later one. */
export function foldingRows(o: XmlOutline): Int32Array {
  const taken = new Uint8Array(o.lines + 2);
  let n = 0;
  const rows = new Int32Array(Math.max(0, o.lines));
  for (let i = 1; i < o.n; i += 1) {
    const t = o.type[i];
    if (t !== EL && t !== COMMENT) continue;
    const l = o.line[i]!;
    if (Math.min(o.endLine[i]!, o.lines) > l && taken[l] === 0) {
      taken[l] = 1;
      rows[n++] = i;
    }
  }
  return rows.subarray(0, n);
}

/** What folds, as the page reads it (`doc-folds.ts`). */
export function foldTable(o: XmlOutline, rows: Int32Array = foldingRows(o)): FoldTable {
  const byLine = new Int32Array(o.lines + 2).fill(-1);
  const n = rows.length;
  for (let f = 0; f < n; f += 1) byLine[o.line[rows[f]!]!] = f;
  const line = new Uint32Array(n);
  const end = new Uint32Array(n);
  const depth = new Uint16Array(n);
  const count = new Uint32Array(n);
  const unit = new Uint8Array(n);
  const closer = new Uint32Array(n);
  const closers: string[] = [];
  const closerId = new Map<string, number>();
  const idOf = (s: string) => {
    let id = closerId.get(s);
    if (id === undefined) {
      id = closers.length;
      closers.push(s);
      closerId.set(s, id);
    }
    return id;
  };
  for (let f = 0; f < n; f += 1) {
    const i = rows[f]!;
    line[f] = o.line[i]!;
    end[f] = Math.min(o.endLine[i]!, o.lines);
    depth[f] = o.depth[i]!;
    if (o.type[i] === COMMENT) {
      count[f] = end[f]! - line[f]! + 1;
      unit[f] = LINES;
      closer[f] = idOf("-->");
    } else if (o.close[i] === o.end[i] && o.close[i] === o.open[i]) {
      // A self-closed tag written over several lines: it hides the rest of its attributes.
      count[f] = end[f]! - line[f]!;
      unit[f] = LINES;
      closer[f] = idOf("/>");
    } else if (o.kids[i]! > 0) {
      count[f] = o.kids[i]!;
      unit[f] = ELEMENTS;
      closer[f] = idOf(`</${nameOf(o, i)}>`);
    } else {
      count[f] = o.close[i]! - o.open[i]!;
      unit[f] = CHARACTERS;
      closer[f] = idOf(`</${nameOf(o, i)}>`);
    }
  }
  return { lines: o.lines, byLine, line, end, depth, count, unit, closer, closers };
}

/** Character offsets `[start, end)` of line `line` (from 1), excluding its trailing `\n` / `\r\n`, or `null`. */
export function lineBounds(o: { text: string; starts: Uint32Array; lines: number }, line: number): [number, number] | null {
  if (line < 1 || line > o.lines) return null;
  const ls = o.starts[line - 1]!;
  let le = line < o.starts.length ? o.starts[line]! - 1 : o.text.length;
  if (le > ls && o.text.charCodeAt(le - 1) === 13) le -= 1;
  return [ls, le];
}

/** Binary search for the last node row in `1..o.n-1` whose `start` is at or before `offset`; 0 for none. */
export function lastStartingAt(o: { n: number; start: Uint32Array }, offset: number): number {
  let lo = 1;
  let hi = o.n - 1;
  let hit = 0;
  while (lo <= hi) {
    const mid = (lo + hi) >>> 1;
    if (o.start[mid]! <= offset) {
      hit = mid;
      lo = mid + 1;
    } else hi = mid - 1;
  }
  return hit;
}

/** The 1-based line number of character offset `pos` in a document with line starts `starts`. */
function lineAtOffset(starts: Uint32Array, pos: number): number {
  let lo = 0;
  let hi = starts.length - 1;
  let hit = 0;
  while (lo <= hi) {
    const mid = (lo + hi) >>> 1;
    if (starts[mid]! <= pos) {
      hit = mid;
      lo = mid + 1;
    } else hi = mid - 1;
  }
  return hit + 1;
}

/** The node a line stands for: the first element that starts on it, else the innermost one it lies inside; -1 for none. */
export function nodeOnLine(o: XmlOutline, byLine: Int32Array, line: number): number {
  if (line < 1 || line > o.lines) return -1;
  const el = byLine[line] ?? -1;
  if (el !== -1) return el;
  for (let l = line - 1; l >= 1; l -= 1) {
    const e = byLine[l]!;
    if (e === -1) continue;
    let last = e;
    for (let i = e + 1; i < o.n && o.line[i]! === l; i += 1) if (o.type[i] === EL) last = i;
    for (let at = last; at > 0; at = o.parent[at]!) if (o.type[at] === EL && o.endLine[at]! >= line) return at;
    return -1;
  }
  return -1;
}

/** The innermost element at `(line, column)`, or `nodeOnLine` when no column is given or no element sits there. */
export function nodeAt(o: XmlOutline, byLine: Int32Array, line: number, column?: number): number {
  if (column === undefined) return nodeOnLine(o, byLine, line);
  const bounds = lineBounds(o, line);
  if (bounds === null) return -1;
  const [ls, le] = bounds;
  let first = ls;
  while (first < le && o.text.charCodeAt(first) <= 32) first += 1;
  const offset = first < le ? Math.max(first, Math.min(le - 1, ls + Math.max(0, column))) : le;
  for (let at = lastStartingAt(o, offset); at > 0; at = o.parent[at]!) {
    if (o.type[at] === EL && offset < o.end[at]!) return at;
  }
  return nodeOnLine(o, byLine, line);
}

/** The way down to a node: each element above it and itself, its position written where it has siblings of its name. */
export function crumbsOf(o: XmlOutline, node: number): Crumb[] {
  const out: Crumb[] = [];
  for (let at = node; at > 0; at = o.parent[at]!) if (o.type[at] === EL) out.push({ name: stepOf(o, at), line: o.line[at]! });
  return out.reverse();
}

const WHAT: Record<number, string> = { [EL]: "Element", [TEXT]: "Text", [CDATA]: "CDATA", [COMMENT]: "Comment", [PI]: "Instruction" };
/** The most of a value the picked element shows. */
export const VALUE_SHOWN = 240;
/** The most attributes the picked element lists. */
export const ATTRIBUTES_SHOWN = 40;

/** What node `node` holds, for the column beside the document. */
export function pickedOf(o: XmlOutline, node: number): Picked {
  const attributes: { name: string; value: string }[] = [];
  for (let a = o.a0[node]!, e = a + o.an[node]!; a < e; a += 1) {
    const name = o.names[o.aName[a]!]!;
    if (name === "xmlns" || name.startsWith("xmlns:")) continue;
    if (attributes.length === ATTRIBUTES_SHOWN) break;
    attributes.push({ name, value: stringOf(o, o.n + a).slice(0, 120) });
  }
  const by = new Map<number, number>();
  for (let c = o.first[node]!; c !== -1; c = o.next[c]!) if (o.type[c] === EL) by.set(o.name[c]!, (by.get(o.name[c]!) ?? 0) + 1);
  const holds = [...by].slice(0, 14).map(([id, count]) => ({ name: o.names[id]!, count }));
  let value: string | null = null;
  let valueLength = 0;
  if (o.kids[node] === 0) {
    const whole = stringOf(o, node).trim();
    valueLength = whole.length;
    value = whole.length > VALUE_SHOWN ? `${whole.slice(0, VALUE_SHOWN - 3)}…` : whole;
  }
  const ns = o.type[node] === EL ? o.uris[o.ns[node]!]! : "";
  return {
    node,
    name: nameOf(o, node),
    what: WHAT[o.type[node]!] ?? "Node",
    line: o.line[node]!,
    path: pathOf(o, node),
    namespace: ns === "" ? null : ns,
    attributes,
    holds,
    holdsMore: Math.max(0, by.size - 14),
    value,
    valueLength,
  };
}

/** Where the root says its schema is: the location paired with its namespace, or the no-namespace one. */
function locationOf(o: XmlOutline, root: number, namespace: string): string | null {
  for (let a = o.a0[root]!, e = a + o.an[root]!; a < e; a += 1) {
    const local = o.names[o.aLocal[a]!];
    if (o.uris[o.aNs[a]!] !== XSI_NS) continue;
    const value = stringOf(o, o.n + a).trim();
    if (local === "noNamespaceSchemaLocation" && value !== "") return value;
    if (local === "schemaLocation") {
      const parts = value.split(/\s+/);
      for (let k = 0; k + 1 < parts.length; k += 2) if (parts[k] === namespace) return parts[k + 1]!;
      if (parts.length >= 2) return parts[1]!;
    }
  }
  return null;
}

/** The prefixes in scope at a node, its parents' too: how a document writes the names a check speaks of. */
function prefixesAt(o: XmlOutline, node: number): Record<string, string> {
  const scope = o.scopes[o.scope[node]!] ?? {};
  const out: Record<string, string> = {};
  for (const p in scope) if (p !== "" && p !== "xml") out[p] = scope[p]!;
  return out;
}

function opened(k: Kept): DocOpened {
  const o = k.outline;
  if (o.kind === "json") return { lines: o.lines, nodes: o.n - 1, folds: k.folds, error: o.error, root: null, defaultNs: false };
  const root = o.root;
  const namespace = root === -1 ? "" : o.uris[o.ns[root]!]!;
  return {
    lines: o.lines,
    nodes: o.n - 1 + o.attrs,
    folds: k.folds,
    error: o.error,
    root: root === -1 ? null : { name: nameOf(o, root), namespace, location: locationOf(o, root, namespace), prefixes: prefixesAt(o, root) },
    defaultNs: root !== -1 && (o.scopes[o.scope[root]!]![""] ?? "") !== "",
  };
}

/** A session: its document, and its last query's nodes, for the rows asked for as the list scrolls and for a copy. */
export interface DocSessionState {
  k: Kept;
  last: number[];
}

/** Each session's document. */
export type DocSessions = Map<number, DocSessionState>;

/** Answers one call of session `session`: in the worker, or on this thread. */
export function answerDoc(sessions: DocSessions, session: number, call: DocCall): unknown {
  if (call.kind === "compare") return compareDocs(call.before, call.after, call.as);
  if (call.kind === "open") {
    const k = keep(call.text, call.as ?? "xml");
    sessions.set(session, { k, last: [] });
    return opened(k);
  }
  if (call.kind === "close") {
    sessions.delete(session);
    return null;
  }
  const held = sessions.get(session);
  if (held === undefined) return null;
  if (held.k.outline.kind === "json") return answerJson(held, call);
  const k = held.k as Kept & { outline: XmlOutline };
  const o = k.outline;
  if (call.kind === "at") {
    const node = nodeAt(o, k.byLine, call.line, call.column);
    if (node <= 0) return { crumbs: [], picked: null };
    return { crumbs: crumbsOf(o, node), picked: pickedOf(o, node) };
  }
  if (call.kind === "keys") {
    // A fold's name across versions of the file: the names down to its element, with positions.
    return call.lines.map((line) => {
      const f = k.folds.byLine[line] ?? -1;
      return f === -1 ? null : pathOf(o, k.foldRows[f]!);
    });
  }
  if (call.kind === "query") {
    const answer = query(o, call.source);
    held.last = answer.ids;
    return answer.answer;
  }
  if (call.kind === "results") return held.last.slice(call.from, call.from + call.count).map((id) => resultRow(o, id));
  if (call.kind === "copy") return copyOf(o, held.last, call.what);
  if (call.kind === "examples") return examplesOf(o);
  if (call.kind === "like") {
    const node = nodeAt(o, k.byLine, call.line, call.column);
    if (node <= 0) return null;
    const up = o.parent[node]!;
    return up > 0 && o.type[up] === EL ? `//${nameOf(o, up)}/${nameOf(o, node)}` : `//${nameOf(o, node)}`;
  }
  if (call.kind === "layout") {
    // The session goes on over the document laid out: its rows are the file's, in the same order.
    const laid = layOutXml(o);
    const next = keep(laid);
    if (next !== k) next.origin = k.origin ?? k;
    held.k = next;
    held.last = [];
    return { text: laid, opened: opened(next) };
  }
  if (call.kind === "values") {
    const out: Record<number, ValueAt[]> = {};
    for (const line of call.lines) out[line] = valuesOn(k, line, call.all, call.column);
    return out;
  }
  if (call.kind === "parts") {
    const out: Record<number, PartAt[]> = {};
    for (const line of call.lines) out[line] = partsOn(k, line, call.column);
    return out;
  }
  if (call.kind === "partSpans") {
    const out: Record<number, PartSpan[]> = {};
    for (const line of call.lines) out[line] = partSpansOn(k, line);
    return out;
  }
  if (call.kind === "range") return rangeBytes(k, call.from, call.to);
  if (call.kind === "places") {
    // A finding is put on its line by its path, never by libxml2's line, which is 16 bits (past 65,535 every one says
    // 65,535) and is the file's own where knobas laid it out.
    return call.paths.map((p) => {
      if (p === null) return -1;
      const node = nodeAtPath(o, p);
      return node <= 0 ? -1 : lineOfNode(o, node);
    });
  }
  if (call.kind === "names") {
    const node = nodeAt(o, k.byLine, call.line, call.column);
    const out: { ns: string; local: string; line: number }[] = [];
    for (let at = node; at > 0; at = o.parent[at]!) if (o.type[at] === EL) out.push({ ns: o.uris[o.ns[at]!] ?? "", local: o.names[o.local[at]!]!, line: o.line[at]! });
    return out.reverse();
  }
  if (call.kind === "find") {
    // The folds found again by their elements, as the lines they start on now.
    const out: number[] = [];
    for (const key of call.keys) {
      const node = nodeAtPath(o, key);
      if (node <= 0 || node >= o.n) continue;
      const l = o.line[node]!;
      const f = k.folds.byLine[l] ?? -1;
      if (f !== -1 && k.foldRows[f] === node) out.push(l);
    }
    return out;
  }
  return null;
}

/** A JSON document's calls (section 25): folds, the way down, the picked value, values and a layout; jq is J2's. */
function answerJson(held: DocSessionState, call: DocCall): unknown {
  const k = held.k;
  const o = k.outline as JsonOutline;
  if (call.kind === "at") {
    const id = jsonAtPlace(o, k.byLine, call.line, call.column);
    if (id <= 0) return { crumbs: [], picked: null };
    return { crumbs: jsonCrumbs(o, id), picked: jsonPicked(o, id) };
  }
  if (call.kind === "keys") {
    // A fold's name across versions of the file: its jq path.
    return call.lines.map((line) => {
      const f = k.folds.byLine[line] ?? -1;
      return f === -1 ? null : jsonPathOf(o, k.foldRows[f]!);
    });
  }
  if (call.kind === "find") {
    const out: number[] = [];
    for (const key of call.keys) {
      const steps = stepsOf(key);
      const id = steps === null ? -1 : jsonAt(o, steps);
      if (id <= 0) continue;
      const l = o.line[id]!;
      const f = k.folds.byLine[l] ?? -1;
      if (f !== -1 && k.foldRows[f] === id) out.push(l);
    }
    return out;
  }
  if (call.kind === "values") {
    const src = k.origin ?? k;
    const out: Record<number, ValueAt[]> = {};
    for (const line of call.lines) out[line] = jsonValuesOn(o, k.byLine, line, call.all, (at) => byteAt(src, at), src.outline as JsonOutline, call.column);
    return out;
  }
  if (call.kind === "parts") {
    const src = k.origin ?? k;
    const out: Record<number, PartAt[]> = {};
    for (const line of call.lines) out[line] = jsonPartsOn(o, k.byLine, line, (at) => byteAt(src, at), src.outline as JsonOutline, call.column);
    return out;
  }
  if (call.kind === "partSpans") {
    const src = k.origin ?? k;
    const out: Record<number, PartSpan[]> = {};
    for (const line of call.lines) out[line] = jsonPartSpansOn(o, k.byLine, line, (at) => byteAt(src, at), src.outline as JsonOutline);
    return out;
  }
  if (call.kind === "range") return rangeBytes(k, call.from, call.to);
  if (call.kind === "jsonRows") {
    // The paths a picking filter answered, as rows in the document's order of answering; past one not found, none.
    const ids: number[] = [];
    for (const path of call.paths) {
      const id = jsonAt(o, path);
      if (id > 0) ids.push(id);
    }
    held.last = ids;
    const lines = new Uint32Array([...new Set(ids.map((id) => o.line[id]!))].sort((a, b) => a - b));
    return { rows: ids.slice(0, RESULTS_AT_ONCE).map((id) => jsonRow(o, id)), lines };
  }
  if (call.kind === "results") return held.last.slice(call.from, call.from + call.count).map((id) => jsonRow(o, id));
  if (call.kind === "copy") {
    if (call.what === "lines") return [...new Set(held.last.map((id) => o.line[id]!))].join("\n");
    if (call.what === "values") return held.last.map((id) => jsonValue(o, id).replace(/\s+/g, " ").trim()).join("\n");
    return held.last.map((id) => o.text.slice(o.start[id], o.end[id])).join("\n");
  }
  if (call.kind === "examples") return jsonExamples(o);
  if (call.kind === "like") {
    const id = jsonAtPlace(o, k.byLine, call.line, call.column);
    return id <= 0 ? null : jsonPathOf(o, id);
  }
  if (call.kind === "layout") {
    const laid = layOutJson(o);
    const next = keep(laid, "json");
    if (next !== k) next.origin = k.origin ?? k;
    held.k = next;
    held.last = [];
    return { text: laid, opened: opened(next) };
  }
  return null;
}

/** One result as the rail draws it. */
export function resultRow(o: XmlOutline, id: number): ResultRow {
  const d = describe(o, id);
  const value = d.value === null ? null : d.value.replace(/\s+/g, " ").trim();
  return { node: id, line: lineOfNode(o, id), name: d.name, value: value === null ? null : value.length > VALUE_CUT ? `${value.slice(0, VALUE_CUT - 1)}…` : value, kids: d.kids };
}

/** Answers a query on a document, under its budget: what the page is handed, and every node it found. */
export function query(o: XmlOutline, source: string): { answer: QueryAnswer; ids: number[] } {
  const t0 = performance.now();
  let answer: Answer;
  try {
    answer = run(o, compile(source), { budget: Math.max(LOOKS_AT_LEAST, LOOKS_A_ROW * (o.n + o.attrs)), deadline: t0 + QUERY_MS, prefixes: prefixesOf(o).map });
  } catch (cause) {
    if (!(cause instanceof XPathError)) throw cause;
    if (cause.budget) return { answer: { state: "stopped", message: cause.message, ms: performance.now() - t0 }, ids: [] };
    return { answer: { state: "error", message: cause.message, at: cause.at }, ids: [] };
  }
  const ms = performance.now() - t0;
  if (answer.type !== "nodes") return { answer: { state: "value", type: answer.type, text: answer.text, ms }, ids: [] };
  const seen = new Set<number>();
  for (const id of answer.ids) if (id !== 0) seen.add(lineOfNode(o, id));
  const lines = Uint32Array.from(seen).sort();
  return { answer: { state: "nodes", count: answer.ids.length, rows: answer.ids.slice(0, RESULTS_AT_ONCE).map((id) => resultRow(o, id)), lines, ms }, ids: answer.ids };
}

/** What *Copy ▾* copies: each node as the file writes it, the values one a line, or the lines' numbers. */
export function copyOf(o: XmlOutline, ids: number[], what: CopyWhat): string {
  if (what === "lines") return [...new Set(ids.map((id) => lineOfNode(o, id)))].join("\n");
  if (what === "values") return ids.map((id) => stringOf(o, id).replace(/\s+/g, " ").trim()).join("\n");
  return ids
    .map((id) => {
      if (id >= o.n) return `${nameOf(o, id)}="${o.text.slice(o.aStart[id - o.n], o.aEnd[id - o.n])}"`;
      return o.text.slice(o.start[id], o.end[id]);
    })
    .join("\n");
}

/** Queries to press, made from the document's own names: its most repeated element, an attribute it uses. */
export function examplesOf(o: XmlOutline): string[] {
  const count = new Map<number, number>();
  const holds = new Map<number, number>();
  for (let i = 1; i < o.n; i += 1) {
    if (o.type[i] !== EL || i === o.root) continue;
    count.set(o.name[i]!, (count.get(o.name[i]!) ?? 0) + 1);
    if (o.kids[i]! > 2) holds.set(o.name[i]!, 1);
  }
  const top = [...count].sort((a, b) => b[1] - a[1]).map(([id]) => id);
  const rep = top.find((id) => holds.has(id) && count.get(id)! > 1) ?? top[0];
  const out: string[] = [];
  if (rep === undefined) return out;
  const name = o.names[rep]!;
  out.push(`//${name}`, `count(//${name})`);
  let attr: string | null = null;
  for (let a = 0; a < o.attrs && attr === null; a += 1) {
    const n = o.names[o.aName[a]!]!;
    if (!n.startsWith("xmlns") && !n.includes(":")) attr = n;
  }
  if (attr !== null) out.push(`//*[@${attr}]`);
  // A leaf under the repeated element, asked of each.
  for (let i = 1; i < o.n; i += 1) {
    if (o.type[i] === EL && o.name[i] === rep) {
      for (let c = o.first[i]!; c !== -1; c = o.next[c]!)
        if (o.type[c] === EL && o.kids[c] === 0) {
          out.push(`//${name}/${nameOf(o, c)}`);
          break;
        }
      break;
    }
  }
  out.push("//*[not(*)][contains(., 'https://')]");
  return out;
}

const CHUNK = 4096;

/** The UTF-8 length of `s` from `from` to `to`. */
function utf8(s: string, from: number, to: number): number {
  let n = 0;
  for (let i = from; i < to; i += 1) {
    const c = s.charCodeAt(i);
    if (c < 0x80) n += 1;
    else if (c < 0x800) n += 2;
    else if (c >= 0xd800 && c <= 0xdbff) {
      n += 4;
      i += 1;
    } else n += 3;
  }
  return n;
}

/** Character `at`'s place in the file's UTF-8 bytes, counted from after a byte-order mark. */
export function byteAt(k: Kept, at: number): number {
  const text = k.outline.text;
  if (k.bytesAt === undefined) {
    const marks = new Uint32Array(Math.floor(text.length / CHUNK) + 1);
    for (let c = 1; c < marks.length; c += 1) marks[c] = marks[c - 1]! + utf8(text, (c - 1) * CHUNK, c * CHUNK);
    k.bytesAt = marks;
  }
  const bom = text.charCodeAt(0) === 0xfeff ? 1 : 0;
  if (at <= bom) return 0;
  const chunk = Math.floor(at / CHUNK);
  return k.bytesAt[chunk]! + utf8(text, chunk * CHUNK, at) - bom * 3;
}

const MIME_ATTR = /^(?:[\w.-]+:)?(?:contentType|content-type|mimeType|mime-type|mediaType|mime)$/i;
const FILE_NAME = /^(?:[\w.-]+:)?(?:FILE_NAME|fileName|filename|file-name)$/;
/** A value at least this long gets a chip: an attribute's, and a leaf's text (section 17's counted cases). */
const ATTR_AT_LEAST = 20;
const TEXT_AT_LEAST = 8;
const HEAD = 4096;

/** The values of one element `el`: its long attributes and its text where it holds no element. With `all`, any. */
function valuesOfElement(k: Kept, el: number, all: boolean): ValueAt[] {
  const o = k.outline as XmlOutline;
  const out: ValueAt[] = [];
  const said: { mime?: string; base64?: boolean } = {};
  let fileName: string | null = null;
  for (let a = o.a0[el]!, e = a + o.an[el]!; a < e; a += 1) {
    const n = o.names[o.aName[a]!]!;
    const v = stringOf(o, o.n + a).trim();
    if (MIME_ATTR.test(n) && /^[\w.+-]+\/[\w.+-]+/.test(v)) said.mime = v;
    if (/^(?:[\w.-]+:)?encoding$/i.test(n) && /^base64$/i.test(v)) said.base64 = true;
    if (FILE_NAME.test(n)) fileName = v;
  }
  // A sibling that says what the value is, or what it is called.
  const up = o.parent[el]!;
  for (let c = up > 0 ? o.first[up]! : -1; c !== -1; c = o.next[c]!) {
    if (c === el || o.type[c] !== EL || o.kids[c]! > 0) continue;
    const local = o.names[o.local[c]!]!;
    const v = stringOf(o, c).trim();
    if (/^(?:MIME_TYPE|mimeType|contentType|mediaType)$/.test(local) && said.mime === undefined && /^[\w.+-]+\/[\w.+-]+$/.test(v)) said.mime = v;
    if (FILE_NAME.test(local) && v !== "") fileName = v;
  }
  const field = namePathOf(o, el);
  // In a layout, a value's place is the file's: the same row of the file as written.
  const src = k.origin ?? k;
  const so = src.outline as XmlOutline;
  const place = (from: number, to: number, read: ValueAt["read"], node: number, name: string, f: string, raw: string, what: typeof said) => {
    // Cut before a reference the 4 KB would split: half a `&#13;` is no base64.
    const head = decode(raw.length > HEAD ? raw.slice(0, HEAD).replace(/&[^;]{0,11}$/, "") : raw);
    // With its references read: a writer may end each line of base64 in `&#13;`. Only where it may be base64, as the
    // count is for nothing else and megabytes of escaped XML hold a reference every few characters.
    const { bare, pad } = counted(what.base64 === true || readsAsBase64(head) ? decode(raw) : raw);
    out.push({ line: o.line[el]!, node, name, field: f, from: byteAt(src, from), to: byteAt(src, to), read, head, length: raw.length, bare, pad, said: what, fileName });
  };
  for (let a = o.a0[el]!, e = a + o.an[el]!; a < e; a += 1) {
    const n = o.names[o.aName[a]!]!;
    if (n === "xmlns" || n.startsWith("xmlns:")) continue;
    const from = so.aStart[a]!;
    const to = so.aEnd[a]!;
    if (!all && to - from < ATTR_AT_LEAST) continue;
    place(from, to, "xml_attribute", o.n + a, `@${n}`, `${field}/@${n}`, so.text.slice(from, to), {});
  }
  if (o.kids[el] === 0 && so.close[el]! > so.open[el]!) {
    const from = so.open[el]!;
    const to = so.close[el]!;
    if (all || to - from >= TEXT_AT_LEAST) place(from, to, "xml_text", el, nameOf(o, el), field, so.text.slice(from, to).replace(/<!\[CDATA\[|\]\]>/g, ""), said);
  }
  // With `all`, the text first: Space looks at what the line holds.
  if (all) out.sort((a, b) => (a.read === b.read ? 0 : a.read === "xml_text" ? -1 : 1));
  return out;
}

/** The values on a line: every element that starts on it (or the one at `column`), else the enclosing one with `all`. */
export function valuesOn(k: Kept, line: number, all: boolean, column?: number): ValueAt[] {
  const o = k.outline as XmlOutline;
  if (column !== undefined) {
    const el = nodeAt(o, k.byLine, line, column);
    return el <= 0 ? [] : valuesOfElement(k, el, all);
  }
  const first = k.byLine[line] ?? -1;
  if (first > 0) {
    const out: ValueAt[] = [];
    for (let i = first; i < o.n && o.line[i]! === line; i += 1) {
      if (o.type[i] === EL) out.push(...valuesOfElement(k, i, all));
    }
    return out;
  }
  if (!all) return [];
  const el = nodeOnLine(o, k.byLine, line);
  return el <= 0 ? [] : valuesOfElement(k, el, all);
}

/** The parts *Open with ›* opens for one XML element (#2983). */
function partsOfElement(k: Kept, el: number): PartAt[] {
  const o = k.outline as XmlOutline;
  const src = k.origin ?? k;
  const so = src.outline as XmlOutline;
  const name = nameOf(o, el);
  const field = namePathOf(o, el);
  const elLine = o.line[el]!;
  const out: PartAt[] = [];
  const part = (what: string, from: number, to: number, read: PartAt["read"], f: string) =>
    out.push({ what, line: elLine, from: byteAt(src, from), to: byteAt(src, to), read, name: what, field: f, length: to - from, fileName: null });
  if (o.kids[el]! > 0) part(name, so.start[el]!, so.end[el]!, "bytes", field);
  else if (so.close[el]! > so.open[el]!) part(name, so.open[el]!, so.close[el]!, "xml_text", field);
  for (let a = o.a0[el]!, e = a + o.an[el]!; a < e; a += 1) {
    const n = o.names[o.aName[a]!]!;
    if (n === "xmlns" || n.startsWith("xmlns:")) continue;
    part(`@${n}`, so.aStart[a]!, so.aEnd[a]!, "xml_attribute", `${field}/@${n}`);
  }
  return out;
}

/**
 * The parts *Open with ›* opens on a line of an XML document (#2983, #3021): the element at `column` (or `nodeOnLine`),
 * whole with its markup where it holds elements (so XPath runs on it alone), else its text where it has some; then each
 * of its attributes but a namespace declaration, short ones too: knobas can't know which a pipeline fits. In a layout,
 * the places are the file's as written.
 */
export function partsOn(k: Kept, line: number, column?: number): PartAt[] {
  const o = k.outline as XmlOutline;
  const el = nodeAt(o, k.byLine, line, column);
  if (el <= 0) return [];
  return partsOfElement(k, el);
}

/** Clickable spans of parts on an XML line, outermost-to-innermost so right-click picks synchronously (#3021). */
export function partSpansOn(k: Kept, line: number): PartSpan[] {
  const o = k.outline as XmlOutline;
  const bounds = lineBounds(o, line);
  if (bounds === null) return [];
  const [ls, le] = bounds;
  const len = le - ls;
  const els: number[] = [];
  const anc: number[] = [];
  for (let at = lastStartingAt(o, ls); at > 0; at = o.parent[at]!) {
    if (o.type[at] !== EL || o.start[at]! >= ls || o.end[at]! <= ls) continue;
    anc.push(at);
    if (o.end[at]! >= le) break;
  }
  for (let i = anc.length - 1; i >= 0; i -= 1) els.push(anc[i]!);
  const first = k.byLine[line] ?? -1;
  if (first > 0) {
    for (let i = first; i < o.n && o.line[i]! === line; i += 1) if (o.type[i] === EL) els.push(i);
  }
  return els.map((el) => ({
    from: Math.max(0, o.start[el]! - ls),
    to: o.end[el]! > le ? len + 1 : Math.min(len, o.end[el]! - ls),
    parts: partsOfElement(k, el),
  }));
}

/** Maps a character offset in a laid-out XML outline back to its offset in the file as written (`so`). */
function mapXmlPos(o: XmlOutline, so: XmlOutline, pos: number, side: "start" | "end"): number {
  const probe = side === "end" ? Math.max(0, pos - 1) : pos;
  for (let at = lastStartingAt(o, probe); at > 0; at = o.parent[at]!) {
    if (at >= so.n || probe >= o.end[at]!) continue;
    if (o.type[at] === TEXT) {
      if (o.end[at]! - o.start[at]! === so.end[at]! - so.start[at]!) return so.start[at]! + (pos - o.start[at]!);
      const lead = so.text.slice(so.start[at], so.end[at]).search(/\S/);
      return so.start[at]! + Math.max(0, lead) + (pos - o.start[at]!);
    }
    if (o.type[at] !== EL) return so.start[at]! + (pos - o.start[at]!);
    if (probe < o.open[at]!) return so.start[at]! + (pos - o.start[at]!);
    if (probe >= o.close[at]!) return so.close[at]! + (pos - o.close[at]!);
    if (o.kids[at] === 0) return so.open[at]! + (pos - o.open[at]!);
    if (side === "start") {
      for (let c = o.first[at]!; c !== -1; c = o.next[c]!) if (o.start[c]! > probe) return so.start[c]!;
      return so.close[at]!;
    }
    let prev = -1;
    for (let c = o.first[at]!; c !== -1; c = o.next[c]!) {
      if (o.end[c]! <= probe) prev = c;
      else break;
    }
    return prev !== -1 ? so.end[prev]! : so.open[at]!;
  }
  if (o.root <= 0) return Math.min(so.text.length, pos);
  return probe < o.start[o.root]! ? (side === "start" ? so.start[o.root]! : 0) : so.end[o.root]!;
}

/** Maps a character selection `[from, to)` in `k` (as written or laid out) to the file's UTF-8 bytes after a BOM. */
export function rangeBytes(k: Kept, from: number, to: number): RangeBytes | null {
  const shown = k.outline.text;
  const a = Math.max(0, Math.min(shown.length, from));
  const b = Math.max(a, Math.min(shown.length, to));
  if (b <= a) return null;
  const src = k.origin ?? k;
  let origFrom = a;
  let origTo = b;
  if (k.origin !== undefined) {
    if (k.outline.kind === "xml") {
      const o = k.outline;
      const so = src.outline as XmlOutline;
      origFrom = mapXmlPos(o, so, a, "start");
      origTo = mapXmlPos(o, so, b, "end");
    } else {
      const o = k.outline;
      const so = src.outline as JsonOutline;
      origFrom = mapJsonPos(o, so, a, "start");
      origTo = mapJsonPos(o, so, b, "end");
    }
  }
  if (origTo <= origFrom) return null;
  return { from: byteAt(src, origFrom), to: byteAt(src, origTo), length: origTo - origFrom, line: lineAtOffset(src.outline.starts, origFrom) };
}
