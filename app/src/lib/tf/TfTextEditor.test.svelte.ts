/**
 * The shared text editor (#2881): the Code page's *Edit* draws it, and a form
 * field may (spec #2879). Mounted alone, as a host does: the text handed in,
 * each edit handed back.
 */
import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, test } from "vitest";

import TfTextEditor from "./TfTextEditor.svelte";

let target: HTMLElement;
let view: ReturnType<typeof mount> | null = null;

beforeEach(() => {
  target = document.createElement("div");
  document.body.appendChild(target);
});

afterEach(() => {
  if (view) unmount(view);
  view = null;
  target.remove();
});

const area = () => target.querySelector<HTMLTextAreaElement>(".tf-editor textarea")!;
const numbers = () => target.querySelector(".tf-editor .tf-nums")!.textContent;

function type(value: string) {
  area().value = value;
  area().dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
}

test("draws the text with a line number for each line, under the name it is given", () => {
  view = mount(TfTextEditor, { target, props: { text: "one\ntwo\n", label: "Edit notes.txt", onedit: () => {} } });
  flushSync();
  expect(area().value).toBe("one\ntwo\n");
  expect(area().getAttribute("aria-label")).toBe("Edit notes.txt");
  expect(area().getAttribute("spellcheck")).toBe("false");
  expect(area().rows).toBe(3);
  expect(numbers()).toBe("1\n2\n3");
  expect(target.querySelector(".tf-editor .tf-nums")!.getAttribute("aria-hidden")).toBe("true");
});

test("hands each edit to its host, and the numbers follow the text the host hands back", () => {
  const edits: string[] = [];
  const props = $state({ text: "a", label: "Edit a", onedit: (text: string) => edits.push(text) });
  view = mount(TfTextEditor, { target, props });
  flushSync();
  expect(numbers()).toBe("1");
  type("a\nb\nc");
  expect(edits).toEqual(["a\nb\nc"]);
  props.text = edits.at(-1)!;
  flushSync();
  expect(numbers()).toBe("1\n2\n3");
  expect(area().rows).toBe(3);
});

test("an empty text is one numbered line", () => {
  view = mount(TfTextEditor, { target, props: { text: "", label: "Edit empty", onedit: () => {} } });
  flushSync();
  expect(numbers()).toBe("1");
  expect(area().rows).toBe(1);
});
