/**
 * **An adapter page's addresses** (spec #2719, #2726, ADR-0066). An address is the page, the source, a path the
 * adapter owns and the view state. In the shell:
 *
 * - `#/<page>` is the page's first address: its first source, the empty path.
 * - `#/<page>/<source>` is that source's first address; `#/<page>/<source>/<path>` that path.
 *
 * `<page>` is the page's section id, its custom role with the colon a dot ({@link pageSectionId}). The path is the
 * adapter's own words: the shell never takes it apart, and keeps it in the address segment by segment, each encoded,
 * so it comes back exactly as the adapter wrote it.
 *
 * **The view state** (#2729) follows a `?`, as `key=value` pairs joined by `&`, a key once per value, each part encoded
 * (`#/<page>/<source>?state=failed&state=waiting&tab=lanes`). knobas owns it: the open tab, the pills, the search, what
 * is picked. It hands it to every read, so Back, a reload and a pasted address restore the screen. One screen has one
 * address: keys in order, a key's values sorted and once each, no empty value ({@link viewStateQuery}). The backend
 * drops a key the page does not name and a value past its bound before the adapter sees them.
 */

import type { FilterSearch, PageAddress, SourceView } from "../../ipc/entity";
import type { WriteOpPayload } from "../../ipc/sources";
import { everyBlock } from "../blocks/arrange";
import { narrowsAsTyped } from "../blocks/narrow";

/** An address's view state: by key, its values (`PageAddress.state`, `knobas_source::page::ViewState`). */
export type ViewState = PageAddress["state"];

/**
 * The section id of the page a custom role brings: the role with its colon a dot (`wasm-fixture.survey-desk`). A
 * custom role is `<adapter kind>:<name>` in lowercase letters, digits and dashes, and no built-in section's id or
 * head has a dot, so the id is a plain first segment that cannot be one of the shell's.
 */
export function pageSectionId(role: string): string {
  return role.replace(":", ".");
}

/** Where an address on a page stands: its source, `null` for the page's first, the adapter's path and the view state. */
export interface PagePlace {
  source: string | null;
  path: string;
  state: ViewState;
}

/** The place an address names, from what follows the page in it (the route's decoded `rest`) and its view state. */
export function readPagePlace(rest: readonly string[], query = ""): PagePlace {
  const [source, ...path] = rest;
  return { source: source === undefined || source === "" ? null : source, path: path.join("/"), state: readViewState(query) };
}

/**
 * The write queue's target for a write pressed on an address of source `source` (#2749): `<source>:<page>/<path>`, as
 * `PageAddress::target` spells it, which the backend checks a write against. The view state is the reader's lens, not
 * the place, so it is not in it; the write carries the address whole.
 */
export function addressTarget(source: string, address: Pick<PageAddress, "page" | "path">): string {
  return `${source}:${address.page}/${address.path}`;
}

/**
 * The key of a source action's fields that carries the address it was pressed on, as JSON, where it targets that rather
 * than an item (#2749): `ADDRESS_FIELD` in `knobas-source`. A field of its own on the write would break an adapter's
 * Rust that names the variant's fields, so the address rides with the dialog's answers.
 */
export const ADDRESS_FIELD = "knobas:address";

/** `payload` carrying `address`, the address it was pressed on, for a source action that targets one (#2749). */
export function withAddress(payload: WriteOpPayload | null, address: PageAddress | null): WriteOpPayload | null {
  if (payload === null || address === null || !("SourceAction" in payload)) return payload;
  const action = payload.SourceAction;
  return { SourceAction: { ...action, fields: { ...action.fields, [ADDRESS_FIELD]: JSON.stringify(address) } } };
}

/** The address a source action's `fields` carry (#2749), or `null` for one on an item. */
export function addressOfWrite(fields: unknown): PageAddress | null {
  const text = typeof fields === "object" && fields !== null ? (fields as Record<string, unknown>)[ADDRESS_FIELD] : undefined;
  if (typeof text !== "string") return null;
  try {
    const address = JSON.parse(text) as Partial<PageAddress> | null;
    return typeof address?.page === "string" && typeof address.path === "string" ? { page: address.page, path: address.path, state: address.state ?? {} } : null;
  } catch {
    return null;
  }
}

/** The kind of a page's echo on an item (#2748): one per item, wherever on the page it was pressed. */
export const ON_ITEM = "action";

/**
 * Whether a read of the address targeted `here` shows what the write of an echo of `kind` on `entity` did (#2748,
 * #2749): every write to an item, as far as the page can tell, and a write to an address only where it is this one,
 * since a read of another place shows nothing of it.
 */
export function readShows(kind: string, entity: string, here: string): boolean {
  return kind === ON_ITEM || entity === here;
}

/** The address of `path` on `source`'s page `section` with `state`: the source's first address for an empty path. */
export function pageHash(section: string, source: string, path: string, state: ViewState = {}): string {
  const head = `#/${section}/${encodeURIComponent(source)}`;
  const at = path === "" ? head : `${head}/${path.split("/").map(encodeURIComponent).join("/")}`;
  const query = viewStateQuery(state);
  return query === "" ? at : `${at}?${query}`;
}

/** `state` as one screen's: keys in order, each key's values sorted and once each, no empty value, no key left with none. */
export function canonicalState(state: ViewState): ViewState {
  const out: ViewState = {};
  for (const key of Object.keys(state).sort()) {
    const values = [...new Set((state[key] ?? []).filter((value) => value !== ""))].sort();
    if (key !== "" && values.length > 0) out[key] = values;
  }
  return out;
}

