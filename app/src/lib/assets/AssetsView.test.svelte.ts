
import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import { type SearchQuery, type SearchResponse, noFilters } from "../ipc";
import type {
  AssetDetail,
  AssetProperty,
  AssetRow,
  AttachedMonitor,
  RouteRow,
} from "../ipc/assets";
import { createTestNav } from "./test-nav.svelte";
import AssetsView from "./AssetsView.svelte";
import { waitFor } from "../shell/test-wait";

/** The clock the history's *ago* readings are relative to. */
const NOW = new Date(2026, 8, 6, 12, 0, 0, 0);

/**
 * A corner of the real estate, which is the fixture spec #427 rules for
 * assets: nothing Tidewater-shaped is invented for them.
 *
 * Two VMs under the site so that a column has more than one row — a
 * one-row column cannot witness which row is marked.
 */
const SITE = row({
  id: "asset:hel1",
  type_id: "site",
  monogram: "SI",
  name: "hel1",
  // The only asset in this fixture that sets either — so every value the pane
  // shows further down is one that had to be walked up to.
  environment: "prod",
  owner: "Björn",
  health: "warn",
  inside: "warn",
  problems_inside: 1,
  linked_work: 0,
});
const VM = row({
  id: "asset:vm-db-01",
  parent_id: SITE.id,
  type_id: "vm",
  monogram: "VM",
  name: "vm-db-01",
  health: "warn",
  inside: "warn",
  problems_inside: 1,
  linked_work: 0,
});
const SIBLING = row({
  id: "asset:vm-app-02",
  parent_id: SITE.id,
  type_id: "vm",
  monogram: "VM",
  name: "vm-app-02",
});
const CONTAINER = row({
  id: "asset:postgres",
  parent_id: VM.id,
  type_id: "container",
  type_label: "Container",
  monogram: "CT",
  name: "postgres",
  has_children: false,
  // The one thing actually wrong in this estate; everything above it is warn
  // because of this row and not on its own account.
  status: "warn",
  health: "warn",
});
/**
 * A fourth level, under the *other* VM (#430).
 *
 * #428's fixture stopped at three because "a fourth would only make the
 * screenshot wider". The spine collapse needs one: four columns is the
 * shallowest path a window can fail to hold, and a three-level fixture cannot
 * witness a column collapsing. It hangs off `vm-app-02` so that every
 * assertion #428 made about the site → VM → container path still reads the
 * same estate it was written against.
 */
const GITEA = row({
  id: "asset:gitea",
  parent_id: SIBLING.id,
  type_id: "container",
  type_label: "Container",
  monogram: "CT",
  name: "gitea",
});
const GITEA_DB = row({
  id: "asset:gitea-db",
  parent_id: GITEA.id,
  type_id: "database",
  type_label: "Database",
  monogram: "DB",
  name: "gitea-db",
  has_children: false,
});
const ESTATE = [SITE, VM, SIBLING, CONTAINER, GITEA, GITEA_DB];

/**
 * The routes this corner of the estate exposes (#432).
 *
 * Two of them, on the *other* VM so that the container's own pane and the
 * proxy's are different panes: one landing on `gitea` and one landing on
 * nothing. The pair is what makes both halves of the pane assertable — a
 * fixture with one targeted route could not tell "exposes" from "reachable
 * via" apart on the exposing asset, and one with no untargeted route could
 * not witness the endpoint case at all.
 */
const GITEA_ROUTE: RouteRow = {
  id: "route:gitea",
  asset_id: SIBLING.id,
  asset_name: SIBLING.name,
  target_id: GITEA.id,
  target_name: GITEA.name,
  name: "Gitea",
  url: "http://127.0.0.1:3000/",
  visibility: "public",
  properties: [
    { key: "opened_by", label: "opened_by", value: { kind: "text", value: "compose" }, custom: true },
  ],
};
const DASHBOARD_ROUTE: RouteRow = {
  id: "route:dashboard",
  asset_id: SIBLING.id,
  asset_name: SIBLING.name,
  target_id: null,
  target_name: null,
  name: "Traefik dashboard",
  url: "http://traefik.hel1.example:8080/dashboard",
  visibility: "internal",
  properties: [],
};
const ROUTES = [DASHBOARD_ROUTE, GITEA_ROUTE];

/**
 * The monitors watching the container, as `get_asset` resolves them (#445).
 *
 * Two, and deliberately unalike: one Kuma is publishing, one it is not. The
 * second is what a **paused** monitor looks like from here -- #442 tombstones
 * a monitor that leaves `/metrics`, so it has no state left to report and no
 * page left to open -- and it is the row a section that simply printed
 * `state` would render as a blank.
 */
