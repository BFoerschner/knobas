/**
 * A long wait's bar (#2980, the design system's *A long wait's bar*): a share of the track filled and counted when the
 * total is known, an indeterminate track when it is not, and never a `<progress>`.
 */
import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, test } from "vitest";

import TfProgress from "./TfProgress.svelte";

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

function bar(props: { done?: number | null; total?: number | null; label: string; unit?: string; reading?: string }) {
  view = mount(TfProgress, { target, props });
  flushSync();
  return target.querySelector<HTMLElement>("[role=progressbar]")!;
}

const line = () => target.querySelector(".tf-prog-n")?.textContent ?? null;

test("a known total fills its share of the track and counts under it", () => {
  const track = bar({ done: 2_500, total: 10_000, label: "Reading the items again", unit: "files" });

  expect(track.getAttribute("aria-label")).toBe("Reading the items again");
  expect(track.getAttribute("aria-valuenow")).toBe("2500");
  expect(track.getAttribute("aria-valuemax")).toBe("10000");
  expect(track.querySelector<HTMLElement>(".tf-prog-fill")?.style.width).toBe("25%");
  expect(track.classList.contains("tf-prog-any")).toBe(false);
  expect(line()).toBe("2,500 of 10,000 files");
});

test("no total is an indeterminate track with no value, and the line counts what is done", () => {
  const track = bar({ done: 40, total: null, label: "Reading the files" });

  expect(track.classList.contains("tf-prog-any")).toBe(true);
  expect(track.hasAttribute("aria-valuenow")).toBe(false);
  expect(track.querySelector<HTMLElement>(".tf-prog-fill")?.style.width).toBe("");
  expect(line()).toBe("40 items");
});

test("nothing counted yet draws the track alone; the caller's own words replace the count", () => {
  bar({ label: "Checking" });
  expect(line()).toBeNull();
  unmount(view!);
  view = null;

  bar({ done: 3, total: 4, label: "Downloading", reading: "3 MB of 4 MB" });
  expect(line()).toBe("3 MB of 4 MB");
  expect(target.querySelector("progress")).toBeNull();
});
