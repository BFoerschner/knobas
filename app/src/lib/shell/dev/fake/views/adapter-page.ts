/**
 * The fixture's adapter page as data (spec #2719, #2726): what `page_view` answers under `?fake-ipc` for a source of
 * the installed fake `wasm-fixture`, shaped as the real fixture's page (`crates/knobas-wasm-fixture/src/family/pages.rs`)
 * answers it. The page's first address is the yard, with a source whose config sets `"lanes": true`; a source without
 * it says it has no yard; any other path is the fixture's own answer for a place it does not know. A source whose
 * config sets `"fault": "unreachable"` fails the read, as the fixture does.
 *
 * The view state (#2729): the page names one key, `tab`, and the backend hands the adapter only that one (a key it did
 * not name is dropped here too). The yard's head has the tabs *Transfers* and *Lanes*; on *Lanes* it draws a line per
 * lane. A place it does not know names the state it was handed, a fact per key.
 */
import type { PageAddress, SourceView, ViewBlock } from "../../../../ipc/entity";
import type { SourceSummary } from "../../../../ipc/sources";

/** The fixture's custom role, whose page this is. */
export const FIXTURE_PAGE_ROLE = "wasm-fixture:survey-desk";

function page(blocks: ViewBlock[]): SourceView {
  return { sections: [{ id: "page", title: "Yard", count: null, deferred: false, blocks }], actions: [] };
}

function head(fields: Partial<Extract<ViewBlock, { type: "page_head" }>> & { title: string }): ViewBlock {
  return { type: "page_head", crumbs: [], chip: null, tone: null, sub: null, facts: [], actions: [], ...fields };
}

/** The keys of the page's view state, as the fixture's descriptor names them. */
export const FIXTURE_PAGE_STATE_KEYS: readonly string[] = ["tab"];

/** The yard's tabs: addresses on the key `tab`. */
const TABS = [
  { name: "Transfers", key: "tab", value: null },
  { name: "Lanes", key: "tab", value: "lanes" },
];

const LANES: [string, number][] = [
  ["Reefer lane", 20],
  ["Feeder lane", 45],
  ["Rail lane", 90],
];

/** The yard at the fake's one instant on tab `tab`: every state held, a failed transfer among them. */
function yard(tab: string | undefined): SourceView {
  const counts: [string, number, "info" | "warn" | "err" | null][] = [
    ["running", 3, "info"],
    ["waiting", 2, "warn"],
    ["failed", 1, "err"],
    ["paused", 1, null],
    ["done", 32, null],
  ];
  return page([
    head({
      title: "Yard",
      chip: "failed",
      tone: "err",
      sub: "39 transfers in 3 lanes over the last 30 minutes",
      facts: counts.map(([label, n, tone]) => ({ label, value: String(n), tone })),
      actions: [
        {
          write_op: "source_action",
          label: "Book repair…",
          fields: [],
          confirm: null,
          primary: false,
          danger: false,
          entity: null,
          values: { id: "book_repair" },
          disabled: "Pick a transfer to book its repair.",
          with_settings: false,
          line_comments: "none",
        },
      ],
      tabs: TABS,
    }),
    ...(tab === "lanes"
      ? LANES.map(([name, every]): ViewBlock => ({ type: "text", text: `${name}: a transfer starts every ${every} seconds.`, markdown: false }))
      : [{ type: "text", text: "A transfer takes a step every 10 seconds. The yard keeps each for 30 minutes.", markdown: false } as ViewBlock]),
  ]);
}

/** The view of `address` on `source`'s page, as the fixture answers it; `null` for another page. */
export function fakePageView(source: SourceSummary | undefined, sourceId: string, address: PageAddress): SourceView | null {
  if (source === undefined) throw { code: "not_found", message: `no source with id "${sourceId}"`, source_id: sourceId };
  if (source.adapter_kind !== "wasm-fixture" || address.page !== FIXTURE_PAGE_ROLE) return null;
  const config = (source.config ?? {}) as Record<string, unknown>;
  if (config["fault"] === "unreachable") {
    throw { code: "unreachable", message: "the fixture was told to be unreachable", source_id: sourceId };
  }
  const state = Object.fromEntries(Object.entries(address.state).filter(([key]) => FIXTURE_PAGE_STATE_KEYS.includes(key)));
  if (address.path !== "") {
    const facts = Object.entries(state).map(([label, values]) => ({ label, value: values.join(", "), tone: null }));
    return page([
      head({ title: "No such place", crumbs: [{ name: address.path, path: null }], sub: `The yard has nothing at "${address.path}".`, facts }),
      { type: "text", text: "Go back to the yard to see its lanes.", markdown: false },
    ]);
  }
  if (config["lanes"] !== true) {
    return page([
      head({ title: "Yard", chip: "off", tone: "muted", sub: "This source has no yard." }),
      { type: "text", text: 'Its config does not set "lanes": true, so it syncs no lanes and no transfers.', markdown: false },
    ]);
  }
  return yard(state["tab"]?.[0]);
}
