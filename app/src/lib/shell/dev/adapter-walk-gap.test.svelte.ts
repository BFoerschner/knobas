/**
 * A press on the page a walk's step just left (#2953): `J` sets the address at once and the page learns of it a task
 * later, so until then the drawn page is still the row left, and its tabs' links open that row. Such a press moves the
 * walk back to the row it was made on, and the walk holds. Every press here that is said to be in the gap is made in
 * the same task as the key, with {@link follow}.
 */
import { expect, test } from "vitest";

import { goLaunched } from "../../tf/opener";
import { cells, drawnRows, key, lines, openPage, press, shown, text, until, usePageHarness, YARD } from "./page-harness";

usePageHarness();

/** A done *Load* in the middle of the yard's list. */
const LOAD = "feeder-89806315";
const at = (transfer: string, tab: string) => `${YARD}/transfer/${transfer}?tab=${tab}`;
const tab = (value: string) => shown()!.querySelector<HTMLAnchorElement>(`.tf-tabs a[href$="tab=${value}"]`)!;
const crumbs = () => text(shown()?.querySelector(".tf-crumbs"));
/** What the file list's keys strip says. */
const strip = () => [...(shown()?.querySelectorAll(".tf-filelist-keys span") ?? [])].map(text);

/**
 * A press on `link` that moves the address in the click itself, as Chrome does with a link to a place on the page. jsdom
 * follows one a task later, when the step before it has landed.
 */
function follow(link: HTMLAnchorElement): void {
  const now = (event: MouseEvent) => {
    if (event.defaultPrevented) return;
    event.preventDefault();
    location.hash = link.getAttribute("href")!;
  };
  window.addEventListener("click", now);
  press(link);
  window.removeEventListener("click", now);
}

/** Waits until transfer `on` is drawn on its tab `value`. */
async function drawn(on: string, value: string): Promise<void> {
  await until(
    () => location.hash === at(on, value) && crumbs().includes(`›${on}`) && shown()?.querySelector(".tf-tabs [aria-current=page]")?.getAttribute("href")?.endsWith(`tab=${value}`) === true,
    `${on} never drew its ${value}: ${location.hash}, ${crumbs()}`,
  );
}

/** Opens the yard, the row of {@link LOAD} and its *Trace*, each by a press; answers the keys of the rows from it on. */
async function onTrace(): Promise<string[]> {
  await openPage(YARD);
  const keys = () => drawnRows().map((row) => lines(cells(row)[1])[0]!);
  await until(() => keys().includes(LOAD), "the yard never drew the transfer");
  const from = keys().slice(keys().indexOf(LOAD));
  press(drawnRows()[keys().indexOf(LOAD)]!);
  await until(() => location.hash === `${YARD}/transfer/${LOAD}` && crumbs().includes(`›${LOAD}`) && shown()?.querySelector(".tf-tabs") != null, "the transfer never opened");
  press(tab("trace"));
  await drawn(LOAD, "trace");
  return from;
}

/** The walk stands at {@link LOAD}: *Messages* says the row keys, and `J` opens `next` on it. */
async function walksFromLoad(next: string): Promise<void> {
  await drawn(LOAD, "messages");
  await until(() => strip().length > 0, "Messages never drew its keys");
  expect(strip()).toContain("JK row");
  key("j");
  expect(location.hash, "J goes on from the row the press was made on").toBe(at(next, "messages"));
  await drawn(next, "messages");
}

test("a tab pressed in the same task as J opens it on the row left, and the walk holds there", async () => {
  const [, next] = await onTrace();
  key("j");
  expect(location.hash).toBe(at(next!, "trace"));
  follow(tab("messages"));
  expect(location.hash, "the link opens what it says").toBe(at(LOAD, "messages"));
  await walksFromLoad(next!);
});

test("three J and then a tab, all before the page arrives, leave the walk at the row that was drawn", async () => {
  const [, next, , third] = await onTrace();
  key("j");
  key("j");
  key("j");
  expect(location.hash).toBe(at(third!, "trace"));
  follow(tab("messages"));
  await walksFromLoad(next!);
});

test("the tab already open, pressed in the gap, takes the step back too, though the page stands where it stood", async () => {
  const [, next] = await onTrace();
  let events = 0;
  const heard = new Promise<void>((done) => window.addEventListener("hashchange", function on() {
    if (++events < 2) return;
    window.removeEventListener("hashchange", on);
    done();
  }));
  key("j");
  follow(tab("trace"));
  expect(location.hash).toBe(at(LOAD, "trace"));
  // The page hears of no new address, so there is no draw to wait for: both changes' events are.
  await heard;
  key("j");
  expect(location.hash, "the walk stands at the row left, so J steps on from it").toBe(at(next!, "trace"));
  await drawn(next!, "trace");
});

test("a tab pressed once the next row has drawn keeps the walk at that row", async () => {
  const [, next, after] = await onTrace();
  key("j");
  await drawn(next!, "trace");
  press(tab("messages"));
  await drawn(next!, "messages");
  await until(() => strip().length > 0, "Messages never drew its keys");
  expect(strip()).toContain("JK row");
  key("j");
  expect(location.hash).toBe(at(after!, "messages"));
});

test("the launcher to the row left ends the walk, in the gap as after it", async () => {
  await onTrace();
  key("j");
  goLaunched(at(LOAD, "messages"));
  await drawn(LOAD, "messages");
  await until(() => strip().length > 0, "Messages never drew its keys");
  expect(strip()).toEqual(["[] file"]);
  key("j");
  expect(location.hash, "no walk from the launcher's address").toBe(at(LOAD, "messages"));
});
