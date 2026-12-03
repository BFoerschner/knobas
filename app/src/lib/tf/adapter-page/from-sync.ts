/**
 * What an adapter page drew from the mirror offers no write (#2738, ADR-0042): the view is as of the last sync, so every
 * write it offers, on the head, in an actions block, on a note or on a table's row (#2748), wherever an arrangement holds
 * it (#2731), is drawn disabled until the source's own answer lands. A reason the adapter gave stands. Nor does it say
 * a search found nothing: a table's no-match line waits for the source too (#2770).
 */
import type { SourceView, ViewAction, ViewBlock } from "../../ipc/entity";
import { mapBlocks } from "../blocks/arrange";

/** Why a write on a view drawn from the mirror waits. */
export const FROM_SYNC = "Drawn from the last sync: this waits for the source's answer.";

/** `view`, drawn from the mirror, with every write it offers drawn disabled until the source answers. */
export function fromSync(view: SourceView): SourceView {
  const hold = (actions: ViewAction[]) => actions.map((action) => (action.disabled === null ? { ...action, disabled: FROM_SYNC } : action));
  const holdBlock = (block: ViewBlock): ViewBlock => {
    if (block.type === "page_head" || block.type === "actions" || block.type === "note") return { ...block, actions: hold(block.actions) };
    // A table's no-match line says the source searched the whole range (user story 33), which a draw from the mirror has
    // not: it draws the table's empty line until the source's answer lands (#2770).
    if (block.type === "table")
      return { ...block, no_match: null, rows: block.rows.map((row) => (row.actions === undefined ? row : { ...row, actions: hold(row.actions) })) };
    return block;
  };
  return {
    ...view,
    actions: hold(view.actions),
    sections: view.sections.map((section) => ({ ...section, blocks: section.blocks.map((block) => mapBlocks(block, holdBlock)) })),
  };
}