const MONITORING: AttachedMonitor[] = [
  {
    entity_id: "kuma:4",
    name: "postgres-check",
    state: "down",
    web_url: "http://127.0.0.1:3001/dashboard/4",
    tombstoned: false,
  },
  {
    entity_id: "kuma:5",
    name: "postgres-slow-query",
    state: null,
    web_url: null,
    tombstoned: true,
  },
  // Still in the mirror — it has a page — but with no state word: the reading
  // is missing on its own, which is the third of the three things this row can
  // say and not the same as the tombstone above. `AttachedMonitor.state` is
  // null for a state code the adapter has no word for, and a blank here would
  // read as "up" beside a live row exactly as a blank on a paused one would.
  {
    entity_id: "kuma:6",
    name: "postgres-wal",
    state: null,
    web_url: "http://127.0.0.1:3001/dashboard/6",
    tombstoned: false,
  },
];

/**
 * The names the estate file kept on the container.
 *
 * `postgres-check` is **also** in {@link MONITORING}: it is the name that
 * found its monitor, and the pane must not say it twice -- once as something
 * watching this asset and once as something still waiting to. `pgbouncer` is
 * the one still waiting.
 */
const NAMED_BY_THE_FILE = ["postgres-check", "pgbouncer"];

/**
 * `assets::ROUTES_REACHABLE`'s rule, as the fake bridge answers it: every
 * route whose target is on this asset's containment path, above it or below.
 *
 * A copy of the rule and not of its answer, for `inForce`'s reason -- the
 * seam under test is the *pane*, and a hard-coded list would draw the right
 * words for the wrong asset.
 */
function reachableVia(asset: AssetRow, heldBy: AssetRow[], estate: AssetRow[]): RouteRow[] {
  const holds = (root: string, id: string): boolean => {
    for (let at = estate.find((candidate) => candidate.id === id); at !== undefined; ) {
      if (at.id === root) return true;
      at = estate.find((candidate) => candidate.id === at?.parent_id);
    }
    return false;
  };
  const path = new Set([asset.id, ...heldBy.map((held) => held.id)]);
  return ROUTES.filter(
    (route) =>
      route.target_id !== null &&
      (path.has(route.target_id) || holds(asset.id, route.target_id)),
  );
}

function row(over: Partial<AssetRow> & Pick<AssetRow, "id" | "name">): AssetRow {
  return {
    parent_id: null,
    type_id: "custom",
    type_label: "VM",
    monogram: "??",
    status: "none",
    environment: null,
    owner: null,
    has_children: true,
    health: "none",
    inside: "none",
    problems_inside: 0,
    linked_work: 0,
    ...over,
  } as AssetRow;
}

/**
 * The backend's inheritance walk, as the fake bridge answers it — nearest
 * setter at or above, innermost first.
 *
 * A copy of `assets::inherited`'s rule rather than of its answer: the seam
 * under test here is the *pane*, and a fixture that hard-coded "hel1" as the
 * source would still draw the right words if the pane read the wrong field.
 */
function inForce<T>(
  asset: AssetRow,
  heldBy: AssetRow[],
  of: (row: AssetRow) => T | null,
): { value: T; source_id: string; source_name: string } | null {
  for (const at of [asset, ...[...heldBy].reverse()]) {
    const value = of(at);
    if (value !== null)
      return { value, source_id: at.id, source_name: at.name };
  }
  return null;
}

function property(over: Partial<AssetProperty> & Pick<AssetProperty, "key">): AssetProperty {
  return { label: over.key, value: null, custom: false, ...over };
}

/**
 * The pane's read for one asset, ancestors walked over the parent field.
 *
 * Takes the estate it is reading, so a test can hand {@link render} an estate
 * of its own and have the *pane* answer from it too — without that, a bespoke
 * estate draws its columns and then fails every deep read against the default
 * one.
 */
