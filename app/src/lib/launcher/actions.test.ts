import { expect, test } from "vitest";
import { matchingPlaces, placeActions } from "./actions";
const PLACES = placeActions();
const names = (typed: string, andDetails = false) => matchingPlaces(PLACES, typed, andDetails).map((place) => place.label);

test("a place matches at the start of a word of its name, and a settings section by its own name (F-603)", () => {
  expect(names("sett")).toEqual(["Settings"]);
  expect(names("asse")).toEqual(["Assets"]);
  // The tree by what it is, where nothing else answered.
  expect(names("tree")).toEqual([]);
  expect(names("tree", true)).toEqual(["Assets"]);
  expect(names("appearance")).toEqual(["Settings › Appearance"]);
  expect(names("time")).toEqual(["Time", "Settings › Time"]);
  // Not fourteen rows for one word, and not the inside of a word.
  expect(names("settings")).toEqual(["Settings"]);
  expect(names("ettings")).toEqual([]);
  expect(names("s")).toEqual([]);
});
