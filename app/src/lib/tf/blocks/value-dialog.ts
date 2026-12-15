/**
 * What the value dialog draws for a held value, a name or a message of a *values by step* block (#2973):
 *
 * - **A name** (*Every write*): what stood before the first column, if any, and every write of that name in order, with
 *   its step or pass and its instant.
 * - **A parameter of a loop's pass** (*At each pass of `<loop>`*): the same parameter on the same side at each pass of
 *   that loop, so the reader compares pass by pass without leaving the dialog.
 * - **A message** (*Where it stands*): every name in the block that holds the same loose file (same `file.key`), with
 *   how it holds it (*passed in as body*, *came back as response*, *set orderMessage*).
 *
 * When there is only one entry, the dialog hides its left list and gives the whole width to the file viewer.
 * All of this is derived from the block's own data; nothing asks the adapter.
 */
import type { HeldValue, LooseFile, ValueColumn, ValueWrite, WriteSide } from "../../ipc/entity";
import { labelOrPass } from "../pass-name";
import { listEntry } from "./loop-own";
import { holds } from "./runs";
import { openRow, passHead, passRows, stepRows, straight } from "./step-by-step";
import { rowKey, type ValuesBlock } from "./values-by-step";
import { BEFORE } from "./values-views";

export type DialogListKind = "writes" | "passes" | "stands";

/** One entry in the value dialog's left list (and the single entry when no list is shown). */
export interface DialogEntry {
  /** Stable across watch reads so the picked entry stays picked when a read lands. */
  key: string;
  /** Step or pass label: `2 Lift`, `2 Count bays · pass 2 of 3 B02`, `Start`. */
  step: string;
  /** How a message stands here (*passed in as body*, *came back as response*, *set orderMessage*); `null` outside *Where it stands*. */
  role: string | null;
  /** RFC 3339 instant of the write; `undefined` for what stood before the first column. */
  at: string | undefined;
  /** The value left by this write (`undefined` when a write dropped a local name). */
  value: HeldValue | undefined;
  /** What the name held before this write, for the foot (*Before this write it was …*). */
  before: HeldValue | undefined;
  /** Model expression that produced the value, for the foot (*Assigned from …*). */
  expression: string | undefined;
  name: string;
  local: string | undefined;
  side: WriteSide | undefined;
  /** Underlying write reference when this entry came from `block.writes`. */
  write?: ValueWrite;
}

/** Everything `TfValueDialog.svelte` renders for one opened value or message. */
export interface ValueDialogModel {
  title: string;
  tag: string | undefined;
  subtitle: string;
  kind: DialogListKind;
  listHeading: string;
  entries: DialogEntry[];
  /** Index of the entry the press came from (`0..entries.length - 1`). */
  picked: number;
}

/** What opened the dialog: a name/value/parameter, or a held file's chip. */
export type DialogAsk =
  | {
      kind: "name";
      name: string;
      local?: string | undefined;
      side?: WriteSide | undefined;
      write?: ValueWrite | typeof BEFORE | undefined;
      /** When opened on a folded list's base name (e.g. `bays`), list writes of every `bays[digits]` entry. */
      list?: boolean;
      /**
       * Where no write was pressed (a panel's value, a loop's box): the last entry the place drawn covers, so the write
       * that left the value drawn there is picked, else what stood before the first column.
       */
      until?: number | undefined;
    }
  | {
      kind: "file";
      file: Extract<HeldValue, { type: "file" }>;
      write?: ValueWrite | typeof BEFORE | undefined;
      /** True when the pressed chip came from a write's `before` rather than its `after`. */
      fromBefore?: boolean;
      /** As a name's: where no write was pressed, the last entry the place drawn covers. */
      until?: number | undefined;
    };

/** A step's heading in the dialog: its number (if handed) and its label. */
const stepWords = (column: ValueColumn): string => (column.number === undefined ? labelOrPass(column) : `${column.number} ${labelOrPass(column)}`);

interface WritePlace {
  step: ValueColumn | null;
  pass: ValueColumn | null;
  passLabel: string | null;
  fullLabel: string;
}

