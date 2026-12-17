/**
 * A call tree block's own logic (#2982): which rows it draws, which stand open as the reader jumps from row to row and
 * as the watch answers again, the branches it reads, and the keys that walk it.
 */
import { describe, expect, test } from "vitest";

import type { CallRow, Chip } from "../../ipc/entity";
import { EMPTY_TREE, childrenOf, foldedSubtree, isExpandable, landed, lineKey, marked, onKey, placed, reading, rowByKey, toggled, toRead, visible, wayTo, wayToPath, type Line, type TreeState } from "./call-tree";

const chip = (lane: string, key: string, count: number | null = null): Chip => ({ context: lane, name: "Move", count, path: count === null ? `transfer/${key}` : null });
const row = (key: string, more: Partial<CallRow> = {}): CallRow => ({ key, chip: chip(key.split("-")[0]!, key), ...more });

/**
 * The fixture's reefer three levels down, as `calls::tree` sends it: rail › feeder › reefer (here), the reefer's boxes a
 * group of 130 unsent, a sibling reefer unsent, a sibling feeder unsent.
 */
const reeferTree = (here = "reefer-2"): CallRow[] => [
  row("rail-1", {
    rows: [
      row("feeder-1", {
        rows: [
          row("reefer-2", { ...(here === "reefer-2" ? { here: true } : {}), rows: [{ key: "reefer-2/boxes", chip: chip("reefer", "boxes", 130), unsent: { count: 130 } }] }),
          row("reefer-3", { unsent: { count: 1 } }),
        ],
      }),
      row("feeder-2", { unsent: { count: 2 } }),
    ],
  }),
];

/** The same tree as the feeder's page sends it: the feeder `here`, its reefers sent with their own children unsent. */
const feederTree = (): CallRow[] => [
  row("rail-1", {
    rows: [
      row("feeder-1", {
        here: true,
        rows: [row("reefer-2", { unsent: { count: 1 } }), row("reefer-3", { unsent: { count: 1 } })],
      }),
      row("feeder-2", { unsent: { count: 2 } }),
    ],
  }),
];

const keysOf = (lines: readonly Line[]) => lines.map((line) => (line.kind === "row" ? line.key : `${line.kind}:${line.parent}`));

describe("where it opens", () => {
  test("the way from the top down to the row here, and that row, are open; every other row folded, sent or not", () => {
    const state = placed(EMPTY_TREE, reeferTree());
    expect([...state.open].sort()).toEqual(["feeder-1", "rail-1", "reefer-2"]);
    expect(state.here).toBe("reefer-2");
    expect(state.fresh).toBe(true);
    // The sibling feeder sent with no children and the boxes' group are folded: no row under them.
    expect(keysOf(visible(reeferTree(), state))).toEqual(["rail-1", "feeder-1", "reefer-2", "reefer-2/boxes", "reefer-3", "feeder-2"]);
  });

  test("the way to a key runs from the top down to it, through the rows sent", () => {
    expect(wayTo(reeferTree(), "reefer-2/boxes")).toEqual(["rail-1", "feeder-1", "reefer-2", "reefer-2/boxes"]);
    expect(wayTo(reeferTree(), "nowhere")).toBeNull();
  });

  test("each row says its level, its place among its siblings and whether it is open", () => {
    const lines = visible(reeferTree(), placed(EMPTY_TREE, reeferTree()));
    const here = lines.find((line) => line.kind === "row" && line.key === "reefer-2");
    expect(here).toMatchObject({ depth: 2, size: 2, pos: 1, open: true, expandable: true, here: true, parent: "feeder-1" });
    const sibling = lines.find((line) => line.kind === "row" && line.key === "feeder-2");
    expect(sibling).toMatchObject({ depth: 1, size: 2, pos: 2, open: false, expandable: true, here: false });
    const group = lines.find((line) => line.kind === "row" && line.key === "reefer-2/boxes");
    expect(group).toMatchObject({ depth: 3, size: 1, pos: 1, open: false, expandable: true });
  });

  test("a line row has nothing under it and opens nothing", () => {
    const rows: CallRow[] = [{ key: "lost", line: "What started it is no longer in the yard" }, row("feeder-1", { here: true })];
    const lines = visible(rows, placed(EMPTY_TREE, rows));
    expect(lines[0]).toMatchObject({ kind: "row", key: "lost", expandable: false, open: false, size: 2, pos: 1 });
  });
});

