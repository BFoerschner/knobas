import { describe, expect, test } from "vitest";

import { cutMiddle } from "./cut-middle";

const within = (room: number) => (cut: string) => [...cut].length <= room;

describe("cutMiddle", () => {
  test("keeps as much of the start and the end as there is room for, the start one more where it can't be even", () => {
    expect(cutMiddle("warehouse-db.radwerk.example", within(13))).toEqual({ head: "wareho", middle: "use-db.radwerk.e", tail: "xample" });
    expect(cutMiddle("warehouse-db.radwerk.example", within(12))).toEqual({ head: "wareho", middle: "use-db.radwerk.ex", tail: "ample" });
  });
  test("answers nothing where too little of it would stand, or it is too short to cut", () => {
    expect(cutMiddle("warehouse-db.radwerk.example", within(8))).toBeNull();
    expect(cutMiddle("12345678", within(4))).toBeNull();
  });
  test("splits no character outside the BMP", () => {
    expect(cutMiddle("🚢".repeat(20), within(9))).toEqual({ head: "🚢".repeat(4), middle: "🚢".repeat(12), tail: "🚢".repeat(4) });
  });
});
