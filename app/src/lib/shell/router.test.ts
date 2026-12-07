/**
 * Hash addressing (spec §2 "Entity addressing"), adopted as the navigation
 * contract.
 *
 * The one non-obvious rule has its own test: a `#` inside an entity key —
 * Gitea's `owner/repo#142`, TeamCity's `Build#1188` — truncates the fragment
 * unless it is percent-encoded. `hashFor` encodes, `parseHash` decodes, and
 * the two have to stay each other's inverse.
 */
import { expect, test } from "vitest";

import { hashFor, parseHash } from "./router";

test("round-trips every address it produces", () => {
  for (const hash of [
    "#/time",
    "#/time/2026-09-03",
    "#/standup",
    "#/sources",
    "#/settings",
    "#/start-work/mock:PAY-231",
    "#/inbox",
    "#/inbox/ctx/ctx:5b1c",
  ]) {
    expect(hashFor(parseHash(hash))).toBe(hash);
  }
});

test("percent-encoded ids survive the round trip", () => {
  const parsed = parseHash("#/start-work/mock:payout-service%23142");
  expect(parsed).toEqual({ view: "start-work", key: "mock:payout-service#142" });
  // ...and building the address back encodes it again, or the browser drops
  // everything from the `#` onwards.
  expect(hashFor(parsed)).toBe("#/start-work/mock:payout-service%23142");
});

test("a slash inside a key is encoded rather than read as another segment", () => {
  const hash = hashFor({ view: "start-work", key: "gitea:acme/payout-service#142" });
  expect(hash).toBe("#/start-work/gitea:acme%2Fpayout-service%23142");
  expect(parseHash(hash)).toEqual({
    view: "start-work",
    key: "gitea:acme/payout-service#142",
  });
});

test("a malformed escape is treated as literal text rather than throwing", () => {
  // `decodeURIComponent("%zz")` throws. A hash the user typed must not take
  // the window down.
  expect(parseHash("#/start-work/mock:%zz")).toEqual({ view: "start-work", key: "mock:%zz" });
});
