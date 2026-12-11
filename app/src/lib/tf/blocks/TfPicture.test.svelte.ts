/** A picture alone (#2866): what the app over the fake does not reach, a page opened ahead and a mark with nowhere to go. */
import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, test, vi } from "vitest";

import type { LooseFile, PictureMark } from "../../ipc/entity";
import { pageContext } from "../kept-pages.svelte";
import TfPicture from "./TfPicture.svelte";

const FILE: LooseFile = { key: "model-load", path: "Load/model", content_type: "image/png", unchanging: true };
const MARKS: PictureMark[] = [{ x: 10, y: 5, width: 20, height: 10, label: "1", tone: "ok" }];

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
  await vi.waitFor(() => expect(document.querySelector("img")).not.toBeNull());
  visible = false;
  flushSync();
  visible = true;
  flushSync();
  expect(bytes).toHaveBeenCalledTimes(1);
  // It names no view state, so it is drawn and no press reaches it.
  const mark = document.querySelector<HTMLElement>(".tf-picture-mark")!;
  expect([mark.tagName, mark.getAttribute("aria-label"), mark.style.left, mark.style.top]).toEqual(["SPAN", "1", "10%", "10%"]);
});
