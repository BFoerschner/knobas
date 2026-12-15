/**
 * A form's **loose-file field** (spec #2879, #2883; ADR-0069 *Edited and sent back*), with no drawing: what its byte read
 * came to, whether it can be edited and why not in the Code page's words, its bytes decoded in the character set the
 * reader picked, and an edit written back in that set or the character it can't hold named with its line.
 *
 * - **Read on the form's open** through slice 3's byte read (`host.loose.bytes`), which the backend keeps for the session
 *   where the file never changes. The bytes are held by the form alone, never in the view.
 * - **Not editable** where the bytes hold a NUL byte or are a format the viewer knows by its first bytes (the rule of the
 *   viewer's character set offer, `knownByHead`), or where the read answered *too large* or *no longer there*. A file
 *   answered from what the source kept is editable, under the viewer's line saying so.
 * - **UTF-8** by default. Where the bytes aren't valid UTF-8, *Read as Windows-1252* is offered, never applied by itself.
 */
import type { LooseGot } from "../../ipc/sources";
import { isBinary, knownByHead } from "../../render/pipeline";

/** The character sets a loose file is edited in. */
export type Charset = "utf-8" | "windows-1252";

/** What the byte read of a loose-file field came to, as the form holds it. */
export type LooseHeld =
  | { kind: "reading" }
  /** Read whole: from the server, or from what the source kept (`kept`, when). `utf8` where its bytes are valid UTF-8. */
  | { kind: "read"; bytes: Uint8Array; kept: string | null; utf8: boolean }
  /** Read whole, and no text: a NUL byte, or a format known by its first bytes (gzip, an image). */
  | { kind: "binary"; bytes: Uint8Array }
  | { kind: "large"; size: number | null; cap: number | null }
  | { kind: "gone" }
  /** The read failed: why, in the error's words. */
  | { kind: "refused"; why: string };

/** What the byte read answered, as the field holds it. */
export function heldOf({ read, bytes }: LooseGot): LooseHeld {
  if (read.outcome === "too_large") return { kind: "large", size: read.size, cap: read.cap };
  if (read.outcome === "gone") return { kind: "gone" };
  if (isBinary(bytes) || knownByHead(bytes)) return { kind: "binary", bytes };
  return { kind: "read", bytes, kept: read.outcome === "kept" ? read.at : null, utf8: validUtf8(bytes) };
}

function validUtf8(bytes: Uint8Array): boolean {
  try {
    new TextDecoder("utf-8", { fatal: true }).decode(bytes);
    return true;
  } catch {
    return false;
  }
}

/**
 * Why the field can't be edited, in the Code page's words (`TfRepoFiles`' `notEditable`: *…, so it is not edited
 * here*), a file no longer there too; `null` while it can be, or is still being read. `name` is what the field calls
 * the file, its path, which a failed read names.
 */
export function notEditable(held: LooseHeld, name: string): string | null {
  switch (held.kind) {
    case "binary":
      return "A binary file is not edited here";
    case "large":
      return "The file is longer than knobas shows, so it is not edited here";
    case "gone":
      return "The file is no longer on the server, so it is not edited here";
    case "refused":
      return `Could not read ${name}: ${held.why}`;
    case "reading":
    case "read":
      return null;
  }
}

/** Whether *Read as Windows-1252* is offered: the bytes are text, but not valid UTF-8. */
export function offersWindows1252(held: LooseHeld): boolean {
  return held.kind === "read" && !held.utf8;
}

/** The bytes as read, decoded in `charset`: what the editor opens on. */
export function decoded(held: Extract<LooseHeld, { kind: "read" }>, charset: Charset): string {
  return new TextDecoder(charset).decode(held.bytes);
}

/** The display names of the sets, as the viewer's offer says them. */
const NAMES: Record<Charset, string> = { "utf-8": "UTF-8", "windows-1252": "Windows-1252" };

/**
 * Windows-1252's byte for each code point past Latin-1's that it holds (0x80 to 0x9f), as the WHATWG decoder reads
 * them: the five bytes it leaves undefined read as the C1 control of their own value, so they are written back as read.
 */
const CP1252_HIGH: ReadonlyMap<number, number> = new Map(
  [0x20ac, 0x81, 0x201a, 0x192, 0x201e, 0x2026, 0x2020, 0x2021, 0x2c6, 0x2030, 0x160, 0x2039, 0x152, 0x8d, 0x17d, 0x8f, 0x90, 0x2018, 0x2019, 0x201c, 0x201d, 0x2022, 0x2013, 0x2014, 0x2dc, 0x2122, 0x161, 0x203a, 0x153, 0x9d, 0x17e, 0x178].map(
    (point, at) => [point, 0x80 + at],
  ),
);

/** Windows-1252's byte for code point `point`, `null` where the set has none. */
function cp1252Byte(point: number): number | null {
  const high = CP1252_HIGH.get(point);
  if (high !== undefined) return high;
  return point < 0x80 || (point >= 0xa0 && point <= 0xff) ? point : null;
}

/**
 * The character of `text` that `charset` can't hold, named with its line, *Line 3 holds “ő”, which Windows-1252 can't
 * hold.*; `null` where it holds them all (UTF-8 holds any).
 */
export function unholdable(text: string, charset: Charset): string | null {
  if (charset === "utf-8") return null;
  let line = 1;
  for (const char of text) {
    if (char === "\n") line += 1;
    else if (cp1252Byte(char.codePointAt(0)!) === null) return `Line ${line} holds “${char}”, which ${NAMES[charset]} can't hold.`;
  }
  return null;
}

/** `text` written in `charset`, or the character it can't hold named with its line ({@link unholdable}). */
export function encoded(text: string, charset: Charset): { bytes: Uint8Array } | { refused: string } {
  if (charset === "utf-8") return { bytes: new TextEncoder().encode(text) };
  const bytes = new Uint8Array(text.length);
  let at = 0;
  for (const char of text) {
    const byte = cp1252Byte(char.codePointAt(0)!);
    if (byte === null) return { refused: unholdable(text, charset) ?? "" };
    bytes[at++] = byte;
  }
  return { bytes: bytes.slice(0, at) };
}

/** `bytes` in base64, as a direct action's bytes value crosses (`DirectBytes`), a chunk at a time. */
export function base64Of(bytes: Uint8Array): string {
  let raw = "";
  for (let at = 0; at < bytes.length; at += 0x8000) raw += String.fromCharCode(...bytes.subarray(at, at + 0x8000));
  return btoa(raw);
}
