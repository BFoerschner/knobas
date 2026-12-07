import { expect, test } from "vitest";

import { jobHash, parseTfHash, sectionOf } from "./route";

test("a space's address keeps its segment whole, with or without a source (#1455)", () => {
  const docs = { view: "full", section: "docs", head: "docs" };
  expect(parseTfHash("#/docs/space/ENG")).toEqual({ ...docs, rest: ["space", "ENG"] });
  expect(parseTfHash("#/docs/space/wiki%3AENG")).toEqual({ ...docs, rest: ["space", "wiki:ENG"] });
});

test("a ticket page is its entity id under Tickets, and a bare #/ticket is Tickets (spec #2227)", () => {
  expect(parseTfHash("#/ticket/jira%3APAY-231")).toEqual({ view: "ticket", id: "jira:PAY-231", tab: null });
  expect(parseTfHash("#/ticket/jira:PAY-231")).toEqual({ view: "ticket", id: "jira:PAY-231", tab: null });
  expect(sectionOf(parseTfHash("#/ticket/jira:PAY-231"))).toBe("tickets");
  expect(parseTfHash("#/ticket")).toEqual({ view: "tickets", rest: [] });
  expect(parseTfHash("#/ticket/")).toEqual({ view: "tickets", rest: [] });
});

test("a job addressed by its source round-trips, its tab too, and a bare key is still a key (#1476)", () => {
  expect(jobHash("jira:PAY-231")).toBe("#/job/jira%3APAY-231");
  expect(parseTfHash(jobHash("jira:PAY-231"))).toEqual({ view: "job", key: "jira:PAY-231", tab: null });
  expect(parseTfHash(`${jobHash("jira:PAY-231")}/map`)).toEqual({ view: "job", key: "jira:PAY-231", tab: "map" });
  // Typed by hand, unencoded, it reads the same.
  expect(parseTfHash("#/job/jira:PAY-231")).toEqual({ view: "job", key: "jira:PAY-231", tab: null });
  expect(parseTfHash(jobHash("PAY-231"))).toEqual({ view: "job", key: "PAY-231", tab: null });
});
