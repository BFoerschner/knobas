/**
 * A long wait's bar (#2980, the design system's *A long wait's bar*): a share of the track filled and counted when the
 * total is known, an indeterminate track when it is not, and never a `<progress>`.
 */
import { flushSync, mount, unmount, type ComponentProps } from "svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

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
  vi.useRealTimers();
});

type Props = ComponentProps<typeof TfProgress>;

/** A bar whose wait is known to be long, so it draws at once. */
function bar(props: Props) {
  view = mount(TfProgress, { target, props: { long: true, ...props } });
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

/** Whether anything at all is drawn. */
const drawn = () => target.querySelector(".tf-prog") !== null;
const later = (ms: number) => {
  vi.advanceTimersByTime(ms);
  flushSync();
};

test("a wait over within 400 ms draws nothing; one that goes on draws from then", () => {
  vi.useFakeTimers();
  view = mount(TfProgress, { target, props: { label: "Syncing Harbour yard" } });
  flushSync();
  expect(target.textContent).toBe("");
  later(399);
  expect(drawn()).toBe(false);
  // Over before it was due: nothing was ever drawn, and nothing comes after.
  unmount(view);
  view = null;
  later(1_000);
  expect(drawn()).toBe(false);

  view = mount(TfProgress, { target, props: { label: "Syncing Harbour yard" } });
  flushSync();
  later(400);
  expect(drawn()).toBe(true);
});

test("a wait that began before the bar's place opened counts from its own start", () => {
  vi.useFakeTimers();
  // The fake clock's own start.
  const began = 0;
  later(300);
  view = mount(TfProgress, { target, props: { label: "Syncing Quay", since: began } });
  flushSync();
  expect(drawn()).toBe(false);
  later(100);
  expect(drawn()).toBe(true);
  unmount(view);

  // One already 400 ms old draws in its first frame.
  view = mount(TfProgress, { target, props: { label: "Syncing Quay", since: began } });
  flushSync();
  expect(drawn()).toBe(true);
});

test("one wait over and a newer one going waits anew: the bar follows the start it is given", () => {
  vi.useFakeTimers();
  const props = $state<Props>({ label: "Syncing 2 sources", since: 0, row: true });
  view = mount(TfProgress, { target, props });
  flushSync();
  later(200);
  // The older one ends at 200 ms; the one left began at 150.
  props.since = 150;
  flushSync();
  later(300);
  expect(drawn()).toBe(false);
  later(50);
  expect(drawn()).toBe(true);
  props.since = 540;
  flushSync();
  expect(drawn()).toBe(false);
  later(1_000);
  expect(drawn()).toBe(true);
  // One of several over, and another as old: the bar stays in the same frame.
  props.since = 900;
  flushSync();
  expect(drawn()).toBe(true);
});

test("the row form is the track alone, its count read out by name", () => {
  const track = bar({ done: 12, total: 48, label: "Syncing Harbour yard", row: true });

  expect(track.getAttribute("aria-label")).toBe("Syncing Harbour yard");
  expect(track.getAttribute("aria-valuenow")).toBe("12");
  expect(line()).toBeNull();
});

test("the arrowhead says there is somewhere to go, and is whole once the track is", () => {
  let track = bar({ done: 41, total: 89, label: "Downloading", row: true, arrow: true });
  expect(track.classList.contains("tf-prog-go")).toBe(true);
  expect(track.classList.contains("tf-prog-whole")).toBe(false);
  unmount(view!);

  track = bar({ done: 89, total: 89, label: "Downloading", row: true, arrow: true });
  expect(track.classList.contains("tf-prog-whole")).toBe(true);
});

test("a track that measures nothing now is empty, still, and no progress bar to a screen reader", () => {
  view = mount(TfProgress, { target, props: { label: null, row: true, long: true, arrow: true } });
  flushSync();

  const track = target.querySelector<HTMLElement>(".tf-prog-track")!;
  expect(track.hasAttribute("role")).toBe(false);
  expect(track.classList.contains("tf-prog-any")).toBe(false);
  expect(track.querySelector<HTMLElement>(".tf-prog-fill")?.style.width).toBe("0%");
});
