/** The steps bar's fitting of step names to its width (#1003; shared since #2791). */
import { expect, test } from "vitest";

import type { Step } from "../ipc/entity";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";

import { blockSegments, fitSteps, openSteps, isCommand, MARKED, SEGMENT_FILL, TONE_SEGMENT, type SegmentState } from "./steps-bar";
import { KNOBAS } from "./theme/app-derive";
import { APART } from "./theme/app-check";
import { deltaE, simulate } from "./theme/colour";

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

test("a Steps block's five tones draw five segments: Builds' own where a tone means what they do, and two of its own (#2792)", () => {
  expect(TONE_SEGMENT).toEqual({ ok: "ok", err: "err", info: "run", muted: "muted", warn: "warn" });
  expect(new Set(Object.values(TONE_SEGMENT)).size).toBe(5);
});

test("each segment's fill is the one builds.css draws, and a block's five and Builds' four are told apart under every colour blindness (#2792, #2809)", () => {
  const css = readFileSync(resolve(process.cwd(), "src/lib/tf/css/builds.css"), "utf8");
  const drawn = (state: SegmentState) => {
    const rule = state === "ok" ? /^\.tf-sbseg \{ fill: var\(--([a-z-]+)\); \}$/m : new RegExp(`^\\.tf-sbseg\\.tf-${state} \\{ fill: var\\(--([a-z-]+)\\); \\}$`, "m");
    return css.match(rule)?.[1];
  };
  // The theme's key, as `tokens.css` spells its custom property: `okBg` is `--ok-bg`.
  const property = (key: string) => key.replace(/[A-Z]/g, (c) => `-${c.toLowerCase()}`);
  const states = Object.keys(SEGMENT_FILL) as SegmentState[];
  expect(states.map(drawn)).toEqual(states.map((state) => property(SEGMENT_FILL[state])));
  // A marked state is drawn with a dashed edge as well as its fill.
  expect(css).toMatch(/^\.tf-sbseg:is\(\.tf-wait, \.tf-warn, \.tf-muted\) \{ stroke: var\(--sheet\); stroke-width: 4px; stroke-dasharray: 5 3; \}$/m);
  expect([...MARKED].sort()).toEqual(["muted", "wait", "warn"]);
  // Every pair of one bar's states whose fills read close under a colour blindness is told apart by the mark: one has
  // it and the other not. A *Steps* block draws its five, the Builds run page its four (#2809: a passed step and one
  // not started read alike in knobas Dark under all three, and in knobas Light under tritanopia).
  const bars = { block: Object.values(TONE_SEGMENT), builds: ["ok", "err", "run", "wait"] as SegmentState[] };
  const close: string[] = [];
  for (const [bar, states] of Object.entries(bars))
    for (const kind of ["light", "dark"] as const)
      for (const vision of ["protan", "deutan", "tritan"] as const)
        for (const [i, a] of states.entries())
          for (const b of states.slice(i + 1)) {
            const [ca, cb] = [KNOBAS[kind][SEGMENT_FILL[a]], KNOBAS[kind][SEGMENT_FILL[b]]];
            if (deltaE(simulate(ca, vision), simulate(cb, vision)) < APART && MARKED.has(a) === MARKED.has(b)) close.push(`${bar}, ${kind} ${vision}: ${a} and ${b}`);
          }
  expect(close).toEqual([]);
});

test("a loop shares the bar by the root of its passes, so a hundred of them leave the other steps their room (#2865)", () => {
  const pass = { label: "B01", tone: "ok" } as const;
  const segments = blockSegments([
    { name: "Open", tone: "ok", tip: "Open" },
    { name: "Scan", tone: "info", tip: "Scan", passes: [...Array.from({ length: 63 }, () => pass), { ...pass, label: "B64", tone: "err" }] },
    { name: "Close", tone: "ok", tip: "Close" },
  ]);
  // The root of 64 passes is 8 shares beside the two of one each; the loop stands in its last pass's tone.
  expect(segments.map(({ name, state, x, width, passes }) => [name, state, x, width, passes?.length])).toEqual([
    ["Open", "ok", 0, 10, undefined],
    ["Scan ×64", "err", 10, 80, 64],
    ["Close", "ok", 90, 10, undefined],
  ]);
});

