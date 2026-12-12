/**
 * The leave guard on its own (#2873), for what the shell's tests reach only by way of a page: a replace asks before it
 * goes, and a replace that changes nothing leaves no mark that misplaces a later entry.
 */
import { afterEach, beforeEach, expect, test } from "vitest";
import { discard, guardLeaving, holdLeaving, leaving, replacing, stay } from "./leave-guard.svelte";

/** The next `hashchange` the window hears, after every listener on it ran. */
const changed = (): Promise<void> => new Promise((done) => window.addEventListener("hashchange", () => setTimeout(done, 0), { once: true }));

let unguard: () => void = () => {};
let unhold: () => void = () => {};
let unsaved = false;
let dropped = 0;

beforeEach(async () => {
  if (location.hash !== "#/start") {
    const there = changed();
    location.hash = "#/start";
    await there;
  }
  history.replaceState(null, "");
  unsaved = false;
  dropped = 0;
  unguard = guardLeaving();
  unhold = holdLeaving({ unsaved: () => unsaved, discard: () => void (dropped += 1) });
});

afterEach(() => {
  unhold();
  unguard();
});

test("a replace asks first while input is held: Stay leaves the address, Discard drops the input and replaces it", async () => {
  unsaved = true;
  let replaced = 0;
  const go = () => {
    replaced += 1;
    location.replace("#/elsewhere");
  };

  replacing(go);
  expect(leaving.asking, "it asks").not.toBeNull();
  expect(location.hash, "nothing replaced yet").toBe("#/start");
  stay();
  expect(replaced).toBe(0);
  expect(location.hash).toBe("#/start");

  replacing(go);
  const arrived = changed();
  discard();
  await arrived;
  expect(dropped).toBe(1);
  expect(location.hash).toBe("#/elsewhere");
  expect(leaving.asking, "its own arrival asks nothing").toBeNull();
});

test("a replace with nothing held goes at once", async () => {
  const arrived = changed();
  replacing(() => location.replace("#/elsewhere"));
  await arrived;
  expect(location.hash).toBe("#/elsewhere");
  expect(leaving.asking).toBeNull();
});

test("a replace to the address shown leaves no mark that misplaces a later entry, so Back from it still asks", async () => {
  let arrived = changed();
  location.hash = "#/b";
  await arrived;
  // A replace that changes nothing: no `hashchange` comes for it.
  replacing(() => location.replace("#/b"));
  arrived = changed();
  history.back();
  await arrived;
  arrived = changed();
  location.hash = "#/b";
  await arrived;

  unsaved = true;
  // The guard stops Back's event, steps back to where the reader stood, and asks.
  history.back();
  for (let tries = 0; tries < 100 && leaving.asking === null; tries += 1) await new Promise((done) => setTimeout(done, 10));
  expect(leaving.asking, "Back asked").not.toBeNull();
  expect(location.hash, "and the reader stands where they stood").toBe("#/b");
  stay();
});
