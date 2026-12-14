/**
 * Where a chip leads (spec #2939, #2941, #2945): one rule for the table, the model dialog and *Step by step*. A gone chip,
 * or one that names no path, leads nowhere.
 */
import { expect, test } from "vitest";

import type { Chip } from "../../ipc/entity";
import { chipHref } from "./chip-href";

const chip = (rest: Partial<Chip>): Chip => ({ context: "Lane", name: "Count bays", count: null, path: null, ...rest });
const to = (path: string, state: Record<string, string[]>) => `#/${path}?${new URLSearchParams(Object.entries(state).map(([key, values]) => [key, values.join()]))}`;

test("a chip with a path leads to it, with its view state", () => {
  expect(chipHref(chip({ path: "transfer/9", state: { tab: ["trace"] } }), to)).toBe("#/transfer/9?tab=trace");
  expect(chipHref(chip({ path: "transfer/9" }), to), "no view state, none set").toBe("#/transfer/9?");
});

test("a gone chip leads nowhere, whatever its path", () => {
  expect(chipHref(chip({ path: "transfer/9", gone: true }), to)).toBeNull();
});

test("a chip that names no path leads nowhere", () => {
  expect(chipHref(chip({ path: null }), to)).toBeNull();
  expect(chipHref({ ...chip({}), path: undefined as unknown as null }, to), "nor one whose path the wire left out").toBeNull();
});