describe("a new answer", () => {
  test("with the same row here, as the watch reads it again, changes no fold", () => {
    let state = placed(EMPTY_TREE, reeferTree());
    state = toggled(state, "feeder-1", false);
    state = toggled(state, "feeder-2", true);
    const again = placed(state, reeferTree());
    expect(again.open).toEqual(state.open);
    expect(again.fresh).toBe(false);
  });

  test("with the same row here, a row new on the way to it is open", () => {
    const child = row("child", { here: true, rows: [row("below")] });
    let state = placed(EMPTY_TREE, [child]);
    state = placed(state, [row("parent", { rows: [child] })]);
    expect([...state.open].sort()).toEqual(["child", "parent"]);
  });

  test("with the same row here, a new caller or group on the way opens while a folded row stays folded and siblings stay folded", () => {
    const child = row("child", { here: true, rows: [row("below")] });
    let state = placed(EMPTY_TREE, [{ key: "looking", line: "Looking for what started it" }, child]);
    // A caller and a group row arrive on the way to here (mirror draw -> source answer), with a sibling beside the group.
    const grouped = [row("parent", { rows: [{ key: "group", chip: chip("reefer", "group", 10), rows: [child] }, row("sibling", { unsent: { count: 1 } })] })];
    state = placed(state, grouped);
    expect([...state.open].sort()).toEqual(["child", "group", "parent"]);
    expect(keysOf(visible(grouped, state))).toEqual(["parent", "group", "child", "below", "sibling"]);
    // The reader folds parent; another caller above it opens, leaving parent folded as chosen.
    state = toggled(state, "parent", false);
    const higher = [row("grandparent", { rows: [grouped[0]!, row("uncle", { unsent: { count: 2 } })] })];
    state = placed(state, higher);
    expect([...state.open].sort()).toEqual(["child", "grandparent", "group"]);
    expect(keysOf(visible(higher, state))).toEqual(["grandparent", "parent", "uncle"]);
  });

  test("with the same row here, a row already held in a branch read is not reopened when it joins the way", () => {
    let state = placed(EMPTY_TREE, reeferTree());
    state = toggled(state, "feeder-2", true);
    state = landed(reading(state, "feeder-2"), "feeder-2", { rows: [row("held-in-branch")] });
    // Now a later answer puts that already-known row on the way to the same here; since it was held in a branch read, it stays folded.
    const next = [row("rail-1", { rows: [row("feeder-1", { rows: [row("held-in-branch", { rows: [row("reefer-2", { here: true })] })] })] })];
    const again = placed(state, next);
    expect(again.open.has("held-in-branch")).toBe(false);
    expect(again.open).toEqual(state.open);
  });

  test("with another row here keeps every fold and opens the way to the new one", () => {
    let state = placed(EMPTY_TREE, reeferTree());
    // The reader folded the reefer and opened the sibling feeder, then pressed the feeder above the reefer.
    state = toggled(state, "reefer-2", false);
    state = toggled(state, "feeder-2", true);
    const moved = placed(state, feederTree());
    expect(moved.here).toBe("feeder-1");
    expect([...moved.open].sort()).toEqual(["feeder-1", "feeder-2", "rail-1"]);
    expect(moved.fresh).toBe(false);
  });

  test("with another row here reopens the rows above it where folded, and leaves a held row's own fold as chosen (#3026)", () => {
    let state = placed(EMPTY_TREE, feederTree());
    state = toggled(state, "rail-1", false);
    // reefer-2 was already held folded in feederTree(); jumping to it reopens rail-1 above it and keeps reefer-2 folded.
    const back = placed(state, reeferTree());
    expect([...back.open].sort()).toEqual(["feeder-1", "rail-1"]);
    // Folding feeder-1 and pressing its chip keeps feeder-1 folded too.
    state = toggled(placed(EMPTY_TREE, reeferTree()), "feeder-1", false);
    const onFolded = placed(state, feederTree());
    expect(onFolded.open.has("feeder-1")).toBe(false);
    expect(onFolded.open.has("rail-1")).toBe(true);
  });

  test("with another row here that was not held before, opens the way to it and the row itself (#3026)", () => {
    const state = placed(EMPTY_TREE, feederTree());
    // reefer-9 was not in sent or any branch read; jumping to it opens its ancestors and reefer-9 itself.
    const deeper = [
      row("rail-1", {
        rows: [
          row("feeder-1", { unsent: { count: 2 } }),
          row("feeder-2", { rows: [row("reefer-9", { here: true, rows: [row("box-1")] })] }),
        ],
      }),
    ];
    const moved = placed(state, deeper);
    expect([...moved.open].sort()).toEqual(["feeder-1", "feeder-2", "rail-1", "reefer-9"]);
  });

  test("with another row here, the children the last one sent of a row it sends unsent stand as they stood", () => {
    // The reefer's page sent the reefer's boxes; the feeder's sends the reefer with its children unsent.
    const moved = placed(placed(EMPTY_TREE, reeferTree()), feederTree());
    expect(keysOf(visible(feederTree(), moved))).toEqual(["rail-1", "feeder-1", "reefer-2", "reefer-2/boxes", "reefer-3", "feeder-2"]);
    expect(toRead(feederTree(), moved)).toEqual([]);
  });

  test("with another row here above, a carried branch keeps no row marked here (#3028)", () => {
    const deep = [row("top", { rows: [row("child", { rows: [row("mid", { rows: [row("grandchild", { here: true })] })] })] })];
    const above = [row("top", { here: true, rows: [row("child", { unsent: { count: 1 } })] })];
    const moved = placed(placed(EMPTY_TREE, deep), above);
    const lines = visible(above, moved);
    const marked = lines.filter((line) => line.kind === "row" && line.here).map((line) => (line.kind === "row" ? line.key : ""));
    expect(marked).toEqual(["top"]);
    const grandchild = lines.find((line) => line.kind === "row" && line.key === "grandchild");
    expect(grandchild).toMatchObject({ kind: "row", key: "grandchild", here: false });
    expect(grandchild?.kind === "row" ? grandchild.row.here : undefined).toBeUndefined();
  });

  test("that shares no key with what is kept starts fresh", () => {
    let state = placed(EMPTY_TREE, reeferTree());
    state = toggled(state, "feeder-2", true);
    state = landed(reading(state, "feeder-2"), "feeder-2", { rows: [row("reefer-9")] });
    const elsewhere = [row("rail-7", { here: true, rows: [row("feeder-14", { unsent: { count: 2 } })] })];
    const fresh = placed(state, elsewhere);
    expect([...fresh.open]).toEqual(["rail-7"]);
    expect(fresh.branches.size).toBe(0);
    expect(fresh.fresh).toBe(true);
  });

  test("that shares only a key a branch read brought is the same tree", () => {
    let state = placed(EMPTY_TREE, reeferTree());
    state = landed(reading(state, "feeder-2"), "feeder-2", { rows: [row("reefer-9")] });
    // The reader pressed a row the branch read brought: its page's tree names it, and none of the answer's keys besides.
    const there = [row("reefer-9", { here: true })];
    const moved = placed(state, there);
    expect(moved.fresh).toBe(false);
    expect(moved.branches.has("feeder-2")).toBe(true);
  });
});

