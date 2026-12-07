import { expect, test } from "vitest";

import { homeInstead } from "./home";
import { parseTfHash } from "./route";

const CHOSEN = "jira:10231";

test("a bare #/job with no chosen job goes to All tickets; with one, or a job's own address, it stays", () => {
  const instead = (hash: string, chosen: string | null) => homeInstead(parseTfHash(hash), chosen);
  expect(instead("#/job", null)).toBe("#/tickets");
  expect(instead("#/job/", null)).toBe("#/tickets");
  expect(instead("#/job", CHOSEN)).toBeNull();
  expect(instead("#/job/PAY-231", null)).toBeNull();
  expect(instead("#/tickets", null)).toBeNull();
  expect(instead("#/ticket/jira%3A10231", null)).toBeNull();
});