test("a loop drawn from a part of a longer whole says how many of its passes are shown", () => {
  const loop = (n: number) => [{ name: "Place to Weigh", tone: "ok" as const, tip: "", passes: Array.from({ length: n }, () => ({ label: "6", tone: "ok" as const })) }];
  // As *Step by step*'s row says how often a loop ran (#2976).
  expect(blockSegments(loop(125), true)[0]!.name).toBe("Place to Weigh ×125 shown");
  expect(blockSegments(loop(1), true)[0]!.name).toBe("Place to Weigh ×1 shown");
  expect(blockSegments(loop(1250))[0]!.name).toBe("Place to Weigh ×1,250");
});

test("a Steps block's steps share the bar equally before fitting, in order, each its tip (#2792)", () => {
  const segments = blockSegments([
    { name: "Load", tone: "ok", tip: "Load, done" },
    { name: "Weigh", tone: "ok", tip: "Weigh, done" },
    { name: "Seal", tone: "info", tip: "Seal, running", state: { tab: ["trace"] } },
    { name: "Sail", tone: "warn", tip: "Sail, waiting" },
  ]);
  expect(segments.map(({ name, state, tip, x, width }) => [name, state, tip, x, width])).toEqual([
    ["Load", "ok", "Load, done", 0, 25],
    ["Weigh", "ok", "Weigh, done", 25, 25],
    ["Seal", "run", "Seal, running", 50, 25],
    ["Sail", "warn", "Sail, waiting", 75, 25],
  ]);
});

test("a step the adapter says is a loop is one, though it ran no pass: ×0 in its own tone, its loop said after its tip (#2976)", () => {
  const [seal, lash] = blockSegments([
    { name: "Seal", tone: "ok", tip: "Seal, step 4 of 5", loop: "once for each customs hold" },
    { name: "Lash", tone: "ok", tip: "Lash, step 3 of 5", loop: "once for each lashing gang", passes: [{ label: "gang 1", tone: "warn" }] },
  ]);
  expect([seal!.name, seal!.state, seal!.tip, seal!.passes]).toEqual(["Seal ×0", "ok", "Seal, step 4 of 5 · once for each customs hold", undefined]);
  expect([lash!.name, lash!.state, lash!.tip, lash!.passes?.length]).toEqual(["Lash ×1", "warn", "Lash, step 3 of 5 · once for each lashing gang", 1]);
  expect(seal!.width, "one share each").toBe(50);
});

test("the open step is the one whose every key the address holds, or whose pass's is (#2976)", () => {
  const steps: Step[] = [
    { name: "Open", tone: "ok", tip: "", state: { tab: ["changes"], step: ["0"] } },
    { name: "Count", tone: "ok", tip: "", state: { tab: ["changes"], step: ["1"] }, passes: [
      { label: "B01", tone: "ok", state: { tab: ["changes"], step: ["1/2"] } },
      { label: "B02", tone: "ok", state: { tab: ["changes"], step: ["1/5"] } },
    ] },
    { name: "Close", tone: "ok", tip: "" },
  ];
  const named = (open: Set<unknown>) => steps.flatMap((step) => [open.has(step) ? step.name : [], ...(step.passes ?? []).map((pass) => (open.has(pass) ? pass.label! : []))]).flat();
  expect(named(openSteps(steps, { tab: ["changes"], step: ["0"] }))).toEqual(["Open"]);
  expect(named(openSteps(steps, { tab: ["changes"], step: ["1/5"] }))).toEqual(["B02"]);
  expect(named(openSteps(steps, { tab: ["trace"], step: ["0"] })), "on another tab, none").toEqual([]);
  expect(named(openSteps(steps, {})), "a step that names nothing is never open").toEqual([]);
});
