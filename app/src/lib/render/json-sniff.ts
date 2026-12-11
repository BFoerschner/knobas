/**
 * What is JSON for the JSON view (the XML view's design, 2026-11-23, section 25): a file of one of
 * {@link JSON_ENDINGS} whose first character that is no white space is `{` or `[`. JSON with comments (`.jsonc`,
 * `.json5`) stays Source: jq does not read it. Small: start-up holds it, the view loads with the first document.
 */
export const JSON_ENDINGS = ["json", "geojson", "webmanifest", "har", "ipynb", "jsonl", "ndjson"] as const;
const ENDINGS = new Set<string>(JSON_ENDINGS);

/** The ending of `path`'s last part, lowercased and without its dot; empty where it has none. */
export const endingOf = (path: string): string => {
  const name = path.slice(path.lastIndexOf("/") + 1);
  const dot = name.lastIndexOf(".");
  return dot > 0 ? name.slice(dot + 1).toLowerCase() : "";
};

/** The first character of `text` from `at` on that is no white space of JSON. */
function pastSpace(text: string, at: number): number {
  while (at < text.length) {
    const c = text.charCodeAt(at);
    if (c !== 32 && c !== 9 && c !== 10 && c !== 13) break;
    at += 1;
  }
  return at;
}

/** Whether an object or an array opens at `at`. */
function opensAt(text: string, at: number): boolean {
  const c = text.charCodeAt(at);
  return c === 123 || c === 91;
}

/** Whether `text` at `path` opens in the JSON view. */
export function isJsonFile(text: string, path: string): boolean {
  if (!ENDINGS.has(endingOf(path))) return false;
  return opensAt(text, pastSpace(text, text.charCodeAt(0) === 0xfeff ? 1 : 0));
}

/**
 * Whether `text`, which {@link isJsonFile} takes, holds a value a line, for a loose file whose path has no ending
 * (#2891): its first line ends an object or an array and the next one opens another, which one document never does.
 */
export function isJsonLines(text: string): boolean {
  const from = pastSpace(text, text.charCodeAt(0) === 0xfeff ? 1 : 0);
  const end = text.indexOf("\n", from);
  if (end === -1 || !opensAt(text, from)) return false;
  return /[}\]]\s*$/.test(text.slice(Math.max(from, end - 64), end)) && opensAt(text, pastSpace(text, end));
}

/** Whether a file holds a value a line. */
export const isDelimited = (path: string): boolean => endingOf(path) === "jsonl" || endingOf(path) === "ndjson";
