import { expect, test } from "vitest";

import type { AssetDetail, AssetRow, RouteRow } from "../ipc/assets";
import { urlFor } from "./create-monitor";

const ASSET: AssetRow = {
  id: "asset:knobas-gitea",
  parent_id: "asset:wsl-docker",
  type_id: "container",
  type_label: "Container",
  monogram: "CT",
  name: "knobas-gitea",
  status: "none",
  environment: "dev",
  owner: null,
  has_children: false,
  health: "none",
  inside: "none",
  problems_inside: 0,
  linked_work: 0,
};

function route(name: string, url: string): RouteRow {
  return {
    id: `route:${name}`,
    asset_id: ASSET.id,
    asset_name: ASSET.name,
    target_id: null,
    target_name: null,
    name,
    url,
    visibility: "internal",
    properties: [],
  };
}

function detail(over: Partial<AssetDetail> = {}): AssetDetail {
  return {
    asset: ASSET,
    properties: [],
    effective_environment: null,
    effective_owner: null,
    held_by: [],
    holds: [],
    exposes: [],
    reachable_via: [],
    history: [],
    links: [],
    monitors: [],
    monitoring: [],
    monitor_targets: [],
    ...over,
  };
}

/**
 * **A route Kuma could not fetch is not a URL this form may open with**, and
 * this is the direction that matters: an estate's routes are as often
 * `postgres://` and `ssh://` as they are HTTP, the adapter refuses them by
 * name, and a form that opened on one would put a create in front of a reader
 * that could only ever be refused.
 */
test("a route on a scheme an HTTP check cannot fetch is skipped", () => {
  expect(
    urlFor(
      detail({
        exposes: [
          route("Postgres", "postgres://127.0.0.1:5432/knobas"),
          route("SSH", "ssh://127.0.0.1:22"),
          route("Gitea", "https://127.0.0.1:3000/"),
        ],
      }),
    ),
  ).toBe("https://127.0.0.1:3000/");
  // And with nothing fetchable at all, the form opens empty rather than on a
  // URL Kuma would report down for ever.
  expect(
    urlFor(detail({ exposes: [route("SSH", "ssh://127.0.0.1:22")] })),
  ).toBe("");
});
