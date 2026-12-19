import { expect, test } from "vitest";

import { noFilters } from "../ipc";
import type { AssetDetail } from "../ipc/assets";
import { matchesIn, pathBelow } from "./tree";

/** A search answer carrying one group of `kind`. */
function answer(groups: { kind: string; hits: { id: string; title: string; path?: string }[] }[]) {
  return {
    interpreted: { text: "", prefix: null, filters: noFilters(), unknown_tokens: [], left_out_tokens: [] },
    total: groups.reduce((count, group) => count + group.hits.length, 0),
    took_ms: 1,
    coverage: [],
    order: "whole" as const,
    groups: groups.map((group) => ({
      kind: group.kind,
      label: group.kind,
      plural: group.kind,
      monogram: "??",
      total: group.hits.length,
      hits: group.hits.map((hit, index) => ({
        entity_id: hit.id,
        kind: group.kind,
        source_id: group.kind,
        updated_at: null,
        synced_at: "2026-09-06T10:00:00Z",
        title: hit.title,
        path: hit.path ?? null,
        state: null,
        rank: 1 - index / 10,
        snippet: [],
        excerpts: [],
      })),
    })),
  };
}

/**
 * **Only the asset group is offered**, whatever else came back.
 *
 * The engine merges the box's grammar over the caller's filters and the
 * *typed* one wins (`query::merge`), so a reader who types `#ticket` in this
 * box gets tickets from the engine. They are not assets, they have no path in
 * the estate, and revealing one would open the Tree at an address that is not
 * in it — so they are dropped here rather than drawn.
 */
test("a search answer offers its asset hits and drops the rest", () => {
  const response = answer([
    { kind: "ticket", hits: [{ id: "jira:PAY-1", title: "Postgres is down" }] },
    {
      kind: "asset",
      hits: [
        { id: "asset:ct", title: "postgres", path: "hel1 / vm-db-01" },
        { id: "asset:vm", title: "postgres-vm" },
      ],
    },
  ]);

  expect(matchesIn(response)).toEqual([
    { id: "asset:ct", name: "postgres", path: "hel1 / vm-db-01" },
    // A root asset sits nowhere, and the corpus answers that with `null`
    // rather than an empty line under every site.
    { id: "asset:vm", name: "postgres-vm", path: null },
  ]);
});

test("a Depends on this row's path drops the steps it shares with the selected asset's own", () => {
  const row = (name: string) => ({ name }) as AssetDetail["asset"];
  const detail = { asset: row("gitea"), held_by: [row("estate"), row("engine")] } as AssetDetail;
  expect(pathBelow(detail, "estate / engine")).toBeNull();
  expect(pathBelow(detail, "estate / engine / gitea")).toBeNull();
  expect(pathBelow(detail, "estate / engine / teamcity")).toBe("teamcity");
  expect(pathBelow(detail, "estate / engine / gitea / db")).toBe("db");
  expect(pathBelow(detail, "elsewhere / box")).toBe("elsewhere / box");
  expect(pathBelow(detail, null)).toBeNull();
});
