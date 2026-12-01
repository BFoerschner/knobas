/**
 * A source's page switches read from the backend (#2743's pace, #2750's *Ask before every write*): one read per source,
 * and a read that was not answered is asked again the next time the switch is wanted, never left unknown for good.
 */
import { afterEach, expect, test } from "vitest";

import { askSentence, asksFirst, forgetAsks, type AskPorts } from "./asks.svelte";
import { chosenPace, forgetPaces, type PacePorts } from "./paces.svelte";

afterEach(() => {
  forgetAsks();
  forgetPaces();
});

const settled = () => new Promise((resolve) => setTimeout(resolve, 0));

test("ask before every write: read once, and asked again after a read that failed (#2750)", async () => {
  let calls = 0;
  let answer: () => Promise<boolean> = () => Promise.reject(new Error("the backend is starting"));
  const ports: AskPorts = {
    pageAsksFirst: () => {
      calls += 1;
      return answer();
    },
    setPageAsksFirst: (_id, on) => Promise.resolve(on),
  };
  expect(asksFirst("yard", ports), "unknown until read: a press asks").toBeUndefined();
  await settled();
  answer = () => Promise.resolve(false);
  expect(asksFirst("yard", ports), "still unknown after a failed read").toBeUndefined();
  expect(calls, "the failed read is asked again").toBe(2);
  await settled();
  expect(asksFirst("yard", ports)).toBe(false);
  expect(calls, "an answered read is kept").toBe(2);
});

test("a source's pace: asked again after a read that failed (#2743)", async () => {
  let calls = 0;
  let answer: () => Promise<null> = () => Promise.reject(new Error("the backend is starting"));
  const ports: PacePorts = {
    pagePace: () => {
      calls += 1;
      return answer();
    },
    setPagePace: (_id, pace) => Promise.resolve(pace),
  };
  expect(chosenPace("yard", ports)).toBeUndefined();
  await settled();
  answer = () => Promise.resolve(null);
  chosenPace("yard", ports);
  await settled();
  expect(chosenPace("yard", ports), "none chosen: the descriptor's default").toBeNull();
  expect(calls).toBe(2);
});

test("the shell's sentence names the action, its target and the source, and asks nothing the title asks (#2750)", () => {
  expect(askSentence("Pause", "reefer-89806319", "Harbour yard")).toBe("Pause on reefer-89806319 goes to Harbour yard.");
  expect(askSentence("Open the gate", "", "Harbour yard")).toBe("Open the gate goes to Harbour yard.");
});
