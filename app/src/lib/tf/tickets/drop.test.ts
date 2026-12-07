/** Whether a column takes a held card (ticket-edit decisions, section 6): one case a rule, and their order. */
import { describe, expect, test } from "vitest";

import { dropOn, type DropColumn, type DropFacts } from "./drop";
import type { Reach } from "./reach.svelte";

const ticket = { status: "In Progress" };
const facts: DropFacts = { source: "Tidewater Jira", moves: true, refused: null };
const column = (statuses: string[], over: Partial<DropColumn> = {}): DropColumn => ({ name: statuses[0] ?? "No status", statuses, own: false, sameLane: true, ...over });
const exact = (statuses: string[]): Reach => ({ statuses, standing: "exact" });

describe("dropOn", () => {
  test("1: the card's own column puts it back, whatever else is true", () => {
    expect(dropOn(ticket, column(["In Progress"], { own: true, sameLane: false }), null, { ...facts, refused: "no" })).toEqual({ kind: "own" });
  });

  test("6: nothing known asks, with the column's statuses", () => {
    expect(dropOn(ticket, column(["In Review", "Testing"]), null, facts)).toEqual({ kind: "ask", statuses: ["In Review", "Testing"] });
  });

  test("8: the column's statuses the ticket can reach, in the column's order, compared as the adapters compare", () => {
    expect(dropOn(ticket, column(["Testing", "In review"]), exact(["In Review", "Testing"]), facts)).toEqual({ kind: "yes", statuses: ["Testing", "In review"] });
    expect(dropOn(ticket, column(["In progress"]), exact(["In Progress "]), { ...facts })).toEqual({ kind: "yes", statuses: ["In progress"] });
  });

});
