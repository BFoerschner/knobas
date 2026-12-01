/**
 * Blocks that arrange others (spec #2719, #2731): columns, a stack and a side panel hold whole blocks of the one
 * vocabulary. Whatever walks a view's blocks (a write waiting for the source, a read landing over what is drawn) walks
 * what an arrangement holds through these, so no walk has to know each arrangement's shape.
 */
import type { ViewBlock } from "../../ipc/entity";

/** The blocks `block` arranges, in reading order: each column's, a stack's, a side panel's panel then its main block. */
export function arrangedIn(block: ViewBlock): ViewBlock[] {
  switch (block.type) {
    case "columns":
      return block.columns.map((column) => column.block);
    case "stack":
      return block.blocks;
    case "side_panel":
      return [block.panel, block.main];
    default:
      return [];
  }
}

/** `block` holding `inner` in place of what it arranges, in {@link arrangedIn}'s order; any other block as it is. */
export function rearranged(block: ViewBlock, inner: readonly ViewBlock[]): ViewBlock {
  switch (block.type) {
    case "columns":
      return { ...block, columns: block.columns.map((column, n) => ({ ...column, block: inner[n] ?? column.block })) };
    case "stack":
      return { ...block, blocks: block.blocks.map((one, n) => inner[n] ?? one) };
    case "side_panel":
      return { ...block, panel: inner[0] ?? block.panel, main: inner[1] ?? block.main };
    default:
      return block;
  }
}

/** `block` with `f` applied to it and to every block it arranges, at any depth, innermost first. */
export function mapBlocks(block: ViewBlock, f: (block: ViewBlock) => ViewBlock): ViewBlock {
  const inner = arrangedIn(block);
  return f(inner.length === 0 ? block : rearranged(block, inner.map((one) => mapBlocks(one, f))));
}

/** `block` and every block it arranges, at any depth: each before the blocks it arranges, in reading order. */
export function everyBlock(block: ViewBlock): ViewBlock[] {
  return [block, ...arrangedIn(block).flatMap(everyBlock)];
}
