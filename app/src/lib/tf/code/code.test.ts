/**
 * Code's rules (#837, R-8.1, R-8.2), over what `list_entities` and
 * `entity_checkout` answer: how pull requests group, what a repository row
 * says, and which rows the filters keep.
 */
import { expect, test } from "vitest";

import type { CheckoutView, CodeFacts, EntityPage, EntityRow, GroupTally } from "../../ipc/entity";
import {
  factsById,
  prLines,
  twinRows,
  visiblePrs,
  visibleRepos,
  type PrFilter,
  type RepoFilter,
} from "./code";

const NOW = new Date(2026, 7, 22, 14, 32);

function pr(id: string, state: "open" | "merged" | "closed", updated = "2026-08-22T10:00:00Z"): EntityRow {
  const tone = state === "open" ? "info" : state === "merged" ? "ok" : "muted";
  return {
    entity_id: `gitea:tidewater/payout-service#${id}`,
    kind: "pr",
    source_id: "gitea",
    title: `PR ${id}`,
    updated_at: updated,
    synced_at: "2026-08-22T14:30:00Z",
    path: "tidewater/payout-service",
    state: { text: state, tone },
  };
}

function page(rows: EntityRow[], groups: GroupTally[] | null = null): EntityPage {
  return { rows, total: rows.length, tally: null, groups };
}

test("open pull requests group as the attention read groups them, then the settled ones", () => {
  const attention = page([pr("144", "open"), pr("142", "open"), pr("150", "open"), pr("151", "open")], [
    { group: "review_requested", count: 1 },
    { group: "my_pull_requests", count: 1 },
    { group: "open_pull_requests", count: 2 },
  ]);
  const all = page([pr("150", "open"), pr("139", "merged"), pr("144", "open"), pr("142", "open"), pr("151", "open"), pr("57", "closed")]);

  const lines = prLines(attention, all, NOW);

  expect(lines.map((line) => [line.number, line.group])).toEqual([
    ["#144", "review"],
    ["#142", "yours"],
    ["#150", "others"],
    ["#151", "others"],
    ["#139", "settled"],
    ["#57", "settled"],
  ]);
});

function facts(entityId: string, over: Partial<CodeFacts>): CodeFacts {
  return { entity_id: entityId, author: null, mine: false, language: null, teams: [], ...over };
}

test("an open pull request untouched for more than five days is idle; a settled one never is", () => {
  const old = "2026-08-16T10:00:00Z";
  const lines = prLines(page([pr("1", "open", old), pr("2", "open")]), page([pr("1", "open", old), pr("2", "open"), pr("3", "merged", old)]), NOW);
  expect(lines.map((line) => [line.number, line.idle])).toEqual([
    ["#1", true],
    ["#2", false],
    ["#3", false],
  ]);
});

test("the pull request filter keeps by scope, state, flags and repository", () => {
  const other = { ...pr("9", "open"), path: "tidewater/ledger-api", title: "Fix ledger drift" };
  const lines = prLines(
    page([pr("144", "open"), pr("142", "open", "2026-08-10T10:00:00Z"), other], [
      { group: "review_requested", count: 1 },
      { group: "my_pull_requests", count: 1 },
      { group: "open_pull_requests", count: 1 },
    ]),
    page([pr("144", "open"), pr("142", "open"), other, pr("139", "merged"), pr("57", "closed")]),
    NOW,
  );
  const numbers = (filter: Partial<PrFilter>) =>
    visiblePrs(lines, { scope: "all", held: () => false, states: [], flags: [], repo: "", team: "", ...filter }, new Map()).map(
      (line) => line.number,
    );

  expect(numbers({})).toEqual(["#144", "#142", "#9", "#139", "#57"]);
  expect(numbers({ scope: "mine" })).toEqual(["#144", "#142"]);
  expect(numbers({ scope: "job", held: (id) => id.endsWith("#139") })).toEqual(["#139"]);
  expect(numbers({ states: ["Merged", "Closed"] })).toEqual(["#139", "#57"]);
  expect(numbers({ flags: ["Waiting on me"] })).toEqual(["#144"]);
  expect(numbers({ flags: ["Idle > 5 days"] })).toEqual(["#142"]);
  expect(numbers({ repo: "tidewater/ledger-api" })).toEqual(["#9"]);
});