describe("a branch", () => {
  test("an open row with children unsent and nothing read is read; a folded one is not", () => {
    let state = placed(EMPTY_TREE, reeferTree());
    expect(toRead(reeferTree(), state)).toEqual([]);
    state = toggled(state, "reefer-2/boxes", true);
    expect(toRead(reeferTree(), state)).toEqual(["reefer-2/boxes"]);
    expect(keysOf(visible(reeferTree(), state))).toContain("reading:reefer-2/boxes");
    state = reading(state, "reefer-2/boxes");
    expect(toRead(reeferTree(), state)).toEqual([]);
  });

  test("while it reads, a quiet row says so with the count where given", () => {
    let state = toggled(placed(EMPTY_TREE, reeferTree()), "reefer-2/boxes", true);
    state = reading(state, "reefer-2/boxes");
    const note = visible(reeferTree(), state).find((line) => line.kind === "reading");
    expect(note).toMatchObject({ parent: "reefer-2/boxes", depth: 4, count: 130 });
  });

  test("its rows are drawn under the row, their own unsent read the same", () => {
    const boxes = Array.from({ length: 130 }, (_, n) => row(`box-${n + 1}`));
    let state = toggled(placed(EMPTY_TREE, reeferTree()), "reefer-2/boxes", true);
    state = landed(reading(state, "reefer-2/boxes"), "reefer-2/boxes", { rows: boxes });
    const lines = visible(reeferTree(), state);
    expect(keysOf(lines).filter((key) => key.startsWith("box-"))).toHaveLength(130);
    expect(lines.find((line) => line.kind === "row" && line.key === "box-130")).toMatchObject({ depth: 4, size: 130, pos: 130, parent: "reefer-2/boxes" });
    // A row a branch brought with its own children unsent is read when opened, as any.
    state = toggled(placed(EMPTY_TREE, reeferTree()), "feeder-2", true);
    state = landed(reading(state, "feeder-2"), "feeder-2", { rows: [row("reefer-9", { unsent: {} })] });
    state = toggled(state, "reefer-9", true);
    expect(toRead(reeferTree(), state)).toEqual(["reefer-9"]);
  });

  test("a source that reads none says its children can't be read here", () => {
    let state = toggled(placed(EMPTY_TREE, reeferTree()), "feeder-2", true);
    state = landed(reading(state, "feeder-2"), "feeder-2", { none: true });
    expect(visible(reeferTree(), state).find((line) => line.kind === "none")).toMatchObject({ parent: "feeder-2", count: 2, depth: 2 });
    expect(toRead(reeferTree(), state)).toEqual([]);
  });

  test("a read that fails says why in the row's place", () => {
    let state = toggled(placed(EMPTY_TREE, reeferTree()), "feeder-2", true);
    state = landed(reading(state, "feeder-2"), "feeder-2", { failed: "the yard did not answer" });
    expect(visible(reeferTree(), state).find((line) => line.kind === "failed")).toMatchObject({ parent: "feeder-2", error: "the yard did not answer" });
    expect(toRead(reeferTree(), state)).toEqual([]);
  });

  test("read again, the last read stays drawn while the new one is out", () => {
    let state = toggled(placed(EMPTY_TREE, reeferTree()), "feeder-2", true);
    state = landed(reading(state, "feeder-2"), "feeder-2", { rows: [row("reefer-9")] });
    state = reading(state, "feeder-2");
    expect(keysOf(visible(reeferTree(), state))).toContain("reefer-9");
    expect(keysOf(visible(reeferTree(), state))).not.toContain("reading:feeder-2");
  });

  test("rows the answer sends for a key stand over a branch read for it; a key it sends unsent keeps its read", () => {
    let state = toggled(placed(EMPTY_TREE, reeferTree()), "feeder-2", true);
    state = landed(reading(state, "feeder-2"), "feeder-2", { rows: [row("reefer-9")] });
    const sent = reeferTree();
    sent[0]!.rows![1] = row("feeder-2", { rows: [row("reefer-10")] });
    expect(keysOf(visible(sent, state))).toContain("reefer-10");
    expect(keysOf(visible(sent, state))).not.toContain("reefer-9");
    expect(keysOf(visible(reeferTree(), state))).toContain("reefer-9");
  });

  test("the watch's answer keeps a branch read", () => {
    let state = toggled(placed(EMPTY_TREE, reeferTree()), "feeder-2", true);
    state = landed(reading(state, "feeder-2"), "feeder-2", { rows: [row("reefer-9")] });
    expect(keysOf(visible(reeferTree(), placed(state, reeferTree())))).toContain("reefer-9");
  });
});

