/**
 * The open row of *Step by step* and of the folded *Changes* (spec #2939, #2943, #2948), which both views keep the
 * same way: the block's `pick` in the address, the open row it names, and the page's `J`, `K`, `↑` and `↓` that walk
 * it. `pick` means the same on both tabs, so a switch between them keeps the open step.
 *
 * A press or a key writes the address and asks the source nothing; a detail, which has no view state, keeps the open
 * row here instead.
 */
import { untrack } from "svelte";
import type { StepsHost, ViewStateHost } from "./TfBlocks.svelte";
import { runClock } from "../builds/run-clock.svelte";
import { openRow, running, runLength, type OpenRows, type StepRow } from "./step-by-step";
import type { ValuesBlock } from "./values-by-step";

/** The open row as both views read it, and the one way to change it. */
export interface StepPick {
  /** The step and pass the block's `pick` opens among its rows (on a detail, the row kept here); `null` for none. */
  readonly open: OpenRows | null;
  /** The key of the open row: the open pass's, else its step's. */
  readonly openKey: string | null;
  /** Opens the row keyed `key`, closing the open one; `null` closes every one. */
  write(key: string | null): void;
}

/** The open row of `block` among `rows` (every step of the block), from the address where `place` and `pick` allow it. */
export function stepPick(of: () => { block: ValuesBlock; place: ViewStateHost | null; rows: readonly StepRow[] }): StepPick {
  /** The open row where the block's pick can't be written to an address: a detail, or a block that names no key. */
  let own = $state<string | null>(null);
  const writes = $derived.by(() => {
    const { block, place } = of();
    return place !== null && block.pick !== undefined;
  });
  const picked = $derived.by(() => {
    const { block, place } = of();
    return writes ? (place!.values(block.pick!)[0] ?? null) : own;
  });
  const open = $derived.by(() => {
    const { block, rows } = of();
    return openRow(rows, picked, block.window);
  });
  const openKey = $derived(open === null ? null : (open.pass ?? open.step).key);
  return {
    get open() {
      return open;
    },
    get openKey() {
      return openKey;
    },
    write(key) {
      const { block, place } = of();
      if (writes) place!.go(block.pick!, key === null ? [] : [key]);
      else own = key;
    },
  };
}

/**
 * Joins the page's keys while the view is drawn (#2943), never the adapter's: `J` and `↓` open the row `next` names
 * after the open one, `K` and `↑` the one before, each written as a press writes it, and `false` at an end. `landing`
 * runs on the row a key opens, before it is written. Presses faster than the address lands each move one row: they go
 * on from the last row a key opened that the address doesn't name yet.
 */
export function joinStepKeys(
  keys: () => StepsHost | null,
  pick: StepPick,
  next: (from: string | null, by: 1 | -1) => StepRow | null,
  landing: (row: StepRow) => void = () => {},
): void {
  /** The rows the keys opened that the address does not name yet, oldest first. */
  let going: string[] = [];
  // The address landed: the keys up to the one it names are done, and one it names that no key wrote ends them all.
  $effect(() => {
    const landed = pick.openKey;
    untrack(() => {
      const at = landed === null ? -1 : going.indexOf(landed);
      going = at < 0 ? [] : going.slice(at + 1);
    });
  });
  $effect(() => {
    const host = keys();
    if (host === null) return;
    return untrack(() =>
      host.join({
        step: (by) => {
          const row = next(going.at(-1) ?? pick.openKey, by);
          if (row === null) return false;
          landing(row);
          going.push(row.key);
          pick.write(row.key);
          return true;
        },
      }),
    );
  });
}

/** Brings the open row (`selector` in `table`) into view: the one the address names as the table first draws, and each a key opens. */
export function keepInView(table: () => HTMLElement | null | undefined, pick: StepPick, selector: string): void {
  $effect(() => {
    if (pick.open === null) return;
    // `bind:this` hands `null` once the table is gone, as under a filter that keeps no write.
    const at = table();
    if (at === undefined || at === null) return;
    untrack(() => at.querySelector(selector)?.scrollIntoView?.({ block: "nearest" }));
  });
}

/**
 * The clock both views count by: each second while a step of the block still runs, so *Took* and the run's end move on,
 * else the time the view drew. `run` is the run's length every bar and *Began* is said on.
 */
export function runNow(of: () => Pick<ValuesBlock, "columns">): { readonly now: number; readonly run: { from: number; to: number } | null } {
  const live = $derived(of().columns.some(running));
  const now = $derived(live ? runClock.now : Date.now());
  const run = $derived(runLength(of().columns, now));
  return {
    get now() {
      return now;
    },
    get run() {
      return run;
    },
  };
}
