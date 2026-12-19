/**
 * What a *form* block (spec #2870, #2872; CONTEXT.md *form*) asks of the reader's edit, with no drawing: each field's
 * value as read and as edited, its mark, a number that doesn't parse, why *Save* can't be pressed, and the values a
 * queued *Save* carries. An edit is the reader's text for a field, by its id; a field edited back to its value as read
 * holds no edit. Every value is text, as *Save* hands it on: on/off as `"true"` or `"false"`. *Test* (#2874) is sent
 * directly with every field, as read and as edited, and its answer is drawn beside the form in its tone.
 *
 * A **secret** field (#2875) holds no value as read, only whether one is set: its value as read is empty, so a secret
 * left empty holds no edit and is unchanged. A typed one is marked *changed*, never with a value; it is no value of a
 * queued *Save*, and while one is typed *Save* goes directly ({@link secretChanged}), as a direct write.
 *
 * A **loose-file** field (spec #2879, #2883) holds a loose file: its value as read is its loose file's key, and its edit is
 * the reader's text, which the form keeps only while it differs from the bytes as read in the set picked
 * (`loose-field.ts`), so an edit to nothing is one too. Edited, it is marked *changed*, never a value of a queued *Save*,
 * and *Save* goes directly ({@link looseChanged}) with it as bytes; left alone it is handed back as read.
 */
import type { DirectField, FormField, FormKind, FormProposal, Tone, ViewBlock } from "../../ipc/entity";
import type { DirectReply } from "../../ipc/sources";
import { ipcErrorMessage } from "../../ipc";
import { actionName } from "../../detail/view/actions";
import { base64Of } from "./loose-field";

export type FormBlock = Extract<ViewBlock, { type: "form" }>;

/** The reader's edits, by field id. */
export type Edits = ReadonlyMap<string, string>;

/**
 * Whether field `kind` holds no value as text (#2875, #2883): a secret, whose value the source never hands, and a loose
 * file, whose bytes are read apart. Neither is a value of a queued *Save*, and each is marked *changed* with no value.
 */
export function holdsNoValue(kind: FormKind): kind is Extract<FormKind, { type: "secret" | "loose_file" }> {
  return kind.type === "secret" || kind.type === "loose_file";
}

/** Field `kind`'s value as the source holds it, as text; empty for one that {@link holdsNoValue}. */
export function readValue(kind: FormKind): string {
  if (holdsNoValue(kind)) return "";
  return kind.type === "on_off" ? String(kind.value) : kind.value;
}

/** Field `kind`'s proposed value as text (#3019); `null` where the adapter proposed none or for one that {@link holdsNoValue}. */
export function proposedValue(kind: FormKind): string | null {
  if (holdsNoValue(kind) || kind.proposed === undefined) return null;
  return kind.type === "on_off" ? String(kind.proposed) : kind.proposed;
}

/**
 * The initial edits a form's proposed values make (#3019): each editable field whose `proposed` differs from its value
 * as read, standing as if the reader had typed it. Read-only fields and fields with no value (`secret`, `loose_file`)
 * are never proposed.
 */
export function proposedEdits(fields: readonly FormField[]): Map<string, string> {
  const map = new Map<string, string>();
  for (const field of fields) {
    if (field.read_only === true) continue;
    const proposed = proposedValue(field.kind);
    if (proposed !== null && proposed !== readValue(field.kind)) map.set(field.id, proposed);
  }
  return map;
}

/**
 * The line drawn over a form that carries a proposal (#3019): the adapter's words naming where the values come from,
 * followed by *Nothing is saved yet.*, adding a period only when the adapter's words don't already end a sentence.
 */
export function proposalLine(proposal: FormProposal): string {
  const from = proposal.from.trim();
  const ended = /[.!?]$/.test(from) ? from : `${from}.`;
  return `${ended} Nothing is saved yet.`;
}

/**
 * The sentence naming secret fields the proposed version had differently that cannot be proposed (#3019), resolved to
 * their labels in `fields`; `null` where `unchanged_secrets` is empty or absent.
 */
export function unchangedSecretsLine(fields: readonly FormField[], proposal: FormProposal): string | null {
  const ids = proposal.unchanged_secrets ?? [];
  if (ids.length === 0) return null;
  const byId = new Map(fields.map((field) => [field.id, field.label]));
  const labels = ids.map((id) => byId.get(id) ?? id);
  const verb = labels.length === 1 ? "stays as it is" : "stay as they are";
  return `${spokenList(labels)} differed in this version and ${verb}.`;
}