describe("the keys", () => {
  const state: TreeState = placed(EMPTY_TREE, reeferTree());
  const lines = visible(reeferTree(), state);
  test("up and down walk the rows drawn, Home and End go to the ends", () => {
    expect(onKey(lines, "reefer-2", "ArrowDown")).toEqual({ focus: "reefer-2/boxes" });
    expect(onKey(lines, "reefer-2", "ArrowUp")).toEqual({ focus: "feeder-1" });
    expect(onKey(lines, "rail-1", "ArrowUp")).toBeNull();
    expect(onKey(lines, "feeder-2", "ArrowDown")).toBeNull();
    expect(onKey(lines, "reefer-2", "Home")).toEqual({ focus: "rail-1" });
    expect(onKey(lines, "reefer-2", "End")).toEqual({ focus: "feeder-2" });
  });

  test("left folds an open row, else goes to its parent", () => {
    expect(onKey(lines, "reefer-2", "ArrowLeft")).toEqual({ fold: "reefer-2" });
    expect(onKey(lines, "reefer-3", "ArrowLeft")).toEqual({ focus: "feeder-1" });
    expect(onKey(lines, "rail-1", "ArrowLeft")).toEqual({ fold: "rail-1" });
  });

  test("right opens a folded row, else goes to its first child", () => {
    expect(onKey(lines, "feeder-2", "ArrowRight")).toEqual({ unfold: "feeder-2" });
    expect(onKey(lines, "feeder-1", "ArrowRight")).toEqual({ focus: "reefer-2" });
    const leaf = [row("x", { here: true })];
    expect(onKey(visible(leaf, placed(EMPTY_TREE, leaf)), "x", "ArrowRight")).toBeNull();
  });

  test("Enter goes to the row", () => {
    expect(onKey(lines, "feeder-2", "Enter")).toEqual({ go: "feeder-2" });
  });

  test("a note under a row is walked too, and left goes to its row", () => {
    const open = reading(toggled(state, "feeder-2", true), "feeder-2");
    const drawn = visible(reeferTree(), open);
    const note = lineKey(drawn.at(-1)!);
    expect(onKey(drawn, "feeder-2", "ArrowDown")).toEqual({ focus: note });
    expect(onKey(drawn, note, "ArrowLeft")).toEqual({ focus: "feeder-2" });
  });
});

