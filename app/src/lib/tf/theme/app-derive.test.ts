/**
 * The window colours knobas derives (ADR-0055), and the mark for something that went wrong under a row (#3044): one
 * colour of its own between Passed and Attention, in knobas's two themes and in any theme it is derived for.
 */
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { expect, test } from "vitest";
import { APP_KEYS, FOLD, TOKEN } from "./app-roles";
import { failures } from "./app-check";
import { derive, KNOBAS } from "./app-derive";
import { BUILTINS } from "./builtins";
import { contrast, toOklch } from "./colour";

const CSS = join(__dirname, "../css");
const tokens = readFileSync(join(CSS, "tokens.css"), "utf8");

/** The fallback `tokens.css` gives a token on one side: `--ok: var(--ok-light, #1F7444)`. */
const fallbacks = (token: string, side: "light" | "dark") =>
  [...tokens.matchAll(new RegExp(`${token}: var\\(${token}-${side}, (#[0-9A-F]{6})\\)`, "g"))].map((m) => m[1]);

test("every colour knobas holds for its own two themes is the fallback tokens.css draws, on each of its dark blocks", () => {
  for (const [key, token] of APP_KEYS) {
    if (key === "selection") continue;
    const light = fallbacks(token, "light");
    const dark = fallbacks(token, "dark");
    // A fallback that is another token (`--fill: var(--fill-light, var(--ink))`) has no hex to hold.
    if (light.length > 0) expect([key, light]).toEqual([key, [KNOBAS.light[key]]]);
    if (dark.length > 0) expect([key, dark]).toEqual([key, [KNOBAS.dark[key], KNOBAS.dark[key]]]);
  }
  expect(fallbacks("--below", "light")).toEqual(["#656800"]);
  expect(fallbacks("--on-ink-below", "dark")).toEqual(["#323A00", "#323A00"]);
});

/** How far round the hue circle `b` is from `a`, in degrees, signed the short way. */
const turn = (a: string, b: string) => {
  let d = ((toOklch(b)[2] - toOklch(a)[2]) * 180) / Math.PI;
  if (d > 180) d -= 360;
  if (d < -180) d += 360;
  return d;
};

test("the mark is one colour of its own between Passed and Attention, read on every surface and on a selected row (#3044)", () => {
  for (const kind of ["light", "dark"] as const) {
    const K = KNOBAS[kind];
    const whole = turn(K.ok, K.warn);
    const part = turn(K.ok, K.below);
    // Strictly between the two hues, near the middle: neither Passed's green nor Attention's yellow, nor Failed's red.
    expect(part / whole).toBeGreaterThan(0.35);
    expect(part / whole).toBeLessThan(0.65);
    expect(new Set([K.ok, K.warn, K.err, K.info, K.below]).size).toBe(5);
    for (const ground of [K.paper, K.sheet, K.sheet2]) expect(contrast(K.below, ground)).toBeGreaterThanOrEqual(4.5);
    expect(contrast(K.onInkBelow, K.selRow)).toBeGreaterThanOrEqual(4.5);
    // knobas's own value is what the rule gives from knobas's own Passed and Attention.
    const { colours } = derive(kind, { ok: K.ok, warn: K.warn, selRow: K.selRow });
    expect([colours.below, colours.onInkBelow]).toEqual([K.below, K.onInkBelow]);
    expect(failures(K).filter((f) => f.key === "below" || f.key === "onInkBelow")).toEqual([]);
  }
  expect(FOLD).toContain("below");
  expect(FOLD).toContain("onInkBelow");
  expect(TOKEN.below).toBe("--below");
});

test("a theme that sets its own Passed and Attention gets a mark between its two, readable on its surfaces (#3044)", () => {
  for (const theme of BUILTINS) {
    const { colours: c, derived } = derive(theme.kind, theme.app);
    expect(derived.has("below")).toBe(true);
    const whole = turn(c.ok, c.warn);
    if (Math.abs(whole) > 20) {
      const part = turn(c.ok, c.below);
      expect([theme.id, part / whole > 0.2 && part / whole < 0.8]).toEqual([theme.id, true]);
    }
    for (const ground of [c.paper, c.sheet, c.sheet2]) expect([theme.id, contrast(c.below, ground) >= 4.5]).toEqual([theme.id, true]);
  }
});

test("the glyph's mark, its corner dot and the call tree's dot all draw in --below, never in a state's tone (#3044)", () => {
  const builds = readFileSync(join(CSS, "builds.css"), "utf8");
  expect(builds).toContain(".tf-rg .tf-rg-below { fill: var(--below);");
  expect(builds).toContain(".tf-rg-below { color: var(--below); }");
  expect(tokens).toContain(".tf-dot.tf-below { background: var(--below); }");
  // A selected row re-declares it for the ink, as it does the states.
  for (const file of ["builds.css", "chrome.css", "code.css", "blocks.css"])
    expect([file, readFileSync(join(CSS, file), "utf8").includes("--below: var(--on-ink-below);")]).toEqual([file, true]);
});
