/** Two archives compared (2026-11-22): what differs by name, CRC and size, and a class with its nested classes is one row. */
import { expect, test } from "vitest";

import type { ArchiveIndex } from "../ipc/entity";
import { compareJars } from "./jar-diff";

/** An archive of `entries`, each `[name, size, crc]`, sorted as the backend sorts them. */
function jar(entries: [string, number, number][], over: Partial<ArchiveIndex> = {}): ArchiveIndex {
  const sorted = [...entries].sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0));
  return {
    handle: "h",
    kind: "jar",
    size: 1,
    total: 0,
    packed: 0,
    names: sorted.map(([n]) => n).join("\n"),
    sizes: sorted.map(([, s]) => s),
    packed_sizes: sorted.map(([, s]) => s),
    crcs: sorted.map(([, , c]) => c),
    flags: sorted.map(() => 0),
    manifest: [],
    maven: [],
    release: null,
    releases: [],
    libs: [],
    prefix: 0,
    warnings: [],
    ...over,
  };
}

const shape = (c: ReturnType<typeof compareJars>) => c.rows.map((r) => `${r.change} ${r.key}`);

test("an entry is the same only where its name, CRC and size all match", () => {
  const before = jar([["a.txt", 5, 1], ["b.txt", 5, 2], ["c.txt", 5, 3], ["gone.txt", 1, 9]]);
  const after = jar([["a.txt", 5, 1], ["b.txt", 5, 22], ["c.txt", 6, 3], ["new.txt", 1, 8]]);
  const c = compareJars(before, after);
  expect(shape(c)).toEqual(["changed b.txt", "changed c.txt", "removed gone.txt", "added new.txt"]);
  expect([c.same, c.changed, c.added, c.removed]).toEqual([1, 2, 1, 1]);
  expect(c.rows[0]).toMatchObject({ kind: "file", old: { size: 5 }, new: { size: 5 } });
});

test("a class and its nested classes are one row, changed where any member is", () => {
  const before = jar([["a/Foo.class", 100, 1], ["a/Foo$Bar.class", 10, 2], ["a/Foo$Baz.class", 10, 3], ["a/Same.class", 7, 4]]);
  const after = jar([["a/Foo.class", 100, 1], ["a/Foo$Bar.class", 10, 20], ["a/Foo$Baz.class", 10, 3], ["a/Same.class", 7, 4]]);
  const c = compareJars(before, after);
  expect(shape(c)).toEqual(["changed a/Foo.class"]);
  expect(c.rows[0]!.new).toEqual({ path: "a/Foo.class", size: 120, members: ["a/Foo.class", "a/Foo$Bar.class", "a/Foo$Baz.class"] });
  expect(c.same).toBe(1);
  // A nested class only on one side changes its family, not a row of its own.
  const grew = compareJars(jar([["a/Foo.class", 100, 1]]), jar([["a/Foo.class", 100, 1], ["a/Foo$1.class", 4, 5]]));
  expect(shape(grew)).toEqual(["changed a/Foo.class"]);
});
