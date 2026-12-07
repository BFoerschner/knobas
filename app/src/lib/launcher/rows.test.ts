import { expect, test } from "vitest";

import type { ResultGroup, SearchResponse } from "../ipc";
import { ticketsFirst, twinItems } from "./rows";

const group = (kind: string): ResultGroup => ({ kind, label: kind, plural: kind, monogram: "", total: 0, hits: [] });
const answer = (text: string): SearchResponse =>
  ({ interpreted: { text }, groups: [group("view"), group("set"), group("ticket"), group("pr")] }) as unknown as SearchResponse;
const order = (text: string) => ticketsFirst(answer(text)).map((one) => one.kind);

test("a query shaped like a key lists the tickets first, and the rest keep their order", () => {
  for (const query of ["PAY", "pay", "PAY-", "PAY-23", " PAY-231 "]) {
    expect(order(query), query).toEqual(["ticket", "view", "set", "pr"]);
  }
});

test("a pull request or repository two forges serve is a twin too, and names its source (the live run, 2026-11-09)", () => {
  const item = (entity_id: string, kind: string) => ({ kind, entity_id });
  const twins = twinItems([
    item("live-gitea:tidewater/payout-service#142", "pr"),
    item("live-forgejo:tidewater/payout-service#142", "pr"),
    item("mock:payout-service#142", "pr"),
    item("live-gitea:tidewater/payout-service", "repo"),
    item("live-forgejo:tidewater/payout-service", "repo"),
  ]);
  expect([...twins].sort()).toEqual([
    "live-forgejo:tidewater/payout-service",
    "live-forgejo:tidewater/payout-service#142",
    "live-gitea:tidewater/payout-service",
    "live-gitea:tidewater/payout-service#142",
  ]);
});
