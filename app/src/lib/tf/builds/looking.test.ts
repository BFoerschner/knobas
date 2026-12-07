import { afterEach, describe, expect, it } from "vitest";

import { forgetLooking, itemLooked, startLooking } from "./looking.svelte";
import type { LookingAgain } from "../../ipc/sources";

/** A bridge whose `looking:again` the test tells by hand. */
function bridge() {
  const handlers: ((event: { payload: unknown }) => void)[] = [];
  return {
    listen: (event: string, handler: (event: { payload: unknown }) => void) => {
      if (event === "looking:again") handlers.push(handler);
      return Promise.resolve(() => void handlers.splice(handlers.indexOf(handler), 1));
    },
    tell: (payload: LookingAgain) => handlers.forEach((handler) => handler({ payload })),
  };
}

const settle = () => new Promise((resolve) => setTimeout(resolve, 0));

afterEach(() => forgetLooking());

describe("an item looked at again after a write (#2595, #2615)", () => {
  it("is looked at while a schedule reads it by id, in its own scope or another's, and not once it moved or ended", async () => {
    const { listen, tell } = bridge();
    startLooking(listen, () => Promise.resolve([{ scope: "jira:PAY-1", code: false, builds: false, items: ["jira:PAY-1", "jira:PAY-2"] }]));
    await settle();
    expect(itemLooked("jira:PAY-1")).toBe(true);
    expect(itemLooked("jira:PAY-2"), "a linked ticket, in the written item's scope").toBe(true);
    expect(itemLooked("jira:PAY-3")).toBe(false);
    // A branch write's pull request is read in its repository's scope.
    tell({ scope: "forge:repo:tide/pay", code: true, builds: true, items: ["forge:pr:tide/pay#4"] });
    expect(itemLooked("forge:pr:tide/pay#4")).toBe(true);
    expect(itemLooked("forge:repo:tide/pay"), "a scope is not an item read by id").toBe(false);
    // PAY-1 moved: its side stopped, PAY-2 is still read.
    tell({ scope: "jira:PAY-1", code: false, builds: false, items: ["jira:PAY-2"] });
    expect(itemLooked("jira:PAY-1")).toBe(false);
    expect(itemLooked("jira:PAY-2")).toBe(true);
    // The schedule ended.
    tell({ scope: "jira:PAY-1", code: false, builds: false, items: [] });
    expect(itemLooked("jira:PAY-2")).toBe(false);
    tell({ scope: "forge:repo:tide/pay", code: false, builds: false, items: [] });
    expect(itemLooked("forge:pr:tide/pay#4")).toBe(false);
  });
});