function detailOf(id: string, estate: AssetRow[] = ESTATE): AssetDetail {
  const asset = estate.find((candidate) => candidate.id === id);
  if (asset === undefined) throw { code: "not_found", message: `no asset ${id}` };
  const heldBy: AssetRow[] = [];
  for (let at = asset; at.parent_id !== null; ) {
    const parent = estate.find((candidate) => candidate.id === at.parent_id);
    if (parent === undefined) break;
    heldBy.unshift(parent);
    at = parent;
  }
  return {
    asset,
    properties:
      asset.id === CONTAINER.id
        ? [
            property({
              key: "image",
              label: "Image",
              value: { kind: "text", value: "postgres:18" },
            }),
            // Declared by the type and filled in by nobody — the em dash the
            // pane draws instead of the word "null".
            property({ key: "ports", label: "Ports" }),
            property({
              key: "zzz-note",
              label: "zzz-note",
              value: { kind: "text", value: "typed on this one" },
              custom: true,
            }),
          ]
        : [],
    effective_environment: inForce(
      asset,
      heldBy,
      (candidate) => candidate.environment,
    ),
    effective_owner: inForce(asset, heldBy, (candidate) => candidate.owner),
    held_by: heldBy,
    holds: estate.filter((candidate) => candidate.parent_id === asset.id),
    exposes: ROUTES.filter((route) => route.asset_id === asset.id),
    reachable_via: reachableVia(asset, heldBy, estate),
    // #435's surface has a file of its own (`AssetsView.links.test.svelte.ts`),
    // and this fixture stays about the read: an asset with no links draws the
    // panel's empty state, which is what every test here was written over.
    links: [],
    history:
      asset.id === CONTAINER.id
        ? [
            {
              id: 2,
              at: new Date(2026, 8, 6, 11, 0, 0, 0).toISOString(),
              actor: "user",
              verb: "edited",
              entity_id: asset.id,
              detail: { field: "property", key: "os", from: "Debian 12", to: "Debian 13" },
            },
            {
              id: 1,
              at: new Date(2026, 8, 5, 9, 0, 0, 0).toISOString(),
              actor: "user",
              verb: "created",
              entity_id: asset.id,
              detail: {},
            },
            // The two lines an **import** writes (#439), which nothing drew
            // until #440 put an imported estate in front of a reader: the
            // origin line every created asset carries, and the edit that keeps
            // a monitor name the mirror does not hold yet. Both are `imported`
            // and `edited` with details no other writer produces, so both fell
            // through `line()`'s last branch and rendered as
            // `nothing: nothing → nothing`.
            {
              id: 0,
              at: new Date(2026, 8, 4, 9, 0, 0, 0).toISOString(),
              actor: "import",
              verb: "edited",
              entity_id: asset.id,
              detail: { field: "monitors", added: ["teamcity (tunnel)"], estate: "knobas test estate" },
            },
            {
              id: -1,
              at: new Date(2026, 8, 4, 9, 0, 0, 0).toISOString(),
              actor: "import",
              verb: "imported",
              entity_id: asset.id,
              detail: { estate: "knobas test estate" },
            },
          ]
        : [],
    monitors: asset.id === CONTAINER.id ? NAMED_BY_THE_FILE : [],
    monitoring: asset.id === CONTAINER.id ? MONITORING : [],
    monitor_targets: [],
  };
}

let target: HTMLDivElement;
let app: Record<string, unknown> | undefined;
/**
 * Every `scrollIntoView` the view asked for, with the options it asked with.
 *
 * jsdom implements no scrolling at all, so the method is *defined* here rather
 * than spied on — which is also what makes the walk's call observable. It is
 * removed again after each test: a global left behind would make the next
 * file's components think they can scroll.
 */
let scrolled: ScrollIntoViewOptions[] = [];

/**
 * Mount the view at `hash` and record every read it issues.
 *
 * `asked` is the point of the harness as much as the markup is: story 35 says
 * an address opened cold draws what a click draws, and the only way to see
 * that is which parents the view asked for having been given nothing but the
 * address and the pane's answer.
 */