/** Where `entry` falls in `block`'s nested columns: its step, its pass if inside a loop's pass, and their labels. */
function placeOf(block: Pick<ValuesBlock, "columns" | "before" | "window">, entry: number): WritePlace {
  const rows = stepRows(block);
  for (const row of rows) {
    if (!holds(row.column, entry)) continue;
    const stepLabel = stepWords(row.column);
    const passes = passRows(row, block.window);
    for (const pass of passes) {
      if (!holds(pass.column, entry)) continue;
      const head = passHead(pass.pass!, pass.column);
      const passLabel = [head.said, head.label].filter((part) => part !== null).join(" ");
      return { step: row.column, pass: pass.column, passLabel, fullLabel: `${stepLabel} · ${passLabel}` };
    }
    // A loop that ran once opens straight to its one pass; its pass label is the step itself.
    if (straight(row.column, block.window) && row.column.passes?.[0] !== undefined && holds(row.column.passes[0], entry)) {
      return { step: row.column, pass: row.column.passes[0], passLabel: stepLabel, fullLabel: stepLabel };
    }
    return { step: row.column, pass: null, passLabel: null, fullLabel: stepLabel };
  }
  const label = block.before?.label ?? "Before";
  return { step: null, pass: null, passLabel: null, fullLabel: label };
}

/** Stable keys for every write in `block.writes` (by rowKey, entry and nth occurrence at that entry). */
function writeKeys(writes: readonly ValueWrite[]): Map<ValueWrite, string> {
  const seen = new Map<string, number>();
  const out = new Map<ValueWrite, string>();
  for (const write of writes) {
    const at = `${rowKey(write)}\n${write.entry}`;
    const nth = seen.get(at) ?? 0;
    seen.set(at, nth + 1);
    out.set(write, `${at}\n${nth}`);
  }
  return out;
}

/** How a write holds a message, for *Where it stands*: *passed in as body*, *came back as response*, *set orderMessage*. */
export function standingRole(write: Pick<ValueWrite, "name" | "side">): string {
  if (write.side === "in") return `passed in as ${write.name}`;
  if (write.side === "out") return `came back as ${write.name}`;
  return `set ${write.name}`;
}

/**
 * Whether `a` and `b` are one write: by its name, line, side and entry, which a read of the watch keeps (an entry keeps
 * its index however far the trace grows), and not by the object, which each read makes anew.
 */
export const sameWrite = (a: ValueWrite, b: ValueWrite): boolean => a.entry === b.entry && a.name === b.name && a.local === b.local && a.side === b.side;

/** The entry of `entries` a press on `write` picks, else the last one at or before `until`, else the last one. */
function pickedOf(entries: readonly DialogEntry[], write: ValueWrite | typeof BEFORE | undefined, until?: number | undefined): number {
  if (write === BEFORE) return Math.max(0, entries.findIndex((entry) => entry.write === undefined));
  if (write !== undefined) {
    const exact = entries.findIndex((entry) => entry.write !== undefined && sameWrite(entry.write, write));
    if (exact >= 0) return exact;
  }
  if (until !== undefined) {
    let at = 0;
    entries.forEach((entry, n) => {
      if (entry.write === undefined || entry.write.entry <= until) at = n;
    });
    return at;
  }
  return Math.max(0, entries.length - 1);
}

/** Whether `entry` falls before `block`'s first column. */
const beforeFirst = (block: Pick<ValuesBlock, "columns">, entry: number): boolean =>
  block.columns.length > 0 && entry < block.columns[0]!.first;

/** Build the value dialog's model from `block` (nested, unflattened) and what was pressed (`ask`). */
export function buildValueDialog(block: ValuesBlock, ask: DialogAsk, item = "item"): ValueDialogModel {
  const keys = writeKeys(block.writes);
  if (ask.kind === "file") return buildFileDialog(block, ask, keys);
  if (ask.side !== undefined) return buildParamDialog(block, ask, keys);
  return buildNameDialog(block, ask, item, keys);
}

