/**
 * Blocks that arrange others (spec #2719, #2731): columns, a stack and a side panel hold whole blocks of the one
 * vocabulary. Whatever walks a view's blocks (a write waiting for the source, a read landing over what is drawn) walks
 * what an arrangement holds through these, so no walk has to know each arrangement's shape.
 */
import type { ViewBlock } from "../../ipc/entity";

/** The blocks `block` arranges, in reading order: each column's, a stack's, a side panel's panel then its main block, a panel's one (#2972). */
export function arrangedIn(block: ViewBlock): ViewBlock[] {
  switch (block.type) {
    case "columns":
      return block.columns.map((column) => column.block);
    case "stack":
      return block.blocks;
    case "side_panel":
      return [block.panel, block.main];
    case "panel":
      return [block.block];
    // Every block that arranges none, by name (#2773): a block that comes to arrange others fails the type check here,
    // where `holdsNone` would otherwise let every walk skip what it holds.
    case "facts":
    case "text":
    case "entities":
    case "diff":
    case "log":
    case "settings":
    case "actions":
    case "tree":
    case "file":
    case "page_head":
    case "table":
    case "filters":
    case "note":
    case "timeline":
    case "steps":
    case "problem":
    case "file_list":
    case "values_by_step":
    case "picture":
    case "form":
    // A call tree's rows are its own, never blocks (#2982).
    case "call_tree":
    case "lead":
    case "links":
      return [];
    default:
      return holdsNone(block);
  }
}

/** Unreachable while every block is named above: a new one is a type error here until it is. */
function holdsNone(block: never): ViewBlock[] {
  void block;
  return [];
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
    case "panel":
      return { ...block, block: inner[0] ?? block.block };
    // A block that arranges none is as it is, each by name (#2773): a new arrangement fails the type check here too.
    default:
      return asItIs(block);
  }
}

/** The blocks that arrange none, as {@link arrangedIn} names them. */
type ArrangesNone = "facts" | "text" | "entities" | "diff" | "log" | "settings" | "actions" | "tree" | "file" | "page_head" | "table" | "filters" | "note" | "steps" | "problem" | "timeline" | "file_list" | "values_by_step" | "picture" | "form" | "call_tree" | "lead" | "links";

/** A block that arranges none, as it is; any other is a type error at the caller. */
function asItIs(block: Extract<ViewBlock, { type: ArrangesNone }>): ViewBlock {
  return block;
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