function render(hash: string, estate: AssetRow[] = ESTATE, over: Over = {}) {
  const asked: (string | null)[] = [];
  const searched: SearchQuery[] = [];
  const opened: string[] = [];
  const held: (() => void)[] = [];
  location.hash = hash;
  const nav = createTestNav();
  app = mount(AssetsView, {
    target,
    props: {
      nav,
      now: () => NOW,
      // The strip is measured, and jsdom measures every element as zero — so
      // the width a reader's window would have is injected. Zero is also a
      // real state (nothing laid out yet) and is what every test that is not
      // about the collapse leaves it in.
      ...(over.stripWidth === undefined ? {} : { stripWidth: () => over.stripWidth ?? 0 }),
      ...(over.marks === undefined ? {} : { marks: over.marks }),
      ports: {
        // #429's type table. This file is about the *read*, and nothing here
        // creates -- but the view asks for the table on mount, so a port left
        // out here falls through to the real `invoke` and every test in the
        // file would render behind a "Creating is unavailable" line and a
        // dead plus. Empty is the honest fixture: no test here presses one.
        assetTypes: () => Promise.resolve([]),
        // #505's panel: read on every selection, so a port left out falls
        // through to the real `invoke`. Empty is honest -- no test here is
        // about it.
        dependsOnThis: () => Promise.resolve({ assets: [], routes: [] }),
        search: (query: SearchQuery) => {
          searched.push(query);
          return Promise.resolve(over.answer ?? matchesFor(query, estate));
        },
        assetTree: (parentId?: string | null) => {
          const parent = parentId ?? null;
          asked.push(parent);
          // Sorted the way `assets::CHILDREN` sorts -- `order by a.name asc,
          // a.id asc`. A column arrives ordered and the view does not reorder
          // it, which is only assertable if the fake orders too.
          return Promise.resolve(
            estate
              .filter((candidate) => candidate.parent_id === parent)
              .sort(
                (left, right) =>
                  left.name.localeCompare(right.name) || left.id.localeCompare(right.id),
              ),
          );
        },
        getAsset: (assetId: string) => {
          try {
            const answer = detailOf(assetId, estate);
            if (assetId === over.holdAsset) return new Promise<AssetDetail>((resolve) => held.push(() => resolve(answer)));
            return Promise.resolve(answer);
          } catch (cause) {
            return Promise.reject(cause);
          }
        },
        getRoute: (routeId: string) => {
          const route = ROUTES.find((candidate) => candidate.id === routeId);
          return route === undefined
            ? Promise.reject({ code: "not_found", message: `no route ${routeId}` })
            : Promise.resolve({ route, history: [], monitor_targets: [] });
        },
        // The OS browser, for `assetTypes`' reason above: this file is about
        // the read and presses no route's URL, but a port left out falls
        // through to the real `openExternal` and the first test that ever did
        // would hand the URL to `@tauri-apps/plugin-opener`. Pressing it is
        // `AssetsView.write.test.svelte.ts`' claim.
        openExternal: (url: string) => {
          opened.push(url);
          return Promise.resolve();
        },
      },
    },
  });
  flushSync();
  /** Answer the reads of `holdAsset` held so far. */
  const release = () => held.splice(0).forEach((answer) => answer());
  return { nav, asked, searched, opened, release };
}

/** What a test may put in front of the view besides the estate. */
interface Over {
  /** The strip's measured width in pixels. */
  stripWidth?: number;
  /** A search answer of the test's own, for the shapes `matchesFor` cannot make. */
  answer?: SearchResponse;
  /** What a ticket's *Assets* row marks. */
  marks?: { assets: ReadonlySet<string>; holders: ReadonlySet<string>; key: string };
  /** An asset whose read stays out until the test calls `release`, while every column answers at once, as kept ones do. */
  holdAsset?: string;
}

/**
 * The engine's answer, faked: every asset whose name contains the query.
 *
 * A substring match where the real corpus is PostgreSQL FTS over name and
 * ancestor path. What that difference costs is named rather than hidden: this
 * fake certifies the *box* — what it asks for, which hit it reveals, what the
 * list shows — and what certifies the query is
 * `crates/knobas-app/tests/it/search_ipc.rs`, where the same filter runs against
 * `corpus::ASSET` on a real database.
 */
function matchesFor(query: SearchQuery, estate: AssetRow[]): SearchResponse {
  const needle = query.raw.trim().toLowerCase();
  const hits = estate
    .filter((asset) => needle !== "" && asset.name.toLowerCase().includes(needle))
    .map((asset, index) => ({
      entity_id: asset.id,
      kind: "asset",
      source_id: "asset",
      updated_at: null,
      synced_at: NOW.toISOString(),
      title: asset.name,
      path: pathTextOf(asset, estate),
      state: null,
      rank: 1 - index / 10,
      snippet: [],
      excerpts: [],
    }));
  return {
    interpreted: { text: query.raw, prefix: null, filters: noFilters(), unknown_tokens: [], left_out_tokens: [] },
    groups:
      hits.length === 0
        ? []
        : [
            {
              kind: "asset",
              label: "Asset",
              plural: "Assets",
              monogram: "AS",
              total: hits.length,
              hits,
            },
          ],
    total: hits.length,
    took_ms: 1,
    coverage: [],
    order: "whole",
  };
}

/** `knobas.asset.path_text`: the ancestors' names, outermost first. */
function pathTextOf(asset: AssetRow, estate: AssetRow[]): string | null {
  const names: string[] = [];
  for (let at = asset; at.parent_id !== null; ) {
    const parent = estate.find((candidate) => candidate.id === at.parent_id);
    if (parent === undefined) break;
    names.unshift(parent.name);
    at = parent;
  }
  return names.length === 0 ? null : names.join(" / ");
}



