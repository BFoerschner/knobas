/**
 * A long wait's bar takes no room of its own (#3004): where it comes and goes beside something drawn it is out of the
 * row's flow, or in a cell that is already as tall. jsdom lays nothing out, so the stylesheets are read.
 */
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { expect, test } from "vitest";

const sheet = (name: string) => readFileSync(resolve("src/lib/tf/css", name), "utf8").replace(/\/\*[\s\S]*?\*\//g, "");
/** What the rules whose whole selector is `selector` set, in `css`. */
function decls(css: string, selector: string): Record<string, string> {
  const out: Record<string, string> = {};
  for (const [, selectors, body] of css.matchAll(/([^{}]+)\{([^{}]*)\}/g)) {
    if (!selectors!.split(",").some((one) => one.trim() === selector)) continue;
    for (const [, prop, value] of body!.matchAll(/([\w-]+):\s*([^;]+)/g)) out[prop!] = value!.trim();
  }
  return out;
}

test("the status bar's and a rail row's bar stand out of the row, over its padding, and let a press through", () => {
  const foot = decls(sheet("chrome.css"), ".tf-status > .tf-prog");
  expect(foot).toMatchObject({ position: "absolute", "pointer-events": "none", bottom: "1px" });
  expect(decls(sheet("chrome.css"), ".tf-status")["position"]).toBe("relative");
  // 4 px of track and the 1 px under it fit the status bar's 6 px of padding.
  expect(decls(sheet("chrome.css"), ".tf-status")["padding"]).toBe("6px 14px");
  expect(decls(sheet("chrome.css"), ".tf-prog-track")["height"]).toBe("4px");

  // A sync's words stand over the line's own, which hold its width.
  expect(decls(sheet("chrome.css"), ".tf-status .tf-healthy > .tf-now")).toMatchObject({ position: "absolute", inset: "0" });
  expect(decls(sheet("chrome.css"), ".tf-status .tf-healthy.tf-syncing > span:not(.tf-now)")).toEqual({ visibility: "hidden" });

  expect(decls(sheet("blocks.css"), ".tf-prl-row > .tf-prog")).toMatchObject({ position: "absolute", "pointer-events": "none" });
});

test("beside a failure on a narrow window the status line keeps its room at rest as during a sync", () => {
  const narrow = /@media \(max-width: 1150px\) \{([\s\S]*?\})\s*\}/.exec(sheet("narrow.css"))?.[1] ?? "";
  expect(decls(narrow, ".tf-status:has(.tf-bad) > .tf-healthy")).toEqual({ "min-width": "130px" });
  expect(narrow).not.toMatch(/tf-syncing|display/);
});

test("a source's header line and its sync's bar share one cell, the line keeping its room while the bar is drawn", () => {
  const css = sheet("settings.css");
  // The track, the gap and the line of words: 4 + 6 + 18.
  expect(decls(css, ".tf-stg-subline")).toMatchObject({ display: "grid", "min-height": "28px" });
  expect(decls(sheet("chrome.css"), ".tf-prog-n")).toMatchObject({ height: "18px", "margin-top": "6px" });
  for (const child of ["p", ".tf-prog"]) expect(decls(css, `.tf-stg-subline > ${child}`)["grid-area"]).toBe("1 / 1");
  expect(decls(css, ".tf-stg-subline:has(> .tf-prog) > p")).toEqual({ visibility: "hidden" });
});
