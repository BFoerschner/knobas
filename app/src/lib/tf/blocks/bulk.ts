/**
 * What the bulk bar offers for the rows the reader picked (spec #2784, #2800): each bulk-able action the picked rows
 * carry, matched across rows by its write and its fixed values (CONTEXT.md *bulk action*). One acts on the picked rows
 * whose own action is enabled, each with its own action (its own target), and leaves the rest out, saying how many and,
 * where those rows' actions say why, in the words of their disabled reasons. An action no picked row can take is drawn
 * disabled. The words are settled in #2800's ruling against the mockup's bar (`mockups/orchestra/app.js`, `drawBulk`).
 *
 * The ask a bulk opens is built here too ({@link bulkAsk}), so a bulk on an item's detail (#2811) and a bulk of items an
 * action names (#2801) ask in the same words.
 */
import type { TableRow, ViewAction } from "../../ipc/entity";
import { actionName } from "../../detail/view/actions";
import { bulkable } from "./picks.svelte";

/** One row a bulk acts on, with that row's own action. */
export interface BulkRow {
  action: ViewAction;
  row: TableRow;
}

/** One action the bar offers. */
export interface BulkOffer {
  /** The action's write and fixed values: what matches it across rows. */
  key: string;
  /** The action as the first row that takes it carries it, else as the first that carries it. */
  action: ViewAction;
  /** The picked rows whose own action is enabled, in the table's order, each acting on an item no row before it does. */
  taking: BulkRow[];
  /**
   * How many picked rows it leaves out: those where it is disabled, those that do not carry it, and those whose action
   * reaches no item or the item of a row before it.
   */
  left: number;
  /** The distinct disabled reasons of the picked rows that carry it disabled, in the table's order. */
  why: string[];
}

/** What matches an action across rows: its write and its fixed values, whatever order the adapter wrote them in. */
export const offerKey = (action: ViewAction): string =>
  JSON.stringify([action.write_op, Object.entries(action.values ?? {}).sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0))]);

/** The bulk-able actions `picked` carry, in the order the rows carry them first. `picked` is in the table's order. */
export function bulkOffers(picked: readonly TableRow[]): BulkOffer[] {
  const offers = new Map<string, BulkOffer>();
  for (const row of picked) {
    for (const action of row.actions ?? []) {
      if (!bulkable(action)) continue;
      const key = offerKey(action);
      let offer = offers.get(key);
      if (offer === undefined) offers.set(key, (offer = { key, action, taking: [], left: 0, why: [] }));
      // One write for each item (ADR-0020, 2026-12-07): a row that carries one action twice is acted on once, and so is
      // an item two rows' actions name. A row whose action names no item, on a row that names none, would write to the
      // page's address once for every such row, so it takes no part.
      const item = action.entity ?? row.entity ?? null;
      if (offer.taking.some((one) => one.row.key === row.key || (one.action.entity ?? one.row.entity ?? null) === item)) continue;
      if (action.disabled !== null) {
        if (!offer.why.includes(action.disabled)) offer.why.push(action.disabled);
      } else if (item !== null) {
        if (offer.taking.length === 0) offer.action = action;
        offer.taking.push({ action, row });
      }
    }
  }
  for (const offer of offers.values()) offer.left = picked.length - offer.taking.length;
  return [...offers.values()];
}

/**
 * The offer's button: its name, with the count where it leaves rows out (*Pause 2…*), as the mockup draws it. An action
 * every picked row takes says no count: the bar's *N picked* says it. It always ends in an ellipsis, since a bulk always
 * asks first (Controls, *Labels*).
 */
export function offerLabel(offer: BulkOffer): string {
  const name = actionName(offer.action.label);
  return offer.left === 0 || offer.taking.length === 0 ? `${name}…` : `${name} ${offer.taking.length}…`;
}

/** What stands beside an offer that takes some rows and leaves others: *(2 left out: A waiting transfer can …)*. */
export function leftWords(offer: BulkOffer): string | null {
  if (offer.left === 0 || offer.taking.length === 0) return null;
  return offer.why.length === 0 ? `(${offer.left} left out)` : `(${offer.left} left out: ${offer.why.join(" ")})`;
}

/** Why an offer no picked row can take is disabled: the rows' own reasons, else that none of them carries it enabled. */
export function offerDisabled(offer: BulkOffer): string | null {
  if (offer.taking.length > 0) return null;
  return offer.why.length === 0 ? "None of the picked rows can take it." : offer.why.join(" ");
}

/** `n` rows, said: *1 row*, *3 rows*. */
const rowsSaid = (n: number, picked: boolean) => `${n} ${picked ? "picked " : ""}${n === 1 ? "row" : "rows"}`;

/** The ask's title: *Pause on 3 rows*. */
export function bulkTitle(name: string, count: number): string {
  return `${name} on ${rowsSaid(count, false)}`;
}

/**
 * The shell's sentence a bulk always asks in, with the count, naming the source the writes go to: *Pause on 2 of the 5
 * picked rows goes to Harbour yard, one write for each.* The title already asks, so the body says what follows
 * (Controls, *Dialogs*), as {@link import("../adapter-page/asks.svelte").askSentence} does for one write.
 */
export function bulkSentence(name: string, count: number, picked: number, source: string): string {
  const which = count === picked ? `on ${rowsSaid(count, true)}` : `on ${count} of the ${rowsSaid(picked, true)}`;
  return `${name} ${which} goes to ${source}, one write for each.`;
}

/** The most of the rows' own sentences an ask draws; past it, a line says how many more. */
export const MAX_SENTENCES = 3;

/**
 * The actions' own sentences a bulk's ask draws after the shell's: one where every row's action declares the same, and
 * where they differ (a sentence naming its row), each in the rows' order, up to {@link MAX_SENTENCES}, then how many
 * more.
 */
export function ownSentences(actions: readonly ViewAction[]): string[] {
  const distinct = [...new Set(actions.flatMap((action) => (action.confirm === null || action.confirm.trim() === "" ? [] : [action.confirm])))];
  if (distinct.length <= MAX_SENTENCES) return distinct;
  const more = distinct.length - MAX_SENTENCES;
  return [...distinct.slice(0, MAX_SENTENCES), `And ${more} more like ${more === 1 ? "it" : "them"}.`];
}

/**
 * A bulk's ask: its title, and what it says, the shell's sentence with the count, then the `actions`' own, one for each
 * item, out of `picked` rows picked, the writes going to `source`.
 */
export function bulkAsk(name: string, actions: readonly ViewAction[], picked: number, source: string): { title: string; sentences: string[] } {
  return { title: bulkTitle(name, actions.length), sentences: [bulkSentence(name, actions.length, picked, source), ...ownSentences(actions)] };
}
