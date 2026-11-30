/**
 * A page's writes, until knobas sends them (#2726): a page's action targets an item or the page's address, and goes
 * through the write queue with an echo on its row (spec #2719, *Writes from a page*; #2748, #2749). Until then each
 * write the adapter draws is drawn disabled with the reason, as ADR-0020 rule 4 draws a write the reader cannot take,
 * rather than a button that does nothing when pressed. A reason the adapter gave stands.
 */
import type { SourceView, ViewAction, ViewBlock } from "../../ipc/entity";

export const NOT_SENT = "knobas does not send a page's writes yet.";

function hold(actions: ViewAction[]): ViewAction[] {
  return actions.map((action) => (action.disabled === null ? { ...action, disabled: NOT_SENT } : action));
}

function holdBlock(block: ViewBlock): ViewBlock {
  if (block.type === "page_head" || block.type === "actions") return { ...block, actions: hold(block.actions) };
  return block;
}

/** `view` with every write it offers drawn disabled, saying knobas does not send it yet. */
export function unsent(view: SourceView): SourceView {
  return {
    ...view,
    actions: hold(view.actions),
    sections: view.sections.map((section) => ({ ...section, blocks: section.blocks.map(holdBlock) })),
  };
}
