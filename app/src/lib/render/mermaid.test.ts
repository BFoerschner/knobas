/**
 * Mermaid itself under jsdom (#2258): the real engine, with the one thing
 * jsdom lacks (text measurement) stubbed to a fixed width per character.
 * The drawings' geometry is meaningless here; what is witnessed is what the
 * engine is configured to emit (security level, labels, colours, errors).
 */
import { beforeAll, expect, test } from "vitest";

import { renderMermaid } from "./mermaid";
import type { Palette } from "./port";

const LIGHT: Palette = {
  dark: false, paper: "#E4E8EC", sheet: "#F7F8F9", sheet2: "#EEF1F4", ink: "#17212B", ink2: "#4B5663",
  rule: "#CBD2D9", mutedBg: "#E6E9EC", mark: "#F6E08F",
};

beforeAll(() => {
  const measure = function (this: SVGElement) {
    return { x: 0, y: 0, width: 8 * (this.textContent?.length ?? 1), height: 16 } as DOMRect;
  };
  Object.assign(SVGElement.prototype, { getBBox: measure, getComputedTextLength: () => 40 });
});

const svgOf = async (code: string, palette = LIGHT) => {
  const answer = await renderMermaid(code, palette);
  if (!("svg" in answer)) throw new Error(`no drawing: ${answer.error}`);
  return answer.svg;
};

test("a click directive binds nothing and its javascript: link is not drawn", async () => {
  const svg = await svgOf('flowchart TD\n  A[Start] --> B[End]\n  click A href "javascript:alert(1)"\n  click B call evil()');
  expect(svg).not.toMatch(/javascript:/i);
  expect(svg).not.toMatch(/\bon[a-z]+=/i);
});