function repo(name: string, updated = "2026-08-20T10:00:00Z"): EntityRow {
  return {
    entity_id: `gitea:tidewater/${name}`,
    kind: "repo",
    source_id: "gitea",
    title: `tidewater/${name}`,
    updated_at: updated,
    synced_at: "2026-08-22T14:30:00Z",
    path: null,
    state: null,
  };
}

function checkout(path: string | null, tree: Partial<Extract<NonNullable<CheckoutView["tree"]>, { status: "read" }>> | null = {}): CheckoutView {
  return {
    repo_entity_id: "gitea:tidewater/payout-service",
    repo_url: null,
    path,
    found_by: path === null ? "nothing" : "scan",
    clones_root: "/Users/mara/src",
    clone_command: null,
    tree:
      path === null || tree === null
        ? null
        : { status: "read", branch: "main", head: null, upstream: "origin/main", ahead: 0, behind: 0, changed: 0, untracked: 0, conflicted: 0, ...tree },
  };
}

test("the repository filter keeps by scope, flags and words; mine first, then last push", () => {
  const rows = [repo("ledger-api", "2026-08-21T10:00:00Z"), repo("payout-service", "2026-08-19T10:00:00Z"), repo("fx-rates", "2026-08-22T10:00:00Z")];
  const lines = prLines(page([pr("1", "open")], [{ group: "my_pull_requests", count: 1 }]), page([pr("1", "open")]), NOW);
  const checkouts = { "gitea:tidewater/ledger-api": checkout("/src/ledger-api"), "gitea:tidewater/fx-rates": checkout(null) };
  const known = factsById([
    facts("gitea:tidewater/ledger-api", { teams: ["Payments"], language: "Kotlin" }),
    facts("gitea:tidewater/fx-rates", { teams: ["Payments"], language: "Rust" }),
  ]);
  const names = (filter: Partial<RepoFilter>) =>
    visibleRepos(rows, lines, checkouts, known, { scope: "all", held: () => false, flags: [], team: "", language: "", ...filter }).map(
      (row) => row.title,
    );

  expect(names({})).toEqual(["tidewater/payout-service", "tidewater/fx-rates", "tidewater/ledger-api"]);
  expect(names({ team: "Payments" })).toEqual(["tidewater/fx-rates", "tidewater/ledger-api"]);
  expect(names({ language: "Kotlin" })).toEqual(["tidewater/ledger-api"]);
  expect(names({ scope: "mine" })).toEqual(["tidewater/payout-service"]);
  expect(names({ scope: "job", held: (id) => id.endsWith("fx-rates") })).toEqual(["tidewater/fx-rates"]);
  expect(names({ flags: ["Cloned here"] })).toEqual(["tidewater/ledger-api"]);
  expect(names({ flags: ["Has open PRs"] })).toEqual(["tidewater/payout-service"]);
});

test("a repository two sources hold names its source, and one only one holds does not (the live run, 2026-11-09)", () => {
  const rows = [
    { entity_id: "live-gitea:tidewater/payout-service", source_id: "live-gitea", title: "tidewater/payout-service" },
    { entity_id: "live-forgejo:tidewater/payout-service", source_id: "live-forgejo", title: "tidewater/payout-service" },
    { entity_id: "live-gitea:tidewater/milestone-review", source_id: "live-gitea", title: "tidewater/milestone-review" },
    { entity_id: "mock:payout-service", source_id: "mock", title: "payout-service" },
  ];
  expect([...twinRows(rows, (row) => row.title)].sort()).toEqual(["live-forgejo:tidewater/payout-service", "live-gitea:tidewater/payout-service"]);
  // One source holding a name twice is one place drawn twice, and no twin.
  expect(twinRows([rows[0]!, { ...rows[0]!, entity_id: "live-gitea:again" }], (row) => row.title).size).toBe(0);
});
