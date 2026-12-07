/**
 * Link sets (#866, R-7.6, R-7.7), mounted over stand-in ports: a change made while a save is
 * in flight is saved after it, each change saved as the whole set.
 */
import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, test } from "vitest";

import type { LinkSetDetail, LinkSetDraft, LinkSetHint, LinkSetRow, LinkSetRule, RuleTicket } from "../../ipc/entity";
import { toasts } from "../../shell/toasts.svelte";
import type { Candidate, SetPorts } from "./ports";
import TfSets from "./TfSets.svelte";

const STACK: LinkSetDetail = {
  id: "payout-stack",
  name: "Payout stack",
  description: "What a change on the payout path touches.",
  members: [
    { kind: "repo", entity_id: "gitea:tidewater/payout-service", title: "tidewater/payout-service", line: null, state: null },
    { kind: "repo", entity_id: "gitea:tidewater/psp-client", title: "tidewater/psp-client", line: null, state: null },
    { kind: "page", entity_id: "confluence:1", title: "PSP error codes", line: "ENG › Payments", state: null },
    {
      kind: "asset",
      entity_id: "asset:pve-02",
      title: "pve-02",
      line: "vm, prod",
      state: { text: "down", tone: "err" },
    },
  ],
  patterns: [
    {
      kind: "pipeline",
      query: "project:Payouts name:Payout_*",
      count: 2,
      matches: [
        { kind: "pipeline", entity_id: "tc:Payout_Build", title: "Payout_Build", line: "Payments › Payouts", state: { text: "FAILURE", tone: "err" } },
        { kind: "pipeline", entity_id: "tc:Payout_Lint", title: "Payout_Lint", line: "Payments › Payouts", state: null },
      ],
    },
  ],
  rules: [
    { kind: "epic", value: "jira:PAY-200", title: "Payout reliability" },
    { kind: "manual", value: "jira:PAY-228", title: "PAY-228" },
  ],
  tickets: 3,
  mine: 2,
  shows_on: [
    { entity_id: "jira:PAY-231", title: "Retry failed SEPA payouts", mine: true },
    { entity_id: "jira:PAY-240", title: "Payout dashboard latency", mine: true },
    { entity_id: "jira:PAY-228", title: "Idempotency key", mine: false },
  ],
};

const ONCALL: LinkSetRow = {
  id: "oncall",
  name: "On-call kit",
  description: "",
  members: [{ kind: "page", entity_id: "confluence:9", title: "On-call handbook", line: null, state: null }],
  patterns: [],
  rules: [{ kind: "project", value: "jira:OPS", title: "Operations" }],
  tickets: 4,
  mine: 0,
};

const PAGES: Candidate[] = [
  { entity_id: "confluence:1", name: "PSP error codes", sub: "ENG › Payments" },
  { entity_id: "confluence:2", name: "Payout batch lifecycle", sub: "ENG › Payments" },
];

let target: HTMLElement;
let view: ReturnType<typeof mount> | null = null;
let saved: LinkSetDraft[];
let deleted: string[];
let previews: LinkSetRule[];
let patternPreviews: string[];
let inherit: boolean[];
let stored: LinkSetDetail;
let hints: LinkSetHint[];

function ports(): SetPorts {
  return {
    linkSets: async () => [STACK, ONCALL],
    linkSetHints: async () => hints,
    assetTypeNames: async () => ({ vm: "VM" }),
    monitors: async () => [],
    linkSet: async (id) => {
      if (id !== stored.id) throw { code: "not_found", message: `no link set is called ${id}`, source_id: null };
      return stored;
    },
    saveLinkSet: async (draft) => {
      saved.push(structuredClone(draft));
      stored = {
        ...stored,
        id: draft.id ?? "new-link-set",
        name: draft.name,
        description: draft.description,
        members: draft.members.map((member) => ({ ...member, line: null, state: null, title:
            stored.members.find((held) => held.entity_id === member.entity_id)?.title ??
            PAGES.find((page) => page.entity_id === member.entity_id)?.name ??
            null,
        })),
        patterns: draft.patterns.map((pattern) => ({ ...pattern, count: 1, matches: [] })),
        rules: draft.rules.map((rule) => ({ ...rule, title: null })),
      };
      return stored;
    },
    deleteLinkSet: async (id) => void deleted.push(id),
    previewLinkSetRule: async (rule): Promise<RuleTicket[]> => {
      previews.push(rule);
      return rule.kind === "epic" ? STACK.shows_on.slice(0, 2) : STACK.shows_on.slice(2);
    },
    previewLinkSetPattern: async (pattern) => {
      patternPreviews.push(pattern.query);
      const projects = [
        { source_id: "tc", key: "Payouts", name: "Payouts", path: ["Payments", "Payouts"] },
        { source_id: "tc", key: "Payments", name: "Payments", path: ["Payments"] },
      ];
      if (pattern.query.includes("bogus")) return { count: 0, matches: [], projects, refusal: "a pattern reads source:, project:, under: and name: and nothing else" };
      const matches = STACK.patterns[0]!.matches.filter((row) => !pattern.query.includes("Lint") || row.title === "Payout_Lint");
      return { count: matches.length, matches, projects, refusal: null };
    },
    parentLinks: async () => true,
    setParentLinks: async (enabled) => {
      inherit.push(enabled);
      return enabled;
    },
    candidates: async (kind) => (kind === "page" ? PAGES : []),
    ruleChoices: async () => ({
      tickets: [
        { entity_id: "jira:PAY-200", title: "Payout reliability" },
        { entity_id: "jira:PAY-228", title: "Idempotency key" },
        { entity_id: "jira:PAY-300", title: "PSP migration" },
      ],
      parents: ["PAY-200", "PAY-300"],
      projects: [{ source_id: "jira", key: "OPS", name: "Operations" }],
    }),
  };
}

async function settle() {
  for (let i = 0; i < 6; i += 1) await Promise.resolve();
  flushSync();
}

async function draw(rest: string[], io: SetPorts = ports()) {
  view = mount(TfSets, { target, props: { ready: true, rest, ports: io } });
  await settle();
}

beforeEach(() => {
  toasts.items.splice(0);
  saved = [];
  deleted = [];
  previews = [];
  patternPreviews = [];
  inherit = [];
  stored = structuredClone(STACK);
  hints = [];
  target = document.createElement("div");
  document.body.appendChild(target);
  location.hash = "#/sets";
});

afterEach(() => {
  if (view) unmount(view);
  view = null;
  target.remove();
  document.querySelectorAll(".tf-modal").forEach((node) => node.remove());
});

test("a change made while a save is in flight is saved after it, not dropped", async () => {
  await draw(["payout-stack"]);
  target.querySelector<HTMLButtonElement>("button[aria-label='Remove tidewater/psp-client']")!.click();
  target.querySelector<HTMLButtonElement>("button[aria-label='Remove PSP error codes']")!.click();
  await settle();
  await settle();
  expect(saved).toHaveLength(2);
  expect(saved.at(-1)?.members.map((member) => member.entity_id)).toEqual(["gitea:tidewater/payout-service", "asset:pve-02"]);
});
