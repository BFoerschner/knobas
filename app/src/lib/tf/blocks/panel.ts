/**
 * A panel (#2972): what the shell adds to the block it holds. A panel with no link of its own around the inline copy of
 * the model's dialog picture, which shares its file `key`, offers *Larger*, which opens the dialog.
 */
import type { ViewBlock } from "../../ipc/entity";

/** Whether `block`, a panel's, is or stacks the inline copy of the dialog picture keyed `key` (`null`: no dialog). */
export function modelCopy(block: ViewBlock, key: string | null): boolean {
  if (key === null) return false;
  if (block.type === "picture") return block.dialog === undefined && block.file.key === key;
  return block.type === "stack" && block.blocks.some((inner) => modelCopy(inner, key));
}
