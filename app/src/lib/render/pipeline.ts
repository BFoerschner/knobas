/**
 * File pipelines in the viewer (#2264, spec #2234 step 5): the steps a person adds between a file's bytes and its
 * renderer, edited inline in the file viewer (`tf/render/TfPipeline.svelte`) and run in the backend
 * (`entityFilePiped`, `knobas_app::file_pipeline`). This module is the pure half: the *Add step* menu, a step's
 * name, moving a step, and what a run's answer draws as.
 */
import type { CommandStep, KeptField, NamedPipelineDraft } from "../ipc/app";
import type { Charset, PipeFormat, PipeRun, PipeStep } from "../ipc/entity";
import { sniffBytes, type Sniffed } from "./value-guess";

/** The decompress step's choices, by the name the step goes by. */
export const DECOMPRESSORS: readonly { step: "gunzip" | "unzstd" | "bunzip2" | "unxz"; label: string; ext: readonly string[] }[] = [
  { step: "gunzip", label: "gzip", ext: ["gz", "gzip", "tgz"] },
  { step: "unzstd", label: "zstd", ext: ["zst", "zstd"] },
  { step: "bunzip2", label: "bzip2", ext: ["bz2", "bz"] },
  { step: "unxz", label: "xz", ext: ["xz"] },
];

export const FORMATS: readonly { format: PipeFormat; label: string }[] = [
  { format: "json", label: "JSON" },
  { format: "yaml", label: "YAML" },
  { format: "toml", label: "TOML" },
];

function extension(path: string): string {
  const base = path.slice(path.lastIndexOf("/") + 1);
  const dot = base.lastIndexOf(".");
  return dot <= 0 ? "" : base.slice(dot + 1).toLowerCase();
}

function formatOf(path: string): PipeFormat | null {
  const ext = extension(path);
  if (ext === "json") return "json";
  if (ext === "yaml" || ext === "yml") return "yaml";
  if (ext === "toml") return "toml";
  return null;
}

/** The name a file goes by after the unwrap steps in `steps`: their extensions taken off, as the backend names it. */
export function nameAfter(path: string, steps: readonly PipeStep[]): string {
  let name = path;
  for (const step of steps) {
    const ext = extension(name);
    const strip = () => name.slice(0, name.length - ext.length - 1);
    const unwraps = DECOMPRESSORS.find((d) => d.step === step.step)?.ext ?? (step.step === "base64_decode" ? ["b64", "base64"] : []);
    if (unwraps.includes(ext)) name = ext === "tgz" ? `${strip()}.tar` : strip();
  }
  return name;
}

/** One row of the *Add step* menu: what it says, what it reads and writes, and the step it adds to a file of `name`. */
export interface StepChoice {
  id: string;
  label: string;
  io: string;
  make: (name: string) => PipeStep;
}

export const STEP_CHOICES: readonly StepChoice[] = [
  { id: "base64_decode", label: "base64 decode", io: "text → bytes", make: () => ({ step: "base64_decode" }) },
  { id: "decompress", label: "gzip · zstd · bzip2 · xz decompress", io: "bytes → bytes", make: (name) => ({ step: decompressorFor(name) }) },
  { id: "jq", label: "jq", io: "JSON → JSON", make: () => ({ step: "jq", filter: "." }) },
  // XPath 1.0 (#2901): `/` hands on the whole document until an expression is typed, as jq's `.` does.
  { id: "xpath", label: "XPath", io: "XML → XML or text", make: () => ({ step: "xpath", expression: "/" }) },
  { id: "pretty", label: "Pretty-print JSON · YAML · TOML", io: "text → text", make: (name) => ({ step: "pretty", format: formatOf(name) ?? "json" }) },
  {
    id: "convert",
    label: "Convert JSON ⇄ YAML ⇄ TOML",
    io: "text → text",
    make: (name) => {
      const from = formatOf(name) ?? "json";
      return { step: "convert", from, to: from === "json" ? "yaml" : "json" };
    },
  },
  { id: "hex_decode", label: "hex decode", io: "text → bytes", make: () => ({ step: "hex_decode" }) },
  { id: "inflate", label: "inflate (zlib, deflate)", io: "bytes → bytes", make: () => ({ step: "inflate" }) },
  { id: "url_decode", label: "URL decode", io: "text → text", make: () => ({ step: "url_decode" }) },
  { id: "unescape", label: "Unescape XML or HTML", io: "text → text", make: () => ({ step: "unescape" }) },
  { id: "json_string", label: "JSON string", io: "text → text", make: () => ({ step: "json_string" }) },
  { id: "jwt", label: "Read as a JWT", io: "text → JSON", make: () => ({ step: "jwt" }) },
  { id: "charset", label: "Read as a character set", io: "bytes → text", make: () => ({ step: "charset", charset: "windows1252" }) },
  { id: "base64_encode", label: "base64 encode", io: "bytes → text", make: () => ({ step: "base64_encode" }) },
  { id: "hex_dump", label: "Hex dump", io: "bytes → text", make: () => ({ step: "hex_dump" }) },
];

