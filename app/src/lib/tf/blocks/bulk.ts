/**
 * What the bulk bar offers for the rows the reader picked (spec #2784, #2800): each bulk-able action the picked rows
 * carry, matched across rows by its write and its fixed values (CONTEXT.md *bulk action*). One acts on the picked rows
 * whose own action is enabled, each with its own action (its own target), and leaves the rest out, saying how many and,
 * where those rows' actions say why, in the words of their disabled reasons. An action no picked row can take is drawn
 * disabled. The words are settled in #2800's ruling against the mockup's bar (`mockups/orchestra/app.js`, `drawBulk`).
 *
 * The ask a bulk opens is built here too ({@link bulkAsk}), so a bulk on an item's detail (#2811) and a bulk of items an
 * action names (#2801, {@link namedItems}) ask in the same words; the latter was not picked, and says so
 * ({@link namedSentence}).
 */
import type { TableRow, ViewAction } from "../../ipc/entity";
import type { QueuedWrite, WriteOpPayload } from "../../ipc/sources";
import { actionName } from "../../detail/view/actions";
import { toastQueued, type WriteSource } from "../../shell/queued-toast";
import { bulkable } from "./picks.svelte";

/** One row a bulk acts on, with that row's own action. */
interface BulkRow {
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

/** Why a row is left out that names no item: on an adapter page its write would go to the address once for each such row. */
const NO_ITEM = "A row that names no item takes no part.";
/** Why a row is left out whose item a row before it takes: one write for each item. */
const TAKEN = "An item two rows name is acted on once.";

/**
 * The bulk-able actions `picked` carry, in the order the rows carry them first. `picked` is in the table's order. `item`
 * is the item the view is of, which a row's action that names none targets (ADR-0020 rule 4): an item's detail's, and
 * `null` on an adapter page, whose view is of an address.
 */
export function bulkOffers(picked: readonly TableRow[], item: string | null = null): BulkOffer[] {
  const offers = new Map<string, BulkOffer>();
  const targetOf = (one: BulkRow): string | null => one.action.entity ?? one.row.entity ?? item;
  for (const row of picked) {
    for (const action of row.actions ?? []) {
      if (!bulkable(action)) continue;
      const key = offerKey(action);
      let offer = offers.get(key);
      if (offer === undefined) offers.set(key, (offer = { key, action, taking: [], left: 0, why: [] }));
      // One write for each item (ADR-0020, 2026-12-07): a row that carries one action twice is acted on once, and so is
      // an item two rows' actions name. A row whose action names no item, on a row that names none, acts on the view's
      // item where it has one, as a press on it does; on an adapter page it would write to the address once for every
      // such row, so it takes no part. Each row left out says why.
      const target = targetOf({ action, row });
      if (offer.taking.some((one) => one.row.key === row.key)) continue;
      const taken = target !== null && offer.taking.some((one) => targetOf(one) === target);
      const why = action.disabled ?? (target === null ? NO_ITEM : taken ? TAKEN : null);
      if (why !== null) {
        if (!offer.why.includes(why)) offer.why.push(why);
      } else {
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

/**
 * The items an action names (`ViewAction.items`, spec #2784, #2801): pressed, it is a bulk of these, one write for each,
 * with no picking. Empty for an action that names none, which targets as a single press does.
 */
export function namedItems(action: ViewAction): readonly string[] {
  return action.items ?? [];
}

/**
 * The writes an action that names its items makes when pressed (#2801): one for each item, in the order named, each the
 * action with that item as its `entity` and no `items` of its own. Empty for an action that names none.
 */
export function namedWrites(action: ViewAction): { id: string; action: ViewAction }[] {
  const { items: _named, ...one } = action;
  return namedItems(action).map((id) => ({ id, action: { ...one, entity: id } }));
}

/**
 * The shell's sentence an action that names its items asks in, with the count and the source: *Retry all 3 goes to
 * Harbour yard as one write for each of the 3 items it names.* Its title is the action's name, which on a banner already
 * says the count (*Recover all 12*), so the count in the sentence is the one the shell vouches for.
 */
export function namedSentence(name: string, count: number, source: string): string {
  return count === 1 ? `${name} goes to ${source} as one write to the item it names.` : `${name} goes to ${source} as one write for each of the ${count} items it names.`;
}

/** `n` rows, said: *1 row*, *3 rows*. */
const rowsSaid = (n: number, picked: boolean) => `${n} ${picked ? "picked " : ""}${n === 1 ? "row" : "rows"}`;

/** The ask's title: *Pause on 3 rows*. */
function bulkTitle(name: string, count: number): string {
  return `${name} on ${rowsSaid(count, false)}`;
}

/**
 * The shell's sentence a bulk always asks in, with the count, naming the source the writes go to: *Pause on 2 of the 5
 * picked rows goes to Harbour yard, one write for each.* The title already asks, so the body says what follows
 * (Controls, *Dialogs*), as {@link import("../adapter-page/asks.svelte").askSentence} does for one write.
 */
function bulkSentence(name: string, count: number, picked: number, source: string): string {
  const which = count === picked ? `on ${rowsSaid(count, true)}` : `on ${count} of the ${rowsSaid(picked, true)}`;
  return `${name} ${which} goes to ${source}, one write for each.`;
}

/** The most of the rows' own sentences an ask draws; past it, a line says how many more. */
const MAX_SENTENCES = 3;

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
 * A bulk's ask: its title, what it says (the shell's sentence with the count, then the `actions`' own, one for each
 * item), and its primary button's words, out of `picked` rows picked, the writes going to `source`. `picked` is `null`
 * for an action that names its items (#2801): titled by its name, which says what it acts on (*Retry all 3*), and asking
 * in {@link namedSentence}.
 */
export function bulkAsk(name: string, actions: readonly ViewAction[], picked: number | null, source: string): { title: string; sentences: string[]; primary: string } {
  const count = actions.length;
  if (picked === null) return { title: name, sentences: [namedSentence(name, count, source), ...ownSentences(actions)], primary: name };
  return { title: bulkTitle(name, count), sentences: [bulkSentence(name, count, picked, source), ...ownSentences(actions)], primary: `${name} ${count}` };
}

/** What a queued bulk's toast says: *pause on 2 rows*, or the name of an action that names its items (*retry all 3*). */
export function bulkQueued(name: string, count: number, picked: number | null): string {
  return picked === null ? name.toLowerCase() : bulkTitle(name.toLowerCase(), count);
}

/** A bulk whose ask is open: the action as the bar or the view drew it, its items, and how many rows were picked. */
export interface OpenBulkOf<T> {
  action: ViewAction;
  items: T[];
  /** `null` for an action that names its items (#2801), which was not picked. */
  picked: number | null;
  /** Called once the writes are queued: the table clears its picks. */
  queued: () => void;
}

/**
 * A bulk confirmed, the one send of the adapter page and an item's detail (#2800, #2811, #2814): `payloadOf` each item,
 * one `submitWrites` in the items' order, all or none (#2797), one toast for the lot, then `queued` for each answered
 * write, so each item echoes its own. Rejects with nothing queued; the dialog then says why and stays open.
 */
export async function sendBulk<T>(
  open: OpenBulkOf<T>,
  payloadOf: (item: T) => WriteOpPayload | null,
  to: { submitWrites: (payloads: WriteOpPayload[]) => Promise<QueuedWrite[]>; source: WriteSource | null | undefined },
  queued: (item: T, write: QueuedWrite) => void,
): Promise<void> {
  const name = actionName(open.action.label);
  const payloads = open.items.map(payloadOf);
  if (payloads.some((payload) => payload === null)) throw new Error(`the answers do not make a write for ${name.toLowerCase()}`);
  const written = await to.submitWrites(payloads as WriteOpPayload[]);
  toastQueued(bulkQueued(name, open.items.length, open.picked), to.source);
  open.items.forEach((item, at) => {
    const write = written[at];
    if (write !== undefined) queued(item, write);
  });
  open.queued();
}
