/**
 * What a *form* block (spec #2870, #2872; CONTEXT.md *form*) asks of the reader's edit, with no drawing: each field's
 * value as read and as edited, its mark, a number that doesn't parse, why *Save* can't be pressed, and the values a
 * queued *Save* carries. An edit is the reader's text for a field, by its id; a field edited back to its value as read
 * holds no edit. Every value is text, as *Save* hands it on: on/off as `"true"` or `"false"`.
 */
import type { FormField, FormKind, ViewBlock } from "../../ipc/entity";

export type FormBlock = Extract<ViewBlock, { type: "form" }>;

/** The reader's edits, by field id. */
export type Edits = ReadonlyMap<string, string>;

/** Field `kind`'s value as the source holds it, as text. */
export function readValue(kind: FormKind): string {
  return kind.type === "on_off" ? String(kind.value) : kind.value;
}

/** The value field `field` shows: the reader's edit, else its value as read. */
export function shownValue(field: FormField, edits: Edits): string {
  return edits.get(field.id) ?? readValue(field.kind);
}

/** Whether `text` is a number, as the source's check reads one: blank is none, and that is no error. */
export function isNumber(text: string): boolean {
  const trimmed = text.trim();
  return trimmed === "" || /^[+-]?(\d+\.?\d*|\.\d+)([eE][+-]?\d+)?$/.test(trimmed);
}

/** What the reader sees for `value` of `kind`: a choice's label, *on* or *off*, *nothing* for an empty text. */
export function sayValue(kind: FormKind, value: string): string {
  if (kind.type === "on_off") return value === "true" ? "on" : "off";
  if (kind.type === "choice") return kind.options.find((option) => option.value === value)?.label ?? value;
  return value === "" ? "nothing" : value;
}

/** The fields the reader changed, with their new values, in the form's order: what a queued *Save* carries by id. */
export function changedValues(fields: readonly FormField[], edits: Edits): [string, string][] {
  return fields.flatMap((field) => {
    const edit = edits.get(field.id);
    return field.read_only !== true && edit !== undefined && edit !== readValue(field.kind) ? [[field.id, edit] as [string, string]] : [];
  });
}

/** Field `field`'s mark, *was 25 → is 30*, while the reader changed it; `null` while it holds its value as read. */
export function markOf(field: FormField, edits: Edits): string | null {
  const edit = edits.get(field.id);
  const read = readValue(field.kind);
  if (edit === undefined || edit === read) return null;
  return `was ${sayValue(field.kind, read)} → is ${sayValue(field.kind, edit)}`;
}

/** Why field `field` holds what can't be saved, said under it: a number that doesn't parse. `null` for none. */
export function fieldProblem(field: FormField, edits: Edits): string | null {
  return field.kind.type === "number" && !isNumber(shownValue(field, edits)) ? "Not a number." : null;
}

/** Why *Save* can't be pressed now, in a line beside it; `null` while it can. */
export function saveBlocked(block: FormBlock, edits: Edits): string | null {
  if (block.save.disabled !== undefined) return block.save.disabled;
  const bad = block.fields.find((field) => fieldProblem(field, edits) !== null);
  if (bad !== undefined) return `${bad.label} is not a number.`;
  if (changedValues(block.fields, edits).length === 0) return "Change a field to save.";
  return null;
}

/**
 * What field `field` says changed on the source under the reader's edit (#2873): *Now 30 on the source*, where the
 * value read now is no longer `began`, the value read when the edit began. `null` while it holds no edit, and while the
 * source still holds what the edit began from.
 */
export function sourceChange(field: FormField, edits: Edits, began: Edits): string | null {
  const from = began.get(field.id);
  const read = readValue(field.kind);
  if (!edits.has(field.id) || from === undefined || from === read) return null;
  return `Now ${sayValue(field.kind, read)} on the source`;
}

/**
 * `began` kept for the edits `edits` holds, with the value `fields` read now for an edit that has none yet: what each
 * edit began from, which {@link sourceChange} reads.
 */
export function keptBegan(fields: readonly FormField[], edits: Edits, began: Edits): Map<string, string> {
  const kept = new Map<string, string>();
  for (const field of fields) if (edits.has(field.id)) kept.set(field.id, began.get(field.id) ?? readValue(field.kind));
  return kept;
}

/**
 * `edits` with each that holds its field's value as read dropped, and each of a field the form no longer draws: what a
 * read that lands leaves of the reader's edit, so a field a save brought to the value typed loses its mark.
 */
export function keptEdits(fields: readonly FormField[], edits: Edits): Map<string, string> {
  const kept = new Map<string, string>();
  for (const field of fields) {
    const edit = edits.get(field.id);
    if (edit !== undefined && edit !== readValue(field.kind)) kept.set(field.id, edit);
  }
  return kept;
}
