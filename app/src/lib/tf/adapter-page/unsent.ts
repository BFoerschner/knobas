/**
 * A page's writes, until knobas sends them (#2726): a page's action targets an item or the page's address, and goes
 * through the write queue with an echo on its row (spec #2719, *Writes from a page*; #2748, #2749). Until then each
 * write the adapter draws is drawn disabled with the reason, as ADR-0020 rule 4 draws a write the reader cannot take,
 * rather than a button that does nothing when pressed. A reason the adapter gave stands.
 */
import type { SourceView, ViewAction, ViewBlock } from "../../ipc/entity";

export const NOT_SENT = "knobas does not send a page's writes yet.";

/**
 * Why a write on a view drawn from the mirror waits (#2738, ADR-0042): the view is as of the last sync, and nothing is
 * offered on it until the source's own answer lands.
 */
export const FROM_SYNC = "Drawn from the last sync: this waits for the source's answer.";

/** `view` with every write it offers drawn disabled with `reason`, where the adapter gave none. */
function held(view: SourceView, reason: string): SourceView {
  const hold = (actions: ViewAction[]) => actions.map((action) => (action.disabled === null ? { ...action, disabled: reason } : action));
  const holdBlock = (block: ViewBlock): ViewBlock =>
    block.type === "page_head" || block.type === "actions" ? { ...block, actions: hold(block.actions) } : block;
  return {
    ...view,
    actions: hold(view.actions),
    sections: view.sections.map((section) => ({ ...section, blocks: section.blocks.map(holdBlock) })),
  };
}

/** `view` with every write it offers drawn disabled, saying knobas does not send it yet. */
export function unsent(view: SourceView): SourceView {
  return held(view, NOT_SENT);
}

/** `view`, drawn from the mirror, with every write it offers drawn disabled until the source answers (#2738). */
export function fromSync(view: SourceView): SourceView {
  return held(view, FROM_SYNC);
}
