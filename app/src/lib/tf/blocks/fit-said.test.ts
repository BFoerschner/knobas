import { describe, expect, test } from "vitest";

import { cutToFit, fitSaid } from "./fit-said";

const within = (room: number) => (cut: string) => [...cut].length <= room;

describe("cutToFit", () => {
  test("keeps as much of the start and the end as there is room for, the start one more where it can't be even", () => {
    expect(cutToFit("warehouse-db.radwerk.example", within(13))).toEqual({ head: "wareho", middle: "use-db.radwerk.e", tail: "xample" });
    expect(cutToFit("warehouse-db.radwerk.example", within(12))).toEqual({ head: "wareho", middle: "use-db.radwerk.ex", tail: "ample" });
  });
  test("answers nothing where too little of it would stand, or it is too short to cut", () => {
    expect(cutToFit("warehouse-db.radwerk.example", within(8))).toBeNull();
    expect(cutToFit("12345678", within(4))).toBeNull();
  });
  test("splits no character outside the BMP", () => {
    expect(cutToFit("🚢".repeat(20), within(9))).toEqual({ head: "🚢".repeat(4), middle: "🚢".repeat(12), tail: "🚢".repeat(4) });
  });
});

describe("fitSaid", () => {
  /** A slot of `room` characters, with *was* and *Now … on the source* drawn as the form draws them. */
  const slot = (room: number) => (was: string | null, now: string | null) =>
    [...[now === null ? [] : [`Now ${now} on the source`], was === null ? [] : [`was ${was}`]].flat().join(" · ")].length <= room;

  test("both stand whole where there is room", () => {
    expect(fitSaid("db-1", "db-2", slot(60))).toEqual({ was: null, wasGone: false, now: null });
  });
  test("the old value is cut first, then goes, then the source's is cut", () => {
    const [was, now] = ["warehouse-db.radwerk.example", "warehouse-db-2.radwerk.example"];
    expect(fitSaid(was, now, slot(65))).toMatchObject({ was: { head: "wareho", tail: "ample" }, wasGone: false, now: null });
    expect(fitSaid(was, now, slot(50))).toEqual({ was: null, wasGone: true, now: null });
    expect(fitSaid(was, now, slot(30))).toMatchObject({ was: null, wasGone: true, now: { head: "wareho", tail: "xample" } });
  });
  test("in a slot too short for eight characters a value alone still keeps its ends", () => {
    expect(fitSaid("12345678", null, slot(9))).toMatchObject({ was: { head: "12", tail: "78" }, wasGone: false });
  });
});