function buildFileDialog(block: ValuesBlock, ask: Extract<DialogAsk, { kind: "file" }>, keys: ReadonlyMap<ValueWrite, string>): ValueDialogModel {
  const targetKey = ask.file.file.key;
  const entries: DialogEntry[] = [];
  const beforeLabel = block.before?.label ?? "Before";

  // Values standing before the first column holding this file (unless overridden by a pre-column write).
  const earlyByRow = new Set(
    block.writes.filter((w) => beforeFirst(block, w.entry)).map((w) => rowKey(w)),
  );
  for (const held of block.before?.values ?? []) {
    if (held.value.type !== "file" || held.value.file.key !== targetKey) continue;
    if (earlyByRow.has(rowKey(held))) continue;
    entries.push({
      key: `${BEFORE}\n${rowKey(held)}`,
      step: beforeLabel,
      role: `held as ${held.name}`,
      at: undefined,
      value: held.value,
      before: undefined,
      expression: undefined,
      name: held.name,
      local: held.local,
      side: undefined,
    });
  }
  // A name that held it from before what the block holds, where `before` doesn't say so (a trace's changes hand no
  // `before`): its first write's `before` holds the file. A parameter holds only inside its column, so never one.
  const handed = new Set((block.before?.values ?? []).map((held) => rowKey(held)));
  const firstOf = new Map<string, ValueWrite>();
  for (const write of block.writes) if (write.side === undefined && !firstOf.has(rowKey(write))) firstOf.set(rowKey(write), write);
  for (const [row, write] of firstOf) {
    if (handed.has(row) || write.before?.type !== "file" || write.before.file.key !== targetKey) continue;
    entries.push({
      key: `${BEFORE}\n${row}`,
      step: beforeLabel,
      role: `held as ${write.name}`,
      at: undefined,
      value: write.before,
      before: undefined,
      expression: undefined,
      name: write.name,
      local: write.local,
      side: undefined,
    });
  }

  for (const write of block.writes) {
    if (write.after?.type !== "file" || write.after.file.key !== targetKey) continue;
    entries.push({
      key: keys.get(write)!,
      step: placeOf(block, write.entry).fullLabel,
      role: standingRole(write),
      at: write.at,
      value: write.after,
      before: write.before,
      expression: write.expression,
      name: write.name,
      local: write.local,
      side: write.side,
      write,
    });
  }

  // Fallback when clicked from a `before` chip whose setting write slid out of the window.
  if (entries.length === 0) {
    const write = ask.write !== undefined && ask.write !== BEFORE ? ask.write : undefined;
    entries.push({
      key: `file\n${targetKey}`,
      step: beforeLabel,
      role: null,
      at: undefined,
      value: ask.file,
      before: undefined,
      expression: undefined,
      name: write?.name ?? ask.file.opens.label,
      local: write?.local,
      side: write?.side,
    });
  }

  // A chip in a write's `before` stands for what held the file until then: the last holding at or before it.
  const pressed = ask.write === BEFORE || ask.write === undefined ? ask.write : ask.fromBefore === true ? undefined : ask.write;
  const until = ask.write !== BEFORE && ask.write !== undefined && ask.fromBefore === true ? ask.write.entry : ask.until;
  const picked = pickedOf(entries, pressed, until);

  return {
    title: ask.file.opens.label,
    tag: ask.file.tag,
    subtitle: ask.file.file.path,
    kind: "stands",
    listHeading: "Where it stands",
    entries,
    picked,
  };
}

function buildParamDialog(block: ValuesBlock, ask: Extract<DialogAsk, { kind: "name" }>, keys: ReadonlyMap<ValueWrite, string>): ValueDialogModel {
  const side = ask.side!;
  const subtitle = side === "in" ? "Passed in" : "Came back";
  const pressed = ask.write !== undefined && ask.write !== BEFORE ? ask.write : undefined;
  const place = pressed === undefined ? null : placeOf(block, pressed.entry);

  // If pressed on a parameter inside a loop's pass (with multiple passes), list the same parameter at each pass of that loop.
  if (place !== null && place.step !== null && place.pass !== null && (place.step.passes?.length ?? 0) > 1) {
    const loop = place.step;
    const rows = stepRows(block);
    const loopRow = rows.find((r) => r.column === loop)!;
    const passes = passRows(loopRow, block.window);
    const entries: DialogEntry[] = [];
    for (const pass of passes) {
      const head = passHead(pass.pass!, pass.column);
      const passLabel = [head.said, head.label].filter((part) => part !== null).join(" ");
      for (const write of block.writes) {
        if (write.name !== ask.name || write.side !== side) continue;
        if (!holds(pass.column, write.entry)) continue;
        entries.push({
          key: keys.get(write)!,
          step: passLabel,
          role: null,
          at: write.at,
          value: write.after,
          before: write.before,
          expression: write.expression,
          name: write.name,
          local: write.local,
          side: write.side,
          write,
        });
      }
    }
    const picked = pickedOf(entries, pressed);
    return {
      title: ask.name,
      tag: undefined,
      subtitle,
      kind: "passes",
      listHeading: `At each pass of ${labelOrPass(loop)}`,
      entries,
      picked,
    };
  }

  // Parameter of a non-loop step (or single-pass loop, or loop's own entry): only writes of that step, or all writes when opened without a specific write (e.g. Grid row name).
  const matching = block.writes.filter((write) => {
    if (write.name !== ask.name || write.side !== side) return false;
    if (place?.step === null || place === null) return true;
    return holds(place.step, write.entry);
  });

  // When opened without a specific write (e.g. from Grid row header) and every matching write is in passes of one loop, group as passes of that loop.
  const loops = new Set(matching.map((w) => placeOf(block, w.entry).step).filter((c): c is ValueColumn => c !== null && (c.passes?.length ?? 0) > 1));
  const oneLoop = pressed === undefined && loops.size === 1 && matching.every((w) => placeOf(block, w.entry).pass !== null) ? [...loops][0]! : null;

  const entries: DialogEntry[] = matching.map((write) => {
    const p = placeOf(block, write.entry);
    return {
      key: keys.get(write)!,
      step: oneLoop !== null && p.passLabel !== null ? p.passLabel : p.fullLabel,
      role: null,
      at: write.at,
      value: write.after,
      before: write.before,
      expression: write.expression,
      name: write.name,
      local: write.local,
      side: write.side,
      write,
    };
  });
  const picked = pickedOf(entries, pressed, ask.until);
  return {
    title: ask.name,
    tag: undefined,
    subtitle,
    kind: oneLoop !== null ? "passes" : "writes",
    listHeading: oneLoop !== null ? `At each pass of ${labelOrPass(oneLoop)}` : "Every write",
    entries,
    picked,
  };
}

