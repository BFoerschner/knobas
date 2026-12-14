import { flushSync } from "svelte";
import { describe, expect, it } from "vitest";
import type { KeptStorage } from "../kept-value";
import { createPageSwitches, ownSwitches } from "./page-switches.svelte";

/** A `localStorage` of its own, which a second store over it reads as a reload would. */
function memory(): KeptStorage & { held: Map<string, string> } {
  const held = new Map<string, string>();
  return {
    held,
    getItem: (key) => held.get(key) ?? null,
    setItem: (key, value) => void held.set(key, value),
    removeItem: (key) => void held.delete(key),
  };
}

describe("a page's switches (#2944)", () => {
  it("are off or on as their view says until set, and kept for the page across a reload", () => {
    const storage = memory();
    const switches = createPageSwitches(() => storage)("orchestra:process");
    expect(switches.on("step_by_step.clock", false)).toBe(false);
    expect(switches.on("step_by_step.panel", true)).toBe(true);
    switches.set("step_by_step.clock", true);
    switches.set("step_by_step.panel", false);
    expect(switches.on("step_by_step.clock", false)).toBe(true);

    const reloaded = createPageSwitches(() => storage)("orchestra:process");
    expect(reloaded.on("step_by_step.clock", false)).toBe(true);
    expect(reloaded.on("step_by_step.panel", true)).toBe(false);
    expect(createPageSwitches(() => storage)("fixture:yard").on("step_by_step.clock", false), "another page's are its own").toBe(false);
  });

  it("are reactive: a view drawn from one redraws when it is set", () => {
    const switches = createPageSwitches(() => memory())("fixture:yard");
    let seen: boolean[] = [];
    const stop = $effect.root(() => {
      $effect(() => {
        seen.push(switches.on("step_by_step.every", false));
      });
    });
    flushSync();
    switches.set("step_by_step.every", true);
    flushSync();
    expect(seen).toEqual([false, true]);
    stop();
    seen = [];
  });

  it("cost only the memory where storage holds rubbish or throws", () => {
    const rubbish = memory();
    rubbish.held.set("knobas.page-switches.fixture:yard", "{not json");
    expect(createPageSwitches(() => rubbish)("fixture:yard").on("step_by_step.panel", true)).toBe(true);
    const throwing: KeptStorage = {
      getItem: () => {
        throw new Error("blocked");
      },
      setItem: () => {
        throw new Error("blocked");
      },
      removeItem: () => {},
    };
    const switches = createPageSwitches(() => throwing)("fixture:yard");
    switches.set("step_by_step.clock", true);
    expect(switches.on("step_by_step.clock", false), "kept for this run").toBe(true);
  });

  it("of a detail, which has no page, last as long as it is drawn", () => {
    const switches = ownSwitches();
    switches.set("step_by_step.panel", false);
    expect(switches.on("step_by_step.panel", true)).toBe(false);
    expect(ownSwitches().on("step_by_step.panel", true)).toBe(true);
  });
});