describe("moving the mark on a jump (#3035)", () => {
  test("moves here to the pressed row in sent rows or a read branch, opening folded ancestors and keeping its own fold", () => {
    let state = placed(EMPTY_TREE, reeferTree());
    state = toggled(state, "feeder-2", true);
    state = landed(reading(state, "feeder-2"), "feeder-2", { rows: [row("reefer-9")] });

    const onFeeder = marked(reeferTree(), state, "transfer/feeder-1");
    expect(onFeeder.here).toBe("feeder-1");
    expect(onFeeder.fresh).toBe(false);
    expect(visible(reeferTree(), onFeeder).find((line): line is Extract<Line, { kind: "row" }> => line.kind === "row" && line.here)?.key).toBe("feeder-1");

    // A row inside a read branch whose parent was folded opens the parent so the mark is visible, and keeps the row's own fold.
    const folded = toggled(state, "feeder-2", false);
    expect(wayToPath(reeferTree(), folded, "transfer/reefer-9")).toEqual(["rail-1", "feeder-2", "reefer-9"]);
    const onBranch = marked(reeferTree(), folded, "transfer/reefer-9");
    expect(onBranch.here).toBe("reefer-9");
    expect(onBranch.open.has("feeder-2")).toBe(true);
    expect(onBranch.open.has("reefer-9")).toBe(false);

    // An unknown path changes nothing.
    expect(marked(reeferTree(), state, "transfer/missing")).toBe(state);

    // When the source's answer lands after the jump, sent children of the row left are still carried and folds stay.
    const afterSource = placed(onFeeder, feederTree());
    expect(afterSource.here).toBe("feeder-1");
    expect(afterSource.open).toEqual(onFeeder.open);
    expect(keysOf(visible(feederTree(), afterSource))).toContain("reefer-2/boxes");
    expect(keysOf(visible(feederTree(), afterSource))).toContain("reefer-9");
  });
});

