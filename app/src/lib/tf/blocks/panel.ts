/**
 * A panel (#2972): what the shell adds to the block it holds. A panel with no link of its own around the inline copy of
 * the model's dialog picture, which shares its file `key`, offers *Larger*, which opens the dialog. One whose block is cut
 * offers it too, and shows the block over the whole window (#3017).
 */
import type { Attachment } from "svelte/attachments";

import type { ViewBlock } from "../../ipc/entity";

/** Whether `block`, a panel's, is or stacks the inline copy of the dialog picture keyed `key` (`null`: no dialog). */
export function modelCopy(block: ViewBlock, key: string | null): boolean {
  if (key === null) return false;
  if (block.type === "picture") return block.dialog === undefined && block.file.key === key;
  return block.type === "stack" && block.blocks.some((inner) => modelCopy(inner, key));
}

/**
 * Whether `block`, a panel's, is or directly stacks one the styles hold at a height it may outgrow (`.tf-held`): a call
 * tree. It says only that *Larger* may come, so its room is there before it; whether it comes is measured ({@link cutIn}).
 */
export function mayBeHeld(block: ViewBlock): boolean {
  return (block.type === "stack" ? block.blocks : [block]).some((one) => one.type === "call_tree");
}

/** What a panel's {@link PlaceInPanel} is under in the context of what it holds. */
export const PLACE_IN_PANEL = Symbol("the block's place in its panel");
/** Where the block would stand in its panel while it is drawn large: the panel's box, and the block's top in the window. `null` while it stands there. */
export type PlaceInPanel = () => { box: HTMLElement; top: () => number } | null;

/** Each of a view's `panels` by its key, which an entry of history names the large one by: its heading, and from the second of one heading on, which it is. */
export function panelKeys(panels: readonly Extract<ViewBlock, { type: "panel" }>[]): Map<ViewBlock, string> {
  const of = new Map<string, number>();
  return new Map(
    panels.map((panel) => {
      const nth = (of.get(panel.heading) ?? 0) + 1;
      of.set(panel.heading, nth);
      return [panel, nth === 1 ? panel.heading : `${panel.heading}\n${nth}`];
    }),
  );
}

/** Whether `el` scrolls what it holds up and down inside its own box. */
const holds = (el: Element): boolean => /^(auto|scroll)$/.test(getComputedStyle(el).overflowY);

/**
 * Measures whether a block in the panel's box it is put on is cut: taller than the box the shell holds it at, so it scrolls
 * inside. `said` hears the cut block's element, or `null`, as the box is first laid out and whenever that may have changed:
 * a block's box changed size, or a block that is held gained or lost rows. The browser tells the first before it paints,
 * so nothing is laid out for it twice. A box that holds nothing, its block drawn elsewhere, says nothing.
 */
export function cutIn(said: (cut: HTMLElement | null) => void): Attachment<HTMLElement> {
  return (box) => {
    if (typeof ResizeObserver === "undefined") return;
    let blocks: HTMLElement[] = [];
    let held: HTMLElement[] = [];
    const read = () => {
      if (blocks.length > 0) said(held.find((one) => one.scrollHeight > one.clientHeight) ?? null);
    };
    const sized = new ResizeObserver(() => {
      held = blocks.filter(holds);
      read();
    });
    /** The panel's block, or each of a stack's (#3014), as drawn now. */
    const find = () => {
      const now = [...box.querySelectorAll<HTMLElement>(":scope > :not(.tf-bpanel-part), :scope > .tf-bpanel-part > *")];
      if (now.length === blocks.length && now.every((one, n) => one === blocks[n])) return false;
      sized.disconnect();
      blocks = now;
      held = [];
      for (const one of blocks) sized.observe(one);
      return true;
    };
    const changed = new MutationObserver(() => {
      if (!find() && held.length > 0) read();
    });
    changed.observe(box, { childList: true, subtree: true });
    find();
    return () => {
      sized.disconnect();
      changed.disconnect();
    };
  };
}
