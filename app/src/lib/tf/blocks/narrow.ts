/**
 * **A list narrowed as the reader types** (#2974, `knobas:adapter@1.17.0`): what an adapter page's table that names no
 * `id` matches the reader's words against, and the words its foot says. The table holds the rows; the app's ranking
 * (`fuzzy_rank`, D12) keeps those whose searched cells hold the words, best first (`../filter/ranked.svelte.ts`).
 *
 * - **One text a row**: its searched cells' parts, a text's or a mono's text, a key's key and second line, a chip's
 *   context and name, each pair's value, joined by a line break. The ranking never matches a word across one, so no
 *   word spans two cells ({@link searchedText}).
 * - **Marks in the cells**: each part knows where it stands in that text ({@link searchedParts}), so a cell marks the
 *   letters matched in it.
 * - **Between letters the order holds** ({@link heldRank}): a read that lands while words are typed keeps the rows
 *   drawn in their order, and a row that joins is matched as the others are, where it ranks.
 */
import type { TableColumn, TableRow, ViewValue } from "../../ipc/entity";
import { thousands } from "../counted";
import { sliceMarks } from "../filter/filter";

/** One part of a row's searched text: the column it is in, its place in the cell, where it starts in the text, and its words. */
export interface SearchedPart {
  column: number;
  at: number;
  from: number;
  text: string;
}

/**
 * A cell's parts the reader's words are matched against, in the order they join: none for a cell of no words. The
 * kinds that hold words are `knobas_source::table::SEARCHED_KINDS`, which battery clause 48 allows `searched`: a kind
 * added there answers its parts here, or it matches nothing.
 */
export function cellParts(value: ViewValue | null | undefined): string[] {
  switch (value?.type) {
    case "text":
    case "mono":
      return [value.text];
    case "key":
      return value.second === null ? [value.key] : [value.key, value.second];
    case "chip":
      // A gone chip draws *no longer on the server* in its context's place: a word there would keep a row for nothing drawn.
      return [value.gone === true ? "" : value.context, value.name];
    case "pairs":
      return value.pairs.map((pair) => pair.value);
    default:
      return [];
  }
}

/** Row `row`'s searched parts over `columns`, each where it stands in {@link searchedText}. */
export function searchedParts(columns: readonly TableColumn[], row: TableRow): SearchedPart[] {
  const out: SearchedPart[] = [];
  let from = 0;
  columns.forEach((column, c) => {
    if (column.searched !== true) return;
    cellParts(row.cells[c]).forEach((text, at) => {
      out.push({ column: c, at, from, text });
      from += text.length + 1;
    });
  });
  return out;
}

/** The one text of row `row` the ranking reads: its searched parts joined by a line break. */
export function searchedText(columns: readonly TableColumn[], row: TableRow): string {
  return searchedParts(columns, row)
    .map((part) => part.text)
    .join("\n");
}

/** Whether a table is narrowed as the reader types: it names no `id`, and a column of it is searched. */
export function narrowsAsTyped(block: { id?: string | null | undefined; columns: readonly TableColumn[] }): boolean {
  return (block.id ?? "") === "" && block.columns.some((column) => column.searched === true);
}

/**
 * `ranked`, the rows the ranking kept best first, with the rows of `before` (keys drawn for the same words, before a
 * read landed) in their order: each stands in a slot one of them held in `ranked`, so a row drawn keeps its place
 * among them, and a row that joined stands where it ranks. `null`: the words are new, and the ranking's order is the
 * order.
 */
export function heldRank<T>(ranked: readonly T[], key: (row: T) => string, before: readonly string[] | null): T[] {
  if (before === null) return [...ranked];
  const at = new Map(before.map((one, n) => [one, n]));
  const stay = ranked.filter((row) => at.has(key(row))).sort((a, b) => at.get(key(a))! - at.get(key(b))!);
  let next = 0;
  return ranked.map((row) => (at.has(key(row)) ? stay[next++]! : row));
}

/**
 * The pairs of a pairs cell as drawn while words are typed: those the ranking marked first, then the rest, each in its
 * own order, with its place in the cell. With no marks, the cell's order.
 */
export function pairsFirst<P>(pairs: readonly P[], marked: (at: number) => boolean): { pair: P; at: number }[] {
  const all = pairs.map((pair, at) => ({ pair, at }));
  return [...all.filter(({ at }) => marked(at)), ...all.filter(({ at }) => !marked(at))];
}

/** A count as the foot says what the server holds (#2974): exact to 999, then *about*, rounded to two figures. */
export function aboutCount(n: number): string {
  if (n <= 999) return thousands(n);
  const step = 10 ** (Math.floor(Math.log10(n)) - 1);
  return `about ${thousands(Math.round(n / step) * step)}`;
}

/**
 * The foot's line over the rows held (#2974): *7 of the newest 50 match.*, *1 of the newest 50 matches.*, *None of the
 * newest 50 match.*; *the newest* only while older rows can be read (`newest`), else *7 of 50 match.*
 */
export function matchLine(matched: number, held: number, newest: boolean): string {
  return counted(matched, `${newest ? "the newest " : ""}${thousands(held)}`);
}

/** *7 of `of` match.*, *1 of `of` matches.*, *None of `of` match.* */
function counted(matched: number, of: string): string {
  if (matched === 0) return `None of ${of} match.`;
  return `${thousands(matched)} of ${of} ${matched === 1 ? "matches" : "match"}.`;
}

/** The foot's line once the server was asked (#2974): *7 of its 12 match.*, *7 of its newest 12 match.* while older rows can be read. */
export function askedLine(matched: number, answered: number, newest: boolean): string {
  return counted(matched, `its ${newest ? "newest " : ""}${thousands(answered)}`);
}

/** What the server holds past the rows held (#2974): *The server holds about 3,000.*; `null` where it holds no more. */
export function serverLine(total: number | undefined, held: number): string | null {
  if (total === undefined || total <= held) return null;
  return `The server holds ${aboutCount(total)}.`;
}

/**
 * The letters matched in each part of a row (#2974): `pairs`, the ranking's marks over {@link searchedText}, cut to
 * each part and moved to its start, by column and the part's place in its cell. Empty for no marks.
 */
export function marksByPart(parts: readonly SearchedPart[], pairs: readonly number[]): Map<string, number[]> {
  const out = new Map<string, number[]>();
  if (pairs.length === 0) return out;
  for (const part of parts) {
    const cut = sliceMarks(pairs, part.from, part.text.length);
    if (cut.length > 0) out.set(`${part.column}:${part.at}`, cut);
  }
  return out;
}