/** The view state's part of an address, after its `?`: `""` for nothing set. */
export function viewStateQuery(state: ViewState): string {
  const kept = canonicalState(state);
  return Object.entries(kept)
    .flatMap(([key, values]) => values.map((value) => `${encodeURIComponent(key)}=${encodeURIComponent(value)}`))
    .join("&");
}

/** The view state an address's part after its `?` holds; a pair with no `=`, no key or no value says nothing. */
export function readViewState(query: string): ViewState {
  const state: ViewState = {};
  for (const pair of query.split("&")) {
    const at = pair.indexOf("=");
    if (at <= 0) continue;
    const [key, value] = [decode(pair.slice(0, at)), decode(pair.slice(at + 1))];
    (state[key] ??= []).push(value);
  }
  return canonicalState(state);
}

/** `state` with key `key` holding `values` instead, or unset for none: the address a tab or a pill goes to. */
export function withState(state: ViewState, key: string, values: readonly string[]): ViewState {
  return canonicalState({ ...state, [key]: [...values] });
}

function decode(part: string): string {
  try {
    return decodeURIComponent(part);
  } catch {
    return part;
  }
}

/**
 * Whether `next`, an address to read as the page spells it (`[source, address]` in one string), is `was` with only the
 * step a *Step by step* of `drawn`, `was`'s answer, picks (spec #2939, #2942) or the value its dialog opens (`open`,
 * #2973) changed: the page writes those keys and asks the source nothing for them. A step the drawn block has no row
 * for, such as one in another window, is no such change: the source answers the window that holds it.
 */
export function onlyPicked(was: string, next: string, drawn: SourceView | null): boolean {
  if (drawn === null) return false;
  const [source, a] = JSON.parse(was) as [string, PageAddress];
  const [to, b] = JSON.parse(next) as [string, PageAddress];
  if (source !== to || a.page !== b.page || a.path !== b.path) return false;
  const picks = new Map<string, Set<string>>();
  const opens = new Set<string>();
  for (const section of drawn.sections) {
    for (const block of section.blocks.flatMap(everyBlock)) {
      if (block.type !== "values_by_step") continue;
      if (block.open !== undefined) opens.add(block.open);
      if (block.pick === undefined) continue;
      const steps = picks.get(block.pick) ?? new Set();
      for (const column of block.columns) steps.add(String(column.first));
      picks.set(block.pick, steps);
    }
  }
  if (picks.size === 0 && opens.size === 0) return false;
  const keys = new Set([...Object.keys(a.state), ...Object.keys(b.state)]);
  for (const key of keys) {
    const [then, now] = [a.state[key] ?? [], b.state[key] ?? []];
    if (then.join("\n") === now.join("\n")) continue;
    if (opens.has(key)) {
      if (now.length > 1) return false;
      continue;
    }
    const steps = picks.get(key);
    if (steps === undefined) return false;
    // Closed, or open on a step the drawn block has a row for.
    if (now.length > 1 || (now.length === 1 && !steps.has(now[0]!.split("/")[0]!))) return false;
  }
  return true;
}

/**
 * The search of `drawn` whose words narrow its list as the reader types (#2974): its filters' search, where its table
 * that names no `id` has a column marked `searched`; `null` for none.
 */
export function narrowingSearch(drawn: SourceView | null): FilterSearch | null {
  const blocks = drawn?.sections.flatMap((section) => section.blocks).flatMap(everyBlock) ?? [];
  if (!blocks.some((block) => block.type === "table" && narrowsAsTyped(block))) return null;
  for (const block of blocks) {
    if (block.type === "filters" && block.search !== null) return block.search;
  }
  return null;
}

/**
 * Whether `next`, an address to read as the page spells it, is `was` with only the words of the search of `drawn`,
 * `was`'s answer, changed, where that search narrows its list as the reader types (#2974): the page writes the key and
 * asks the source nothing for it, since the source never sees it (the page does not name it).
 */
export function onlySearched(was: string, next: string, drawn: SourceView | null): boolean {
  const search = narrowingSearch(drawn);
  if (search === null) return false;
  const [source, a] = JSON.parse(was) as [string, PageAddress];
  const [to, b] = JSON.parse(next) as [string, PageAddress];
  if (source !== to || a.page !== b.page || a.path !== b.path) return false;
  const keys = new Set([...Object.keys(a.state), ...Object.keys(b.state)]);
  return [...keys].every((key) => key === search.key || (a.state[key] ?? []).join("\n") === (b.state[key] ?? []).join("\n"));
}

/**
 * A word as it reads inside a sentence: a capital that only starts it put down (*Transfer* → *transfer*, *Process
 * variables* → *process variables*), one that names something kept (*BPMN*, *ID*) left as written.
 */
export const inSentence = (word: string): string => (/^[A-Z][a-z ]/.test(word) ? `${word[0]!.toLowerCase()}${word.slice(1)}` : word);

/**
 * The word an item is named by where `path` is the address of one: its kind's singular, of the kind whose `paths` entry
 * (`InstalledPage.item_paths`, `transfer/{key}`) `path` matches, a capital that only starts a sentence put down: *transfer*.
 * *item* where `path` is no item's address (#2942: *Set in the transfer*).
 */
export function itemWord(paths: Readonly<Record<string, string>>, path: string, singular: (kind: string) => string): string {
  for (const [kind, pattern] of Object.entries(paths)) {
    const [before, after = ""] = pattern.split("{key}");
    if (path.length > before!.length + after.length && path.startsWith(before!) && path.endsWith(after)) {
      return inSentence(singular(kind));
    }
  }
  return "item";
}