/** What field `kind` reads as on the source, which a change under an edit is told by: a secret's is whether it is set. */
function readState(kind: FormKind): string {
  if (kind.type === "loose_file") return kind.file.key;
  return kind.type === "secret" ? String(kind.set) : readValue(kind);
}

/** Whether `field` holds the reader's edit: a loose file's any edit the form kept (#2883), else one off its value as read. */
function edited(field: FormField, edits: Edits): boolean {
  const edit = edits.get(field.id);
  return edit !== undefined && (field.kind.type === "loose_file" || edit !== readValue(field.kind));
}

/** Whether the reader typed a secret into a field they may change (#2875): a *Save* then goes as a direct write. */
export function secretChanged(fields: readonly FormField[], edits: Edits): boolean {
  return fields.some((field) => field.kind.type === "secret" && field.read_only !== true && (edits.get(field.id) ?? "") !== "");
}

/** Whether the reader edited a loose file (#2883): a *Save* then goes as a direct write, as a changed secret's does. */
export function looseChanged(fields: readonly FormField[], edits: Edits): boolean {
  return fields.some((field) => field.kind.type === "loose_file" && field.read_only !== true && edits.has(field.id));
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

/**
 * The fields the reader changed, with their new values, in the form's order: what a queued *Save* carries by id. A
 * secret is never among them: one typed is sent directly ({@link directFields}).
 */
export function changedValues(fields: readonly FormField[], edits: Edits): [string, string][] {
  return fields.flatMap((field) => {
    const edit = edits.get(field.id);
    return field.read_only !== true && !holdsNoValue(field.kind) && edit !== undefined && edit !== readValue(field.kind)
      ? [[field.id, edit] as [string, string]]
      : [];
  });
}

/**
 * The key a queued *Save*'s values as read go under (#2935, `knobas_source::READ_FIELD`): knobas's own, never a field's
 * id (battery clause 46).
 */
export const READ_FIELD = "knobas:read";

/**
 * The key a queued *Save*'s changed fields' labels go under (#2967, `knobas_source::LABELS_FIELD`): for the held panel
 * alone. The host drops it before any component's `write`.
 */
export const LABELS_FIELD = "knobas:labels";

/**
 * A write's values as read (#2935), its {@link READ_FIELD} read back by field id, as `WriteOp::values_as_read` reads
 * it: `null` where `fields` has no such key, or one that holds no JSON object of text (an array, a number among it).
 */
export function valuesAsRead(fields: Record<string, unknown> | undefined): Record<string, string> | null {
  return textById(fields, READ_FIELD);
}

/** A write's {@link LABELS_FIELD} read back the same way: `null` for a write queued before it carried them (#2967). */
export function labelsOf(fields: Record<string, unknown> | undefined): Record<string, string> | null {
  return textById(fields, LABELS_FIELD);
}

/** The text by field id that `fields` holds under knobas's own `key`, as one JSON object; `null` where it holds none. */
function textById(fields: Record<string, unknown> | undefined, key: string): Record<string, string> | null {
  const text = fields?.[key];
  if (typeof text !== "string") return null;
  let read: unknown;
  try {
    read = JSON.parse(text);
  } catch {
    return null;
  }
  if (read === null || typeof read !== "object" || Array.isArray(read)) return null;
  const entries = Object.entries(read as Record<string, unknown>);
  return entries.every(([, value]) => typeof value === "string") ? (Object.fromEntries(entries) as Record<string, string>) : null;
}

/**
 * What a queued *Save* carries (#2935): each changed field's new value by its id, and under {@link READ_FIELD} each one's
 * value as read, as one JSON object in the form's order, so the adapter can refuse where a changed field moved on the
 * source since. The value as read is the last read's, the one the reader saw beside their edit. Under
 * {@link LABELS_FIELD} go their labels, in the same shape, for the held panel. Nothing where nothing changed.
 */
export function queuedValues(fields: readonly FormField[], edits: Edits): Record<string, string> {
  const changed = changedValues(fields, edits);
  if (changed.length === 0) return {};
  const byId = new Map(fields.map((field) => [field.id, field]));
  const jsonById = (text: (field: FormField) => string): string => JSON.stringify(Object.fromEntries(changed.map(([id]) => [id, text(byId.get(id)!)])));
  return {
    ...Object.fromEntries(changed),
    [READ_FIELD]: jsonById((field) => readValue(field.kind)),
    [LABELS_FIELD]: jsonById((field) => field.label),
  };
}

/**
 * Field `field`'s mark in full, *was 25 → is 30*, while the reader changed it, and a secret's *changed*, with neither
 * value; `null` while it holds its value as read. The form draws the old side alone (#3032, `TfFieldSaid.svelte`), and
 * this is its title.
 */
export function markOf(field: FormField, edits: Edits): string | null {
  if (!edited(field, edits)) return null;
  const sides = markSides(field, edits);
  return sides === null ? "changed" : `was ${sides.was} → is ${sides.is}`;
}

/**
 * {@link markOf}'s two values, *25* and *30*, in the words the reader knows them by; `null` while the field holds its
 * value as read, and for a secret, whose mark names neither.
 */
export function markSides(field: FormField, edits: Edits): { was: string; is: string } | null {
  const edit = edits.get(field.id);
  const read = readValue(field.kind);
  if (edit === undefined || edit === read || holdsNoValue(field.kind)) return null;
  return { was: sayValue(field.kind, read), is: sayValue(field.kind, edit) };
}

/**
 * What the form's foot says of the reader's edit (#2907), as the mockup's status line does: how many values changed, and
 * that nothing is sent until *Save*; `null` while none did.
 */
export function changedLine(changed: number): string | null {
  if (changed === 0) return null;
  return `${changed} ${changed === 1 ? "value" : "values"} changed. Nothing is sent until you save.`;
}

/** The labels of the fields the reader changed, a typed secret's too, in the form's order (#2882). */
export function changedLabels(fields: readonly FormField[], edits: Edits): string[] {
  return fields.filter((field) => field.read_only !== true && markOf(field, edits) !== null).map((field) => field.label);
}

/** `words` as a reader says a list of them: *status*, *status and note*, *status, note and Gate code*. */
function spokenList(words: readonly string[]): string {
  return words.length < 2 ? words.join("") : `${words.slice(0, -1).join(", ")} and ${words[words.length - 1]}`;
}

/**
 * What *Save* asks once on the press (spec #2879, #2882): the adapter's sentence head completed with the changed fields
 * by their labels, *Recover transfer 4711 with changes to status?*, or the head alone where none changed; `null` where
 * *Save* carries no ask, which asks nothing, as in slice 5.
 */
export function askOf(block: FormBlock, edits: Edits): string | null {
  const head = block.save.ask;
  if (head === undefined) return null;
  const labels = changedLabels(block.fields, edits);
  return labels.length === 0 ? `${head}?` : `${head} with changes to ${spokenList(labels)}?`;
}

/** Why field `field` holds what can't be saved, said under it: a number that doesn't parse. `null` for none. */
export function fieldProblem(field: FormField, edits: Edits): string | null {
  return field.kind.type === "number" && !isNumber(shownValue(field, edits)) ? "Not a number." : null;
}

/** Why the form's values can't be sent, *Speed limit is not a number.*, by the first field whose number doesn't parse. */
function numberProblem(block: FormBlock, edits: Edits): string | null {
  const bad = block.fields.find((field) => fieldProblem(field, edits) !== null);
  return bad === undefined ? null : `${bad.label} is not a number.`;
}

/**
 * Why *Save* can't be pressed now, in a line beside it; `null` while it can. `loose` is why a loose file's edit can't be
 * written back (#2883), a character its set can't hold, named by the form, which holds the sets picked.
 */
export function saveBlocked(block: FormBlock, edits: Edits, loose: string | null = null): string | null {
  if (block.save.disabled !== undefined) return block.save.disabled;
  const bad = numberProblem(block, edits);
  if (bad !== null) return bad;
  if (loose !== null) return loose;
  if (changedValues(block.fields, edits).length === 0 && !secretChanged(block.fields, edits) && !looseChanged(block.fields, edits)) return "Change a field to save.";
  return null;
}

/**
 * What field `field` says changed on the source under the reader's edit (#2873): *Now 30 on the source*, where the
 * value read now is no longer `began`, the value read when the edit began; a secret says *Changed on the source*, with
 * no value, where whether one is set changed (#2875). `null` while it holds no edit, and while the source still holds
 * what the edit began from.
 */
export function sourceChange(field: FormField, edits: Edits, began: Edits): string | null {
  if (!movedUnder(field, edits, began)) return null;
  // A loose file's key moved under the edit (#2883): the source wrote the file again.
  if (field.kind.type === "loose_file") return "Written again on the source";
  const value = sourceValue(field, edits, began);
  return value === null ? "Changed on the source" : `Now ${value} on the source`;
}

/** The value {@link sourceChange} names, which the form cuts where its room is short (#3032); `null` where it names none. */
export function sourceValue(field: FormField, edits: Edits, began: Edits): string | null {
  return movedUnder(field, edits, began) && !holdsNoValue(field.kind) ? sayValue(field.kind, readValue(field.kind)) : null;
}

/** Whether the source holds something else now than when the reader's edit of `field` began. */
function movedUnder(field: FormField, edits: Edits, began: Edits): boolean {
  const from = began.get(field.id);
  return edits.has(field.id) && from !== undefined && from !== readState(field.kind);
}

/**
 * `began` kept for the edits `edits` holds, with the value `fields` read now for an edit that has none yet: what each
 * edit began from, which {@link sourceChange} reads.
 */
export function keptBegan(fields: readonly FormField[], edits: Edits, began: Edits): Map<string, string> {
  const kept = new Map<string, string>();
  for (const field of fields) if (edits.has(field.id)) kept.set(field.id, began.get(field.id) ?? readState(field.kind));
  return kept;
}

/**
 * `edits` with each that holds its field's value as read dropped, and each of a field the form no longer draws: what a
 * read that lands leaves of the reader's edit, so a field a save brought to the value typed loses its mark.
 */
export function keptEdits(fields: readonly FormField[], edits: Edits): Map<string, string> {
  const kept = new Map<string, string>();
  for (const field of fields) if (edited(field, edits)) kept.set(field.id, edits.get(field.id)!);
  return kept;
}

/**
 * Every field of the form as a direct action carries it (#2874): its id, its value as read, and its value as edited,
 * the value as read where the reader left it or can't edit it. A secret (#2875) carries whether one is set and the
 * value the reader typed, `null` where they typed none: one they didn't type is never sent. A loose file (#2883) carries
 * its key as read and `bytesOf` its bytes as edited, in base64: the edit written in the set picked, or the bytes as
 * read where it holds none, `null` where they were never read whole.
 */
export function directFields(fields: readonly FormField[], edits: Edits, bytesOf: (field: FormField) => Uint8Array | null = () => null): DirectField[] {
  return fields.map((field): DirectField => {
    if (field.kind.type === "loose_file") {
      const bytes = bytesOf(field);
      return { kind: "bytes", id: field.id, read: field.kind.file.key, edited: bytes === null ? null : base64Of(bytes) };
    }
    if (field.kind.type === "secret") {
      const typed = field.read_only === true ? "" : (edits.get(field.id) ?? "");
      return { kind: "secret", id: field.id, set: field.kind.set, edited: typed === "" ? null : typed };
    }
    const read = readValue(field.kind);
    return { kind: "plain", id: field.id, read, edited: field.read_only === true ? read : shownValue(field, edits) };
  });
}

/**
 * {@link directFields} with each secret's value left out, only whether one was typed: what tells that the values *Test*
 * sends changed, kept as a string with no secret in it.
 */
export function directShape(fields: readonly FormField[], edits: Edits): string {
  // A loose file's text as typed, never its bytes: they are written only when the action is sent.
  return JSON.stringify(
    directFields(fields, edits).map((field) => (field.kind === "secret" ? { ...field, edited: field.edited !== null } : field.kind === "bytes" ? { ...field, edited: edits.get(field.id) ?? null } : field)),
  );
}

/** Why *Test* can't be pressed now, as its title says; `null` while it can, or where the form has no *Test*. */
export function testBlocked(block: FormBlock, edits: Edits): string | null {
  if (block.test === undefined) return null;
  if (block.test.disabled !== undefined) return block.test.disabled;
  return numberProblem(block, edits);
}

/** What a form draws beside itself, in its tone: what *Test* answered. */
export interface Said {
  tone: Tone;
  text: string;
}

/** What follows a direct *Save* that asks (#2882), in its dialog's body under the question. */
export const DIRECT_FOLLOWS = "It goes straight to the source, once, and is never queued. Your changes stay here until it answers.";

/** What the form says while *Test* is out (#2874), where its answer will stand. */
export const TESTING: Said = { tone: "muted", text: "Testing…" };

/** What the form says while a *Save* that changes a secret is out (#2875), where *Test*'s answer stands. */
export const SAVING: Said = { tone: "muted", text: "Saving…" };

/**
 * The words a direct call's answer is said in, *Test*'s or a direct *Save*'s: what a done one with no line of the
 * source's says, what heads a refusal's reason, and what heads an error; and whether the call writes (a *Save* that
 * changes a secret, after which the page is read again) or only checks.
 */
export interface DirectWords {
  writes: boolean;
  done: string;
  refused: string;
  failed: string;
  /** What a call that got no answer says, in place of the source's words; absent: the source's. */
  unanswered?: string;
  /** What was not sent while the source is silent, after *so*: absent, *nothing was saved* (or *tested*). */
  unsent?: string;
}

/** *Test*'s words (#2874): it passed, *The test failed: <reason>*, *Could not test: <error>*. */
export const TEST_WORDS: DirectWords = { writes: false, done: "The test passed. Nothing was saved.", refused: "The test failed", failed: "Could not test" };

/** A direct *Save*'s words (#2875): *Saved.*, *Not saved: <reason>*, *Could not save: <error>*. */
export const SAVE_WORDS: DirectWords = { writes: true, done: "Saved.", refused: "Not saved", failed: "Could not save" };

/**
 * What the form says while a direct write by a button the adapter labelled `label` is out (#2882): *Saving…*, slice
 * 5's, where the adapter gave no label and the button reads the shell's *Save*, else the button's words as the adapter
 * wrote them, *Recover, sending…*, even where it wrote *Save* itself. The shell never inflects a source's words (the
 * design system's press rule, F-261): a source's own action keeps its button's words, as in *Add label backport, sent*.
 * The one thing taken off is a last *…*, which marks the button that asks first, not the act (#2961): a button
 * labelled *Recover…* says *Recover, sending…*.
 */
export function doingOf(label: string | undefined): Said {
  return label === undefined ? SAVING : { tone: "muted", text: `${actionName(label)}, sending…` };
}

/**
 * A direct write's words for a button the adapter labelled `label` (#2882), the label kept as the adapter wrote it, less
 * a last *…* (#2961): *Recover, done.*, *Recover refused: <reason>*, *Could not send Recover: <error>*, with no answer
 * that *Recover* may have gone through and is not sent again, and while the source is silent that *Recover* was not
 * sent. A button the adapter left unlabelled reads the shell's *Save*, said in {@link SAVE_WORDS}, slice 5's.
 */
export function directWordsOf(written: string | undefined): DirectWords {
  if (written === undefined) return SAVE_WORDS;
  const label = actionName(written);
  return {
    writes: true,
    done: `${label}, done.`,
    refused: `${label} refused`,
    failed: `Could not send ${label}`,
    unanswered: `No answer from the source: ${label} may have gone through, so it is not sent again.`,
    unsent: `${label} was not sent`,
  };
}

/**
 * What a direct call answered, as the form says it in `words`, where the mockup's status line stands: the source's line,
 * or `words.done` where it has none; a refusal's reason, in the error's tone; and that no answer came, which may have
 * been stored and is not sent again.
 */
export function saidOfReply(reply: DirectReply, words: DirectWords): Said {
  switch (reply.kind) {
    case "done":
      return reply.line ?? { tone: "ok", text: words.done };
    case "refused":
      return { tone: "err", text: `${words.refused}: ${reply.reason}` };
    case "unanswered":
      return { tone: "warn", text: words.unanswered ?? reply.message };
  }
}

/** A direct call the page refused before sending it (#2874), the source silent: its message says so and why, whole. */
export class NotSent extends Error {
  override name = "NotSent";
}

/** What the form says, in `words`, when a direct call was not sent ({@link NotSent}, its words whole) or failed (its error). */
export function saidOfFailure(error: unknown, words: DirectWords): Said {
  return { tone: "err", text: error instanceof NotSent ? error.message : `${words.failed}: ${ipcErrorMessage(error)}` };
}
