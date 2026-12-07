/**
 * `listEntities` over a backend that answers at most `ROW_CEILING` rows a
 * read (#1643): a limit past it is read in reads of that size, up to
 * `LIST_MOST`.
 */
import { beforeEach, expect, test, vi } from "vitest";

import { listEntities, ROW_CEILING, type EntityFilter, type EntityPage, type EntityRow } from "./entity";

let room: string[] = [];
/** How far the room moved after the first read: a later read starts this many rows early. */
let moved = 0;
const reads: { limit: number; offset: number }[] = [];

vi.mock("@tauri-apps/api/core", async (original) => ({
  ...(await original<typeof import("@tauri-apps/api/core")>()),
  invoke: (command: string, args: { limit: number; offset: number }) => {
    if (command !== "list_entities") return Promise.reject(new Error(`no answer for ${command}`));
    reads.push({ limit: args.limit, offset: args.offset });
    const limit = Math.min(args.limit, ROW_CEILING);
    const start = reads.length === 1 ? args.offset : args.offset - moved;
    const rows = room.slice(start, start + limit).map((id) => ({ entity_id: id }) as EntityRow);
    return Promise.resolve({ rows, total: room.length, tally: null, groups: null } satisfies EntityPage);
  },
}));

const FILTER = { sources: [], kinds: ["repo"], order: "updated_desc" } as unknown as EntityFilter;
const ids = (n: number) => Array.from({ length: n }, (_, i) => `mock:R-${i}`);

beforeEach(() => {
  reads.length = 0;
  moved = 0;
});

test("a row the room moved into the second read is kept once", async () => {
  room = ids(800);
  moved = 1;
  const seen = (await listEntities(FILTER, 1000, 0)).rows.map((row) => row.entity_id);
  expect(seen).toEqual(room);
  expect(reads).toHaveLength(2);
});