describe("subtree folding and traversal (#3038)", () => {
  test("foldedSubtree folds a row and every open descendant, sent and read, without dropping read branches", () => {
    let state = placed(EMPTY_TREE, reeferTree());
    state = toggled(state, "feeder-2", true);
    state = landed(reading(state, "feeder-2"), "feeder-2", { rows: [row("reefer-9", { rows: [row("box-1")] })] });
    state = toggled(state, "reefer-9", true);
    state = toggled(state, "reefer-2/boxes", true);
    state = landed(reading(state, "reefer-2/boxes"), "reefer-2/boxes", { rows: [row("box-a")] });

    const folded = foldedSubtree(reeferTree(), state, "feeder-1");
    expect(folded.open.has("rail-1")).toBe(true);
    expect(folded.open.has("feeder-1")).toBe(false);
    expect(folded.open.has("reefer-2")).toBe(false);
    expect(folded.open.has("reefer-2/boxes")).toBe(false);
    // Sibling branch stays untouched, and read branches remain cached.
    expect(folded.open.has("feeder-2")).toBe(true);
    expect(folded.open.has("reefer-9")).toBe(true);
    expect(folded.branches.has("reefer-2/boxes")).toBe(true);

    // Folding rail-1 closes the read branch descendants too.
    const allFolded = foldedSubtree(reeferTree(), folded, "rail-1");
    expect([...allFolded.open]).toEqual([]);
    expect(allFolded.branches.has("feeder-2")).toBe(true);
  });

  test("rowByKey and childrenOf resolve sent rows, cached branches, unsent rows, and leaves", () => {
    let state = placed(EMPTY_TREE, reeferTree());
    expect(rowByKey(reeferTree(), state, "feeder-2")?.key).toBe("feeder-2");
    expect(childrenOf(rowByKey(reeferTree(), state, "feeder-1")!, state)?.map((r) => r.key)).toEqual(["reefer-2", "reefer-3"]);
    expect(childrenOf(rowByKey(reeferTree(), state, "feeder-2")!, state)).toBeUndefined();
    expect(isExpandable(rowByKey(reeferTree(), state, "feeder-2")!)).toBe(true);
    expect(isExpandable({ key: "lost", line: "Gone" })).toBe(false);

    // Once read, childrenOf returns the cached rows instead of undefined.
    state = landed(reading(state, "feeder-2"), "feeder-2", { rows: [row("reefer-9")] });
    expect(rowByKey(reeferTree(), state, "reefer-9")?.key).toBe("reefer-9");
    expect(childrenOf(rowByKey(reeferTree(), state, "feeder-2")!, state)?.map((r) => r.key)).toEqual(["reefer-9"]);
    expect(childrenOf(rowByKey(reeferTree(), state, "reefer-9")!, state)).toEqual([]);
  });
});
