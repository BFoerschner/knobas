/**
 * **Leaving asks first** (spec #2870, #2873): while something on the shown page holds unsaved input (a form's edit),
 * a change of address asks *Discard your changes?* before it goes. *Discard* drops the input everywhere it is held and
 * goes on; *Stay* stays, the input as it was. Nothing is kept of it after that, in memory or in browser storage.
 *
 * Every way the address changes ends in one `hashchange`: Back and Forward (`⌘[`, `⌘]`, a mouse's buttons), a tab, `J`
 * and `K`, a crumb, the rail, the launcher, a link. So the question is asked there, by one listener that hears the event
 * before anything else does (a window's capture listener runs first at its target) and stops it, so no page moves.
 * The address has already changed by then, and is put back by a step through history, which needs to know how far the
 * change went: every entry carries its place in history under {@link KEY}, stamped as it is first arrived at. An entry
 * with none is a new one, one step on. *Discard* takes the same step again, and the event then goes to the shell as if
 * nothing had asked. A replace ({@link replacing}) changes no step, so it asks before it goes.
 */

/** What holds unsaved input on a page: whether it holds any now, and how to drop it. */
export interface Holder {
  unsaved: () => boolean;
  discard: () => void;
}

/** The key each history entry's place sits under in `history.state`, beside whatever else is there. */
const KEY = "knobasStep";

const holders = new Set<Holder>();

/** The question being asked, while it is: what *Discard* does. */
export const leaving = $state<{ asking: { discard: () => void } | null }>({ asking: null });

/** The place in history of the entry the reader stands on. */
let step = 0;
/** The address a step back to where the reader stood is going to, and what follows once it has arrived. */
let restoring: { hash: string; step: number; then: () => void } | null = null;
/** The address *Discard* (or a replace with nothing held) is going to: its event goes through. */
let passing: string | null = null;
/** What forgets, on *Stay*, a move it noted before the address changed: that move never came. */
const stayers = new Set<() => void>();

/** Holds `holder` until the returned function is called: while it holds unsaved input, leaving asks first. */
export function holdLeaving(holder: Holder): () => void {
  holders.add(holder);
  return () => holders.delete(holder);
}

const held = (): boolean => [...holders].some((holder) => holder.unsaved());

function stepOf(state: unknown): number | null {
  if (typeof state !== "object" || state === null || !(KEY in state)) return null;
  const at = (state as Record<string, unknown>)[KEY];
  return typeof at === "number" ? at : null;
}

/** Stamps the entry the window stands on with place `at`, keeping what else its state holds. */
function stamp(at: number): void {
  history.replaceState({ ...(typeof history.state === "object" && history.state !== null ? history.state : {}), [KEY]: at }, "");
}

/** The entry arrived at: its place, stamped where it has none, one past the entry it came from. */
function arrived(): void {
  const at = stepOf(history.state);
  if (at !== null) {
    step = at;
    return;
  }
  step += 1;
  stamp(step);
}

/** Asks, unless it is asking already; `go` is what *Discard* does once the input is dropped. */
function ask(go: () => void): void {
  if (leaving.asking !== null) return;
  leaving.asking = {
    discard: () => {
      for (const holder of holders) if (holder.unsaved()) holder.discard();
      go();
    },
  };
}

/** *Stay*: the question goes, and the reader stands where they stood. */
export function stay(): void {
  leaving.asking = null;
  for (const stayed of stayers) stayed();
}

/**
 * Calls `stayed` on each *Stay* until the returned function is called. Whatever notes a move before the address
 * changes, and takes the arrival to settle it, forgets it there: the shell's way the change was made (`Esc`'s step
 * back, a nav entry's section, what the opener was told), a walk's step to its next row.
 */
export function whenStayed(stayed: () => void): () => void {
  stayers.add(stayed);
  return () => stayers.delete(stayed);
}

/** *Discard*: the input goes, and so does the reader, where they were going. */
export function discard(): void {
  const asking = leaving.asking;
  leaving.asking = null;
  asking?.discard();
}

function onhash(event: HashChangeEvent): void {
  const to = location.hash;
  const back = restoring;
  restoring = null;
  if (back !== null && to === back.hash) {
    // The step back to where the reader stood: no page hears of it.
    event.stopImmediatePropagation();
    step = back.step;
    back.then();
    return;
  }
  if (passing !== null && passing === to) {
    passing = null;
    arrived();
    return;
  }
  passing = null;
  const at = stepOf(history.state);
  const away = at === null ? 1 : at - step;
  if (!held() || away === 0) {
    arrived();
    return;
  }
  event.stopImmediatePropagation();
  // A new entry is stamped now, so going forward to it again is a step like any other.
  if (at === null) stamp(step + 1);
  const from = new URL(event.oldURL).hash;
  restoring = {
    hash: from,
    step,
    then: () =>
      ask(() => {
        passing = to;
        history.go(away);
      }),
  };
  history.go(-away);
}

/**
 * Goes in place of the address the reader stands on, through `go` (`location.replace`): at once while nothing is held,
 * else once the reader pressed *Discard*. History has no step to take back for a replace, so it asks first.
 */
export function replacing(go: () => void): void {
  const replace = () => {
    const from = location.hash;
    go();
    // The replaced entry keeps its place, stamped at once: a replace to the address shown fires no `hashchange`.
    stamp(step);
    if (location.hash !== from) passing = location.hash;
  };
  if (held()) ask(replace);
  else replace();
}

/** Starts listening, with the entry the window stands on stamped; returns how to stop. Once, by the shell. */
export function guardLeaving(): () => void {
  const at = stepOf(history.state);
  step = at ?? 0;
  if (at === null) stamp(step);
  window.addEventListener("hashchange", onhash, true);
  return () => {
    window.removeEventListener("hashchange", onhash, true);
    leaving.asking = null;
    restoring = passing = null;
  };
}
