/** A picture alone (#2866): what the app over the fake does not reach, a page opened ahead and a mark with nowhere to go. */
import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, test, vi } from "vitest";

import type { LooseFile, PictureMark } from "../../ipc/entity";
import { pageContext } from "../kept-pages.svelte";
import TfPicture from "./TfPicture.svelte";
import { waitFor } from "../../shell/test-wait";

const FILE: LooseFile = { key: "model-load", path: "Load/model", content_type: "image/png", unchanging: true };
const MARKS: PictureMark[] = [
  { x: 10, y: 5, width: 20, height: 10, label: "1", tone: "ok" },
  { x: 40, y: 5, width: 20, height: 10, label: "2", tone: "err", count: 3 },
];

let drawn: ReturnType<typeof mount> | null = null;
afterEach(() => {
  if (drawn !== null) void unmount(drawn);
  drawn = null;
  document.body.innerHTML = "";
  Reflect.deleteProperty(URL, "createObjectURL");
  Reflect.deleteProperty(URL, "revokeObjectURL");
});

test("a page opened ahead or kept hidden reads no picture until it is shown, and shown again reads it no second time", async () => {
  URL.createObjectURL = () => "blob:1";
  URL.revokeObjectURL = () => undefined;
  let visible = $state(false);
  const bytes = vi.fn(() => Promise.resolve({ read: { outcome: "read" as const }, bytes: new Uint8Array([1]) }));
  drawn = mount(TfPicture, {
    target: document.body,
    props: { file: FILE, width: 100, height: 50, marks: MARKS, reads: { bytes }, hrefAt: () => "#/x" },
    context: pageContext(() => visible),
  });
  flushSync();
  expect(bytes).not.toHaveBeenCalled();
  visible = true;
  flushSync();
  await waitFor(() => expect(document.querySelector("img")).not.toBeNull());
  visible = false;
  flushSync();
  visible = true;
  flushSync();
  expect(bytes).toHaveBeenCalledTimes(1);
  // They name no view state, so they are drawn and no press reaches them, and no tip, so each is called what its badge says.
  const marks = [...document.querySelectorAll<HTMLElement>(".tf-picture-mark")];
  expect(marks.map((mark) => [mark.tagName, mark.getAttribute("aria-label"), mark.getAttribute("title"), mark.style.left, mark.style.top])).toEqual([
    ["SPAN", "1", null, "10%", "10%"],
    ["SPAN", "2, 3 times", null, "40%", "10%"],
  ]);
});

test("inline, where no card is drawn, a mark says its tip on hover, as a link and with nowhere to go (#3016)", async () => {
  URL.createObjectURL = () => "blob:1";
  URL.revokeObjectURL = () => undefined;
  const marks: PictureMark[] = [
    { ...MARKS[0]!, tip: "Open, step 1 of 2", state: { step: ["0"] } },
    { ...MARKS[1]!, tip: "Close, step 2 of 2" },
  ];
  const bytes = () => Promise.resolve({ read: { outcome: "read" as const }, bytes: new Uint8Array([1]) });
  drawn = mount(TfPicture, {
    target: document.body,
    props: { file: FILE, width: 100, height: 50, marks, reads: { bytes }, hrefAt: () => "#/x" },
    context: pageContext(() => true),
  });
  flushSync();
  await vi.waitFor(() => expect(document.querySelector("img")).not.toBeNull());
  expect([...document.querySelectorAll(".tf-picture-mark")].map((mark) => [mark.tagName, mark.getAttribute("title"), mark.getAttribute("aria-label")])).toEqual([
    ["A", "Open, step 1 of 2", "Open, step 1 of 2"],
    ["SPAN", "Close, step 2 of 2", "Close, step 2 of 2"],
  ]);
});