/** The character sets *Read as* reads, by the name it goes by. */
export const CHARSETS: readonly { charset: Charset; label: string }[] = [
  { charset: "windows1252", label: "Windows-1252" },
  { charset: "iso_8859_15", label: "ISO-8859-15" },
  { charset: "utf16le", label: "UTF-16 LE" },
  { charset: "utf16be", label: "UTF-16 BE" },
];

/** The decompressor a file's extension names; gzip when it names none. */
export function decompressorFor(name: string): (typeof DECOMPRESSORS)[number]["step"] {
  const ext = extension(name);
  return DECOMPRESSORS.find((d) => d.ext.includes(ext))?.step ?? "gunzip";
}

const LABEL: Record<PipeFormat, string> = { json: "JSON", yaml: "YAML", toml: "TOML" };

/** What the bar and a failure call a step: the backend's `PipeStep::name`; a command step by its saved name (#2265). */
export function stepName(step: PipeStep, commands: readonly CommandStep[] = []): string {
  switch (step.step) {
    case "command":
      return commands.find((c) => c.id === step.id)?.name ?? step.id;
    case "base64_decode":
      return "base64 decode";
    case "base64_encode":
      return "base64 encode";
    case "gunzip":
      return "gunzip";
    case "unzstd":
      return "zstd decompress";
    case "bunzip2":
      return "bzip2 decompress";
    case "unxz":
      return "xz decompress";
    case "jq":
      return "jq";
    case "xpath":
      return "XPath";
    case "pretty":
      return `pretty-print ${LABEL[step.format]}`;
    case "convert":
      return `${LABEL[step.from]} to ${LABEL[step.to]}`;
    case "hex_dump":
      return "hex dump";
    case "take":
      return "take the value";
    case "hex_decode":
      return "hex decode";
    case "inflate":
      return "inflate";
    case "url_decode":
      return "URL decode";
    case "unescape":
      return "unescape XML or HTML";
    case "json_string":
      return "JSON string";
    case "jwt":
      return "JWT";
    case "charset":
      return `read as ${CHARSETS.find((c) => c.charset === step.charset)?.label ?? step.charset}`;
  }
}

/** `steps` with the step at `from` moved to `to`; out of range, unchanged. */
export function moveStep(steps: readonly PipeStep[], from: number, to: number): PipeStep[] {
  const moved = [...steps];
  if (from < 0 || from >= moved.length || to < 0 || to >= moved.length || from === to) return moved;
  const [step] = moved.splice(from, 1);
  moved.splice(to, 0, step!);
  return moved;
}

/** `steps` with the one at `index` replaced. */
export function withStep(steps: readonly PipeStep[], index: number, step: PipeStep): PipeStep[] {
  return steps.map((old, i) => (i === index ? step : old));
}

type Done = Extract<PipeRun, { outcome: "done" }>;

/** What a run's bytes are known as by how they start, where a renderer reads them so (#2901). */
const NAMED_BY_HEAD = new Set<Sniffed["kind"]>(["pdf", "image", "zip", "gzip", "zstd"]);

/** Base64's bytes. */
function decoded(base64: string): Uint8Array {
  const raw = atob(base64);
  const bytes = new Uint8Array(raw.length);
  for (let i = 0; i < raw.length; i += 1) bytes[i] = raw.charCodeAt(i);
  return bytes;
}

/** The bytes a finished run gave: its text's, or its base64's. */
export function pipedBytes(run: Done): Uint8Array {
  return run.output.kind === "text" ? new TextEncoder().encode(run.output.text) : decoded(run.output.base64);
}

/** A finished run's first 16 bytes, without decoding the rest. */
function headOf(run: Done): Uint8Array {
  const head = run.output.kind === "text" ? new TextEncoder().encode(run.output.text.slice(0, 16)) : decoded(run.output.base64.slice(0, 24));
  return head.subarray(0, 16);
}