function buildNameDialog(block: ValuesBlock, ask: Extract<DialogAsk, { kind: "name" }>, item: string, keys: ReadonlyMap<ValueWrite, string>): ValueDialogModel {
  const matches = (name: string, local: string | undefined, side: WriteSide | undefined): boolean => {
    if (side !== undefined || local !== ask.local) return false;
    return ask.list === true ? listEntry(name)?.base === ask.name : name === ask.name;
  };
  const entries: DialogEntry[] = [];
  const beforeLabel = block.before?.label ?? "Before";
  const earlyRows = new Set(
    block.writes.filter((w) => beforeFirst(block, w.entry) && matches(w.name, w.local, w.side)).map((w) => rowKey(w)),
  );
  for (const held of block.before?.values ?? []) {
    if (!matches(held.name, held.local, undefined)) continue;
    if (earlyRows.has(rowKey(held))) continue;
    const idx = ask.list === true ? listEntry(held.name)?.at : undefined;
    entries.push({
      key: `${BEFORE}\n${rowKey(held)}`,
      step: idx === undefined ? beforeLabel : `[${idx}] · ${beforeLabel}`,
      role: null,
      at: undefined,
      value: held.value,
      before: undefined,
      expression: undefined,
      name: held.name,
      local: held.local,
      side: undefined,
    });
  }
  for (const write of block.writes) {
    if (!matches(write.name, write.local, write.side)) continue;
    const idx = ask.list === true ? listEntry(write.name)?.at : undefined;
    const where = placeOf(block, write.entry).fullLabel;
    entries.push({
      key: keys.get(write)!,
      step: idx === undefined ? where : `[${idx}] · ${where}`,
      role: null,
      at: write.at,
      value: write.after,
      before: write.before,
      expression: write.expression,
      name: write.name,
      local: write.local,
      side: undefined,
      write,
    });
  }

  const picked = pickedOf(entries, ask.write, ask.until);

  return {
    title: ask.name,
    tag: undefined,
    subtitle: ask.local ?? `Set in the ${item}`,
    kind: "writes",
    listHeading: "Every write",
    entries,
    picked,
  };
}

/**
 * What a link from outside the block opens (#2973, for #2972; ruled on a Fable consult, 2026-12-15): the item's own
 * name `name`, which the block's `open` key holds, at its write in the step `step` (the `pick` key's value) where that
 * step holds one, else its latest write, else what stood before the first column. Only the item's own: a name with no
 * `side` and no `local` line. `null` where the block holds no such name, and the dialog stays shut.
 */
export function askOfOpen(block: ValuesBlock, name: string, step: string | null): DialogAsk | null {
  const own = (one: { name: string; side?: WriteSide | undefined; local?: string | undefined }) => one.name === name && one.side === undefined && one.local === undefined;
  const writes = block.writes.filter(own);
  const stood = block.before?.values.some(own) === true;
  if (writes.length === 0 && !stood) return null;
  const open = step === null ? null : openRow(stepRows(block), step, block.window);
  const column = open === null ? null : (open.pass ?? open.step).column;
  const there = column === null ? undefined : writes.filter((write) => holds(column, write.entry)).at(-1);
  const write = there ?? writes.at(-1);
  return { kind: "name", name, write: write ?? BEFORE };
}

/** Find the loose file `file.follows` inside `block`, if any write or `before` entry holds it (*Compare with before*). */
export function followedInBlock(block: Pick<ValuesBlock, "writes" | "before">, file: LooseFile): LooseFile | null {
  const target = file.follows;
  if (target === undefined) return null;
  for (const held of block.before?.values ?? []) {
    if (held.value.type === "file" && held.value.file.key === target) return held.value.file;
  }
  for (const write of block.writes) {
    if (write.before?.type === "file" && write.before.file.key === target) return write.before.file;
    if (write.after?.type === "file" && write.after.file.key === target) return write.after.file;
  }
  return null;
}