function text(): string {
  return (target.textContent ?? "").replace(/\s+/g, " ").trim();
}

/** Where the pane says its asset sits: its heading's title, since the columns draw the path. */
function panePath(): string {
  return target.querySelector(".pane-h h2")?.getAttribute("title") ?? "";
}

/** Each column's row labels, left to right. */
function columns(): string[][] {
  return [...target.querySelectorAll("ol.col")].map((column) =>
    [...column.querySelectorAll("button.row span.nm")].map((name) =>
      (name.textContent ?? "").trim(),
    ),
  );
}

/** The row marked as the selection in each column, left to right. */
function marked(): (string | null)[] {
  return [...target.querySelectorAll("ol.col")].map((column) => {
    const on = column.querySelector('button.row[aria-current="true"] span.nm');
    return on === null ? null : (on.textContent ?? "").trim();
  });
}

beforeEach(() => {
  target = document.createElement("div");
  document.body.append(target);
  location.hash = "";
  scrolled = [];
  Element.prototype.scrollIntoView = function scrollIntoView(
    options?: boolean | ScrollIntoViewOptions,
  ) {
    scrolled.push(options as ScrollIntoViewOptions);
  };
});

afterEach(() => {
  if (app) unmount(app);
  app = undefined;
  target.remove();
  location.hash = "";
  Reflect.deleteProperty(Element.prototype, "scrollIntoView");
  vi.restoreAllMocks();
  vi.useRealTimers();
});

/**
 * **An asset's address, opened cold, draws one column per level with the path
 * marked in each — and the pane beside it.**
 *
 * Story 35, and the criterion's own sentence: *a three-level path and the
 * pane's properties*. Nothing is clicked here; the columns are derived from
 * `held_by`, which arrives with the asset, so what is asserted is that the
 * view walked nothing and cached nothing.
 *
 * No trailing column: the container holds nothing, and an empty column would
 * promise a level that is not there.
 */
test("an asset's address draws its whole path and its pane", async () => {
  const { asked } = render("#/asset/asset:postgres");

  await waitFor(() =>
    expect(columns()).toEqual([["hel1"], ["vm-app-02", "vm-db-01"], ["postgres"]]),
  );
  // Four reads, and the shape of the list is the point. The first `null` is
  // the cold frame: the layout is `emptyPath()` until the pane's read lands,
  // so the top column is asked for before there is a path to derive. Then the
  // path arrives and all three levels are asked for together -- one assignment,
  // because a half-drawn Miller layout is a path with a hole in it. Nothing
  // above the site is asked for twice, and nothing is walked.
  expect(asked).toEqual([null, null, SITE.id, VM.id]);
  expect(marked()).toEqual(["hel1", "vm-db-01", "postgres"]);

  const pane = text();
  // The path is the columns', so the pane's heading only holds it in its title (*where this thing is*).
  expect(panePath()).toContain("hel1 / vm-db-01 / postgres");
  expect(pane).not.toContain("hel1 / vm-db-01 / postgres");
  expect(pane).toContain("Image postgres:18");
  // Declared and unfilled: an em dash, never the word "null".
  expect(pane).toContain("Ports —");
  expect(pane).toContain("zzz-note typed on this one");
  expect(pane).toContain("Holds Nothing.");
  // A property edit's line reads as the change it was, old value included.
  expect(pane).toContain("os: Debian 12 → Debian 13");
  expect(pane).toContain("Created");
  // An imported asset's own two lines say what happened to it, and name the
  // estate the file called itself. Every asset in the demo profile carries the
  // first of them and nothing else (#440).
  expect(pane).toContain("Imported from knobas test estate");
  expect(pane).toContain("monitors: kept teamcity (tunnel)");
});

/**
 * **An address naming an asset that is not there draws the failure, and drops
 * the selection.**
 *
 * A pane still showing the last asset would be the view lying about what the
 * address names — and this is the deep-link case a notification produces.
 */
test("a deep link to an asset that is gone says so instead of showing the last one", async () => {
  const { nav } = render("#/asset/asset:postgres");
  await waitFor(() => expect(panePath()).toContain("hel1 / vm-db-01 / postgres"));

  nav.go("#/asset/asset:nobody");
  flushSync();

  await waitFor(() => expect(text()).toContain("knobas does not hold this asset."));
  expect(panePath()).not.toContain("hel1 / vm-db-01 / postgres");
  expect(columns()).toEqual([]);
});
