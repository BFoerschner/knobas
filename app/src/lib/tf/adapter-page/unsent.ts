/**
 * A page's writes that knobas cannot send yet (#2726, #2748): a page's action targets an item where the thing is one,
 * and otherwise the page address it was pressed on (spec #2719, *Writes from a page*). One with an item goes through
 * the write queue (`TfAdapterPage`'s `act`); one that would target the address (#2749) is drawn disabled with the reason
 * until then, as ADR-0020 rule 4 draws a write the reader cannot take, rather than a button that does nothing when
 * pressed. A reason the adapter gave stands.
 */
import type { SourceView, TableRow, ViewAction, ViewBlock } from "../../ipc/entity";

export const NOT_SENT = "knobas does not send a write to a page's address yet.";

/** `actions` with each that has no item, the action's own or else `entity`, drawn disabled. */
function hold(actions: readonly ViewAction[], entity: string | null = null): ViewAction[] {
  return actions.map((action) => (action.disabled === null && (action.entity ?? entity) === null ? { ...action, disabled: NOT_SENT } : action));
}

function holdRow(row: TableRow): TableRow {
  return row.actions === undefined || row.actions.length === 0 ? row : { ...row, actions: hold(row.actions, row.entity ?? null) };
}

function holdBlock(block: ViewBlock): ViewBlock {
  if (block.type === "page_head" || block.type === "actions") return { ...block, actions: hold(block.actions) };
  if (block.type === "table") return { ...block, rows: block.rows.map(holdRow) };
  return block;
}

/** `view` with every write that has no item to target drawn disabled, saying knobas does not send it yet. */
export function unsent(view: SourceView): SourceView {
  return {
    ...view,
    actions: hold(view.actions),
    sections: view.sections.map((section) => ({ ...section, blocks: section.blocks.map(holdBlock) })),
  };
}
