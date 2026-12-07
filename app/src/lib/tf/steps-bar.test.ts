/** The steps bar's fitting of step names to its width (#1003; shared since #2791). */
import { expect, test } from "vitest";

import { fitSteps, isCommand } from "./steps-bar";

/** 10 px a character, so a name's room is easy to reckon: on a 1000 px bar, one character is 1 %. */
const room = (name: string) => name.length * 10;
const placed = (segments: { x: number; width: number }[]) => segments.map(({ x, width }) => [Math.round(x * 100) / 100, Math.round(width * 100) / 100]);

test("with room for every name, a short step widens to its name and the rest share what is left by their time", () => {
  const fitted = fitSteps(
    [
      { name: "a", x: 0, width: 90 },
      { name: "b".repeat(20), x: 90, width: 10 },
    ],
    1000,
    room,
  );
  expect(placed(fitted)).toEqual([
    [0, 80],
    [80, 20],
  ]);
});

test("with no room for every name, the short names stay whole and the longest share one width", () => {
  const fitted = fitSteps(
    [
      { name: "a".repeat(10), x: 0, width: 80 },
      { name: "b".repeat(60), x: 80, width: 10 },
      { name: "c".repeat(70), x: 90, width: 10 },
    ],
    1000,
    room,
  );
  expect(placed(fitted)).toEqual([
    [0, 10],
    [10, 45],
    [55, 45],
  ]);
});

test("a bar not measured yet keeps the steps where their time put them", () => {
  const steps = [
    { name: "Checkout", x: 0, width: 30 },
    { name: "Build", x: 30, width: 70 },
  ];
  expect(fitSteps(steps, 0, room)).toEqual(steps);
});

test("a step named by a command line is drawn as code; one named in words is not", () => {
  expect(["cargo test --test sepa_retry", "./gradlew build", "run.sh -v", "Checkout", "Publish test report"].map(isCommand)).toEqual([true, true, true, false, false]);
});
