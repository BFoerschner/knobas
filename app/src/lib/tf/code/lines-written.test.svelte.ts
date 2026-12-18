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
  view = mount(TfLines, { target, props: { text: "let one = 1;\nlet two = 2;\nlet three\nlast\n", path: "a.ts", render } });
  flushSync();
  expect(textOf(1).textContent).toBe("let one = 1;");

  const plain = [2, 4].map((n) => textOf(n).firstChild);
  answer(0, [tokens(["let", "kw"], [" one = 1;", ""])]);
  flushSync();
  expect(textOf(1).innerHTML).toBe('<span class="tf-hl-kw">let</span> one = 1;');
  expect([2, 4].map((n) => textOf(n).firstChild)).toEqual(plain);
  expect(textOf(2).firstChild).toBe(plain[0]);

  const field = target.querySelector<HTMLInputElement>("input[aria-label='Find in file']")!;
  field.value = "let";
  field.dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
  expect(target.querySelectorAll("mark").length).toBe(3);
  expect(textOf(1).querySelector("mark")!.className).toBe("tf-hl-kw tf-curm");
  expect(textOf(4).firstChild, "a line with no hit stands as it was").toBe(plain[1]);
  const third = textOf(3).firstChild;
  field.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
  flushSync();
  expect(textOf(2).querySelector("mark.tf-curm")?.textContent).toBe("let");
  expect(target.querySelectorAll("mark.tf-curm").length).toBe(1);
  expect(textOf(3).firstChild, "a hit stepped neither from nor to stands as it was").toBe(third);
});

test("a file refreshed in place moves the hit stepped to, where no line has a token", () => {
  const props = $state({ text: "one\nlet a\nlast\nlet b\n", path: "notes.txt", render: plainPort, typed: "let" });
  document.body.append(target);
  view = mount(TfLines, { target, props });
  flushSync();
  const field = target.querySelector<HTMLInputElement>("input[aria-label='Find in file']")!;
  field.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
  flushSync();
  const current = () => target.querySelector("mark.tf-curm")?.closest<HTMLElement>(".tf-l")?.dataset["n"];
  expect(current()).toBe("4");
  // A hit above both: the second of three is now line 2's.
  props.text = "let one\nlet a\nlast\nlet b\n";
  flushSync();
  expect(current()).toBe("2");
  expect(target.querySelectorAll("mark.tf-curm").length).toBe(1);
});
