/** The JAR view's filter ranking (ux19, #2532): the ranked entries draw in ranking order, marked. */
import { expect, test } from "vitest";

import type { ArchiveIndex } from "../ipc/entity";
import { entriesOf, filteredRows, labelMarks, listing, type Nested, type Row } from "./jar";

function index(names: string[], over: Partial<ArchiveIndex> = {}): ArchiveIndex {
  const sorted = [...names].sort();
  return {
    handle: "a1",
    kind: "jar",
    size: 1000,
    total: sorted.length * 10,
    packed: sorted.length * 5,
    names: sorted.join("\n"),
    sizes: sorted.map(() => 10),
    packed_sizes: sorted.map(() => 5),
    crcs: sorted.map(() => 0),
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

const NONE = { dirs: new Set<string>(), files: new Set<string>() };
const label = (r: Row) => ("label" in r ? r.label : r.kind === "lib" ? r.name : r.kind);

test("the filter ranks every entry, the open nested archives' too, and draws the kept ones in the ranking's order, marked (#2532)", () => {
  const l = listing(index(["com/x/PayoutService.class", "com/x/PayoutMapper.class", "com/y/Other.class", "BOOT-INF/lib/p-1.jar"]));
  const inner = listing(index(["org/p/PayoutHelper.class"]));
  const nested = new Map<string, Nested>([["BOOT-INF/lib/p-1.jar", { ok: true, listing: inner }]]);
  const entries = entriesOf(l, nested);
  expect(entries.map((e) => `${e.scope}|${e.name}`)).toEqual([
    ...l.names.map((name) => `|${name}`),
    "BOOT-INF/lib/p-1.jar|org/p/PayoutHelper.class",
  ]);
  // The ranking kept the nested helper first, then a top entry; their marks are pairs in each one's path.
  const helper = entries.find((e) => e.name === "org/p/PayoutHelper.class")!;
  const service = entries.find((e) => e.name === "com/x/PayoutService.class")!;
  const { rows, hits } = filteredRows([helper, service], NONE, nested);
  expect(rows.map(label)).toEqual(["BOOT-INF/lib/p-1.jar!org/p/PayoutHelper.class", "com/x/PayoutService.class"]);
  // Each row carries what was ranked, for the rows drawn to read its marks.
  expect(rows.map((r) => (r.kind === "file" ? r.entry : null))).toEqual([helper, service]);
  // A nested entry's label names its archive first: its path's marks move past `BOOT-INF/lib/p-1.jar!` (21 units).
  const onLabel = rows.map((r) => (r.kind === "file" ? labelMarks(r.label, r.path, [6, 12]) : []));
  expect(onLabel).toEqual([[27, 33], [6, 12]]);
  expect(rows.map((r, n) => (r.kind === "file" ? r.label.slice(onLabel[n]![0], onLabel[n]![1]) : null))).toEqual(["Payout", "Payout"]);
  expect(hits).toBe(1);
});
