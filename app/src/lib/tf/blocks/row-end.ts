/**
 * **A row's end is the shell's** (#3015, #2900; ruled by Fable, 2026-12-18): how wide a table draws its rows' actions,
 * and which of a row's actions stand as buttons there. The links and the actions keep their place at the row's end at
 * every width, so what a narrow window cuts is the adapter's last columns.
 *
 * - **What the actions need** ({@link actionsNeed}) is the widest row's buttons side by side, or its widest echo. It is
 *   reckoned from the labels of every row the table holds, never from the rows drawn: those are windowed, and a width
 *   read from them would change as the reader scrolls.
 * - **What they may take** ({@link actionsMost}) is what the other columns' least widths leave, and never less than the
 *   *…* button's room. So in a narrow window the actions give way first.
 * - **What doesn't fit** stands behind *…* ({@link fitting}): the first actions as the adapter sent them, as many as fit
 *   beside it.
 * - **A figure is whole or not painted** ({@link cutColumn}): cut at its right edge, `1m 55s` would read `1m`. A column of
 *   any other kind is cut where the links begin.
 * - **Under the reader nothing moves** ({@link settled}): while an address stays drawn no column of the shell's goes, and
 *   what the actions need never shrinks; one comes, or needs more, only while the reader is off the table. The room they
 *   may take still follows the table's width and the columns beside them.
 */
import type { Size, TableRow, ViewAction } from "../../ipc/entity";
import { actionName } from "../../detail/view/actions";
import { stateWord } from "../state-word";
import { leastPx } from "./size";

/** The width of a table's column of row links (#2869): fixed, room for one short ghost link such as *Messages*. */
export const LINKS_PX = 102;
/** The width of a table's column of pick boxes (#2799): a box and the room around it. */
export const PICK_PX = 32;

/** What a cell's padding takes of its width, both sides (`.tf-vt-cell`). */
export const CELL_PAD = 20;
/** What a small button adds to its label, padding and border (`.tf-btn.tf-sm`). */
export const BUTTON_PAD = 18;
/** What a chip adds to its words (`.tf-chip`). */
export const CHIP_PAD = 14;
/** The gap between two buttons (`--control-gap`). */
export const GAP = 6;
/** The *…* button's width (`--control-h-sm`). */
export const MORE_PX = 26;
/** The least the actions' column takes: the *…* button alone. */
export const ACTIONS_LEAST = MORE_PX + CELL_PAD;

/** How wide words draw: a button's label, or a chip's. */
export interface Measure {
  label: (text: string) => number;
  chip: (text: string) => number;
}

/** An action's button, with its padding and border. */
export const buttonPx = (action: ViewAction, measure: Measure) => Math.ceil(measure.label(actionName(action.label))) + BUTTON_PAD;

/** The echo of a write called `name`, as wide as the longer of its two states draws it. */
export const echoPx = (name: string, measure: Measure) => Math.ceil(Math.max(measure.chip(stateWord(`${name} queued`)), measure.chip(stateWord(`${name} sent`)))) + CHIP_PAD;

const sideBySide = (widths: readonly number[]) => widths.reduce((sum, one) => sum + one, 0) + GAP * Math.max(0, widths.length - 1);

/** The width the actions' column needs for every row of `rows`, its padding with it; 0 where no row has an action. */
export function actionsNeed(rows: readonly TableRow[], measure: Measure): number {
  let need = 0;
  for (const { actions = [] } of rows) {
    if (actions.length === 0) continue;
    need = Math.max(need, sideBySide(actions.map((action) => buttonPx(action, measure))), ...actions.map((action) => echoPx(actionName(action.label), measure)));
  }
  return need === 0 ? 0 : need + CELL_PAD;
}

/** What the shell's other columns take of a table's width, the pick boxes' and the links'. */
export const besidePx = ({ picks, links }: { picks: boolean; links: boolean }) => (picks ? PICK_PX : 0) + (links ? LINKS_PX : 0);

/**
 * The most the actions' column may take of a table `table` px wide: what is left once the shell's other columns and each
 * of the adapter's at its least have theirs, and never less than {@link ACTIONS_LEAST}.
 */
export function actionsMost(table: number, sizes: readonly (Size | null | undefined)[], beside: { picks: boolean; links: boolean }): number {
  const others = besidePx(beside) + sizes.reduce((sum, size) => sum + leastPx(size), 0);
  return Math.max(ACTIONS_LEAST, table - others);
}

/**
 * The column of `sizes` that doesn't stand whole in `room` px, by its place; `null` where they all do. Where their least
 * widths don't fit, each stands at its least, so it is the first one that ends past the room.
 */
export function cutColumn(sizes: readonly (Size | null | undefined)[], room: number): number | null {
  let end = 0;
  const at = sizes.findIndex((size) => (end += leastPx(size)) > room);
  return at < 0 ? null : at;
}

/** How many of a row's actions, each as wide as `widths` says, stand as buttons in `room` px: all, or the first that fit beside *…*. */
export function fitting(widths: readonly number[], room: number): number {
  if (sideBySide(widths) <= room) return widths.length;
  let n = 0;
  while (n < widths.length && sideBySide([...widths.slice(0, n + 1), MORE_PX]) <= room) n += 1;
  return n;
}

/** The columns the shell draws beside the adapter's: the pick boxes', the links', and the actions' width (0 for none). */
export interface ShellColumns {
  picks: boolean;
  links: boolean;
  actions: number;
}

/**
 * The shell's columns drawn, from those that stood (`stood`, `null` on an address's first draw) and those the rows held
 * now ask for (`asked`). None goes and none narrows while the address stays drawn; while the reader is on the table
 * (`reading`) none comes and none widens either.
 */
export function settled(stood: ShellColumns | null, asked: ShellColumns, reading: boolean): ShellColumns {
  if (stood === null) return asked;
  if (reading) return stood;
  const next = { picks: stood.picks || asked.picks, links: stood.links || asked.links, actions: Math.max(stood.actions, asked.actions) };
  return next.picks === stood.picks && next.links === stood.links && next.actions === stood.actions ? stood : next;
}
