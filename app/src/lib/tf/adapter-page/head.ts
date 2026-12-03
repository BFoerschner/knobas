/**
 * **A view's page head** (spec #2719, #2726, #2770): the first block of its first section, where `Source::page_view`
 * puts it. The Live control's place, the page's title and the view's own pace all read it here, so a view whose head is
 * not first has none for any of them, rather than one for some readers and not others. `knobas_sync::held_read`'s
 * `page_title` reads the same rule on the Rust side.
 */
import type { SourceView, ViewBlock } from "../../ipc/entity";

export type PageHead = Extract<ViewBlock, { type: "page_head" }>;

/** `view`'s page head, or `null` where its first block is none. */
export function pageHead(view: SourceView | null | undefined): PageHead | null {
  const first = view?.sections[0]?.blocks[0];
  return first?.type === "page_head" ? first : null;
}