/**
 * The name a finished run goes by: the backend's, and where that has no ending, the ending its first bytes show
 * (#2901): a PDF an XPath step and base64 decode took out of a message is `invoiceOut.pdf`, and opens as a PDF.
 */
function pipedName(run: Done): string {
  if (extension(run.name) !== "") return run.name;
  const sniffed = sniffBytes(headOf(run));
  return sniffed !== null && NAMED_BY_HEAD.has(sniffed.kind) && sniffed.mime !== "image/svg+xml" ? `${run.name}.${sniffed.ext}` : run.name;
}

/** What a finished run draws as: a file of its name, its text, or its bytes' size when they are not text. */
export function pipedFile(run: Done): { path: string; text: string; binary: boolean; size: number } {
  const path = pipedName(run);
  return run.output.kind === "text"
    ? { path, text: run.output.text, binary: false, size: new TextEncoder().encode(run.output.text).length }
    : { path, text: "", binary: true, size: run.output.size };
}

/** A size as the failure's *Its input* line says it. */
export function sized(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

/** Where a failed step's input came from: the file, or the step before it. */
export function inputOf(steps: readonly PipeStep[], index: number, commands: readonly CommandStep[] = []): string {
  if (index === 0) return "the file's bytes";
  const before = steps[index - 1];
  return before === undefined ? "the step before" : `the output of step ${index} (${stepName(before, commands)})`;
}

/**
 * The pattern *Save as default* offers for a pipeline on `path` (#2265): its last two extensions, lowercase
 * (`events.json.gz` → `*.json.gz`, so a `.gz` that is not JSON is not taken), or one, or the bare name.
 */
export function pipelinePattern(path: string): string {
  const name = path.slice(path.lastIndexOf("/") + 1);
  const parts = name.split(".");
  if (parts.length < 2 || parts[0] === "") return name;
  return `*.${parts.slice(-Math.min(2, parts.length - 1)).join(".").toLowerCase()}`;
}

/**
 * The named pipelines with `steps` saved as `name` (#2265): the one already called that (any case) changed in
 * place, keeping its id, so every pattern that names it follows; else one more, new. `end` is the renderer the steps
 * end in (#2983), saved with them: `null` or empty for none (drawn as the bytes say); left out, the one saved keeps
 * its own.
 */
export function savedAs(
  list: readonly { id: string; name: string; steps: PipeStep[]; fields?: KeptField[]; end?: string }[],
  name: string,
  steps: readonly PipeStep[],
  end?: string | null,
): NamedPipelineDraft[] {
  const key = name.trim().toLowerCase();
  // Every pipeline's kept fields and renderer go with it: a save of one must not lose another's (the XML view, section 18).
  const drafts: NamedPipelineDraft[] = list.map(draftOf);
  const at = drafts.findIndex((p) => p.name.toLowerCase() === key);
  const ends = end === undefined || end === null || end === "" ? {} : { end };
  if (at === -1) return [...drafts, { id: null, name: name.trim(), steps: [...steps], ...ends }];
  if (end === undefined) return drafts.map((p, i) => (i === at ? { ...p, steps: [...steps] } : p));
  // Saved as the bytes say, the renderer it held goes: what is saved is what the reader saw (#2983).
  return drafts.map((p, i) => (i === at ? { ...withoutEnd(p), steps: [...steps], ...ends } : p));
}

/** A draft with no renderer: its output drawn as the bytes say. */
function withoutEnd(p: NamedPipelineDraft): NamedPipelineDraft {
  const { end: _end, ...rest } = p;
  return rest;
}

/** A stored pipeline as a draft that keeps all it holds: its id, kept fields and renderer. */
export function draftOf(p: { id: string; name: string; steps: PipeStep[]; fields?: KeptField[]; end?: string }): NamedPipelineDraft {
  return { id: p.id, name: p.name, steps: p.steps, ...(p.fields === undefined ? {} : { fields: p.fields }), ...(p.end === undefined ? {} : { end: p.end }) };
}

/**
 * What else a named pipeline is for (#2983), so a change to it is said first: the patterns whose default names it and
 * the fields it is kept for, in words (`*.json.gz`, `MIME_DATA in *.xml`).
 */
export function usesOf(
  pipeline: { id: string; fields?: KeptField[] },
  defaults: readonly { pattern: string; pipeline: string | null }[],
): string[] {
  const patterns = defaults.filter((d) => d.pipeline === pipeline.id).map((d) => d.pattern);
  const fields = (pipeline.fields ?? []).map((f) => `${f.field} in ${f.files}`);
  return [...new Set([...patterns, ...fields])];
}

/** A free name beside `name` among `list`'s: `name` itself, else `name 2`, `name 3`. */
export function freeName(list: readonly { name: string }[], name: string): string {
  const taken = new Set(list.map((p) => p.name.toLowerCase()));
  const base = name.trim();
  if (!taken.has(base.toLowerCase())) return base;
  for (let n = 2; ; n += 1) if (!taken.has(`${base} ${n}`.toLowerCase())) return `${base} ${n}`;
}

/** A step the viewer offers (never applies) for bytes that look wrapped or not UTF-8, and what they look like. */
export interface Suggestion {
  step: PipeStep;
  kind: "gzip-compressed" | "zstd-compressed" | "base64" | "windows-1252";
}

/** At least this many base64 characters before text is taken for base64. */
const BASE64_AT_LEAST = 16;

/** Whether `bytes` are binary: a NUL byte anywhere, as the backend tells a binary file (`file_text::is_binary`). */
export const isBinary = (bytes: Uint8Array): boolean => bytes.includes(0);

/**
 * What a file looks wrapped in (#2265): gzip or zstd by their magic bytes (`bytes`, a binary file's head, `null`
 * when not read), or base64 for text that is nothing else: lines of the base64 alphabet only, padded to a multiple
 * of four, mixing upper case, lower case and digits (hex and plain words don't).
 *
 * Text whose bytes UTF-8 does not read is offered Windows-1252 (#2841): `bytes` are then the text file's whole bytes,
 * read where its text shows U+FFFD. `binary` means a NUL byte was seen, as the backend tells a binary file, so a binary
 * file is never offered a character set.
 */
export function suggestion(file: { binary: boolean; text: string }, bytes: Uint8Array | null): Suggestion | null {
  if (file.binary) {
    if (bytes === null) return null;
    if (bytes[0] === 0x1f && bytes[1] === 0x8b) return { step: { step: "gunzip" }, kind: "gzip-compressed" };
    if (bytes[0] === 0x28 && bytes[1] === 0xb5 && bytes[2] === 0x2f && bytes[3] === 0xfd) return { step: { step: "unzstd" }, kind: "zstd-compressed" };
    return null;
  }
  if (bytes !== null && readsAsWindows1252(bytes)) return { step: { step: "charset", charset: "windows1252" }, kind: "windows-1252" };
  const joined = file.text.trim().replace(/\r?\n/g, "");
  if (joined.length < BASE64_AT_LEAST || joined.length % 4 !== 0) return null;
  if (!/^[A-Za-z0-9+/]+={0,2}$/.test(joined)) return null;
  if (!/[A-Z]/.test(joined) || !/[a-z]/.test(joined) || !/[0-9+/]/.test(joined)) return null;
  return { step: { step: "base64_decode" }, kind: "base64" };
}

/** What the viewer knows by its first bytes and draws or unwraps as such: never offered a character set. */
const KNOWN_BY_HEAD = new Set<Sniffed["kind"]>(["pdf", "zip", "gzip", "zstd"]);

/**
 * Whether `bytes` are a format the viewer knows by its first bytes (#2841): an image but SVG, a PDF, a zip, gzip, zstd.
 * Such bytes are no text: never offered a character set, and a loose-file field never edits them (#2883).
 */
export function knownByHead(bytes: Uint8Array): boolean {
  const head = sniffBytes(bytes.subarray(0, 16));
  return head !== null && (KNOWN_BY_HEAD.has(head.kind) || (head.kind === "image" && head.mime !== "image/svg+xml"));
}

/**
 * Whether bytes are text in a single-byte character set (#2841): not valid UTF-8, no NUL byte anywhere, and not a
 * format the viewer knows by its first bytes (an image, a PDF, a zip, gzip, zstd). An SVG is text and is offered.
 */
function readsAsWindows1252(bytes: Uint8Array): boolean {
  if (isBinary(bytes) || knownByHead(bytes)) return false;
  try {
    new TextDecoder("utf-8", { fatal: true }).decode(bytes);
    return false;
  } catch {
    return true;
  }
}
