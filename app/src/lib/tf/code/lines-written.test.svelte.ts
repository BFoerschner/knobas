/**
 * A drawn line's text is built again only when what that line draws changes (#2887): an answer of the highlighter for
 * other lines, or a step of *Find in file* on another line, leaves its nodes as they stand.
 */
import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, test } from "vitest";

import { plainPort, type LineTokens, type RenderPort } from "../../render/port";
import TfLines from "./TfLines.svelte";

const target = document.createElement("div");
let view: ReturnType<typeof mount> | null = null;
afterEach(() => {
  if (view) unmount(view);
  view = null;
  target.remove();
});

const tokens = (...runs: [string, string][]) => runs as unknown as LineTokens;
/** The text's element of line `n`. */
const textOf = (n: number) => target.querySelector(`.tf-l[data-n="${n}"]`)!.lastElementChild!;

test("tokens for one line, and a find's step on another, build no other line again", () => {
  let answer: (from: number, lines: LineTokens[]) => void = () => {};
  const render = {
    ...plainPort,
    highlight: (_asked: unknown, heard: { onLines: (from: number, lines: LineTokens[]) => void }) => {
      answer = (from, lines) => heard.onLines(from, lines);
      return { focus: () => {}, cancel: () => {} };
    },
  } as unknown as RenderPort;
  document.body.append(target);
  view = mount(TfLines, { target, props: { text: "let one = 1;\nlet two = 2;\nlast\n", path: "a.ts", render } });
  flushSync();
  expect(textOf(1).textContent).toBe("let one = 1;");

  const plain = [2, 3].map((n) => textOf(n).firstChild);
  answer(0, [tokens(["let", "kw"], [" one = 1;", ""])]);
  flushSync();
  expect(textOf(1).innerHTML).toBe('<span class="tf-hl-kw">let</span> one = 1;');
  expect([2, 3].map((n) => textOf(n).firstChild)).toEqual(plain);
  expect(textOf(2).firstChild).toBe(plain[0]);

  const field = target.querySelector<HTMLInputElement>("input[aria-label='Find in file']")!;
  field.value = "let";
  field.dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
  expect(target.querySelectorAll("mark").length).toBe(2);
  expect(textOf(1).querySelector("mark")!.className).toBe("tf-hl-kw tf-curm");
  const last = textOf(3).firstChild;
  expect(last, "a line with no hit stands as it was").toBe(plain[1]);
  field.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
  flushSync();
  expect(textOf(2).querySelector("mark.tf-curm")?.textContent).toBe("let");
  expect(textOf(3).firstChild).toBe(last);
});
