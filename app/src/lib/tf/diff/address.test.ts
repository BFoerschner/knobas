/**
 * The diff address (#2271): a repository plus a base and a head, the section
 * that reads it, and the range a pick in *Commits* names.
 */
import { expect, test } from "vitest";

import { rangeOf } from "./address";

const REPO = "gitea:tidewater/payout-service";
const A = "1262a5b610480702cfed4a1f3f76c87bf68fae55";
const B = "08232cb289a2d05c5813b08948b2063901c33ba7";
const C = "97cb5a8667f8aac8e6cdaeff83ffec9574f56a4b";
const D = "907900b245f2941018dfd3ee155b876ef701c102";
const row = (sha: string | null) => ({ entity_id: sha === null ? null : `${REPO}@${sha}` });

test("three commits picked, newest first, diff from the one before the oldest to the newest", () => {
  const rows = [row(A), row(B), row(C), row(D)];
  // Picked top-down or bottom-up, the range is the same.
  expect(rangeOf(rows, { anchor: 0, end: 2 })).toEqual({ base: `${C}^`, head: A });
  expect(rangeOf(rows, { anchor: 2, end: 0 })).toEqual({ base: `${C}^`, head: A });
  // One commit is its own change.
  expect(rangeOf(rows, { anchor: 1, end: 1 })).toEqual({ base: `${B}^`, head: B });
});

test("a range whose end the mirror does not hold has no address; one with such a commit inside does", () => {
  const rows = [row(A), row(null), row(C)];
  expect(rangeOf(rows, { anchor: 0, end: 1 })).toBeNull();
  expect(rangeOf(rows, { anchor: 0, end: 2 })).toEqual({ base: `${C}^`, head: A });
});

