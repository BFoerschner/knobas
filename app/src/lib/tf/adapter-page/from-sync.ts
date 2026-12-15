/**
 * What an adapter page drew from the mirror offers no write (#2738, ADR-0042): the view is as of the last sync, so every
 * write it offers, on the head, in an actions block, on a note or a problem block (#2793), on a table's row (#2748), in a settings block, a
 * form (#2872) or as a diff's line comments, wherever an arrangement holds it (#2731), is held until the source's own answer lands. A reason
 * the adapter gave stands. Nor does it say a search found nothing: a table's no-match line waits for the source too
 * (#2770).
 *
 * The rule names every block (#2789): a new block type fails the type check in {@link holdBlock} until it is named,
 * and `from-sync.test.ts` fails until {@link BLOCKS_WITH_WRITES} is the set of blocks the generated types give a write,
 * the same set the source crate's `View::refuse_writes` holds.
 */
import type { FormAction, SourceView, ViewAction, ViewBlock } from "../../ipc/entity";
import { mapBlocks } from "../blocks/arrange";

/** Why a write on a view drawn from the mirror waits. */
export const FROM_SYNC = "Drawn from the last sync: this waits for the source's answer.";

/** The blocks that carry a write, each held by {@link holdBlock}. */
export const BLOCKS_WITH_WRITES = ["page_head", "actions", "note", "problem", "table", "settings", "diff", "form"] as const;

/** `view`, drawn from the mirror, with every write it offers drawn disabled until the source answers. */
export function fromSync(view: SourceView): SourceView {
  return {
    ...view,
    actions: hold(view.actions),
    sections: view.sections.map((section) => ({ ...section, blocks: section.blocks.map((block) => mapBlocks(block, holdBlock)) })),
  };
}

function hold(actions: ViewAction[]): ViewAction[] {
  return actions.map((action) => (action.disabled === null ? { ...action, disabled: FROM_SYNC } : action));
}

/** A form's action held as {@link hold} holds a view's: a reason the adapter gave stands. */
function holdOne(action: FormAction): FormAction {
  return action.disabled === undefined ? { ...action, disabled: FROM_SYNC } : action;
}

/** `block` with its own writes held; what it arranges is walked by `mapBlocks`. */
function holdBlock(block: ViewBlock): ViewBlock {
  switch (block.type) {
    case "page_head":
    case "actions":
    case "note":
    case "problem":
      return { ...block, actions: hold(block.actions) };
    // A table's no-match line says the source searched the whole range (user story 33), which a draw from the mirror has
    // not: it draws the table's empty line until the source's answer lands (#2770).
    case "table":
      return { ...block, no_match: null, rows: block.rows.map((row) => (row.actions === undefined ? row : { ...row, actions: hold(row.actions) })) };
    // A setting carries no reason to draw, so its values stop being editable, as `refuse_writes` draws a refused one.
    case "settings":
      return { ...block, values: block.values.map((value) => (value.editable ? { ...value, editable: false } : value)) };
    // A form's fields are drawn read-only and its *Save* and *Test* disabled with the reason (#2872): what the reader
    // would change is as of the last sync.
    case "form":
      return {
        ...block,
        fields: block.fields.map((field) => (field.read_only === true ? field : { ...field, read_only: true })),
        save: holdOne(block.save),
        ...(block.test === undefined ? {} : { test: holdOne(block.test) }),
      };
    // Line comments carry no reason either, so they are not offered until the source answers.
    case "diff":
      return block.commentable === null ? block : { ...block, commentable: null };
    // Every block with no write of its own, by name: a block that comes to carry one fails the type check here.
    case "facts":
    case "text":
    case "entities":
    case "log":
    case "tree":
    case "file":
    case "filters":
    // A chip opens an address; it writes nothing.
    case "timeline":
    // A step's press sets a view state (#2792): it writes nothing.
    case "steps":
    // A loose file is read on a press (#2842): it writes nothing.
    case "file_list":
    // A value says what was written, and a chip opens an address (#2862).
    case "values_by_step":
    // A mark's press sets a view state (#2866): it writes nothing.
    case "picture":
    // A row's press opens an address, and a branch is read on a press (#2982): it writes nothing.
    case "call_tree":
    // A lead says; a link opens an address (#2972): neither writes.
    case "lead":
    case "links":
    // What it arranges is walked on its own.
    case "columns":
    case "stack":
    case "side_panel":
    case "panel":
      return block;
    default:
      return unnamed(block);
  }
}

/** Unreachable while every block is named above: a new one is a type error here until it is. */
function unnamed(block: never): ViewBlock {
  return block;
}
