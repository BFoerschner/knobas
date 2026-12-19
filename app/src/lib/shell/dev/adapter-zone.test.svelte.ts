/**
 * The zone a view's times are said in (#3002) over the fake: with the machine in Europe/Berlin (`vite.config.ts`) and a
 * view in `UTC`, every time of the view is UTC's, its title names both clocks, and the page says *Times in UTC* once,
 * beside the *Live* control, on every tab. A view in the reader's own zone, in none or in one nobody knows is as before.
 */
import { expect, test } from "vitest";

import type { SourceView } from "../../ipc/entity";
import { openPage, press, shown, stepByStep, stepSwitches, text, timeline, until, usePageHarness, YARD, type Handlers } from "./page-harness";

usePageHarness();

/** A done *Load*, five steps. */
const LOAD = "feeder-89806315";
const at = (tab: string) => `${YARD}/transfer/${LOAD}${tab === "" ? "" : `?tab=${tab}`}`;

/** Every read of the page and every draw from the mirror says its times in `zone`. */
const inZone =
  (zone: string) =>
  (handlers: Handlers): Handlers => {
    const named = (view: unknown) => (view === null || view === undefined ? view : { ...(view as SourceView), zone });
    return {
      ...handlers,
      page_view: async (args: Record<string, unknown>) => named(await handlers["page_view"]!(args)),
      page_held: async (args: Record<string, unknown>) => named(await handlers["page_held"]!(args)),
    };
  };

const times = () => [...(shown()?.querySelectorAll<HTMLTimeElement>("time") ?? [])];
/** The words of the page that name a zone, with what stands after them. */
const words = () => [...(shown()?.querySelectorAll(".tf-live-zone") ?? [])].map((one) => ({ said: text(one), before: one.nextElementSibling?.querySelector(".tf-live") !== null }));
const pad = (n: number) => String(n).padStart(2, "0");
/** The clock of `iso` in UTC and in Berlin, whose winter time is an hour ahead. */
const clocks = (iso: string) => {
  const on = new Date(iso);
  const rest = `:${pad(on.getUTCMinutes())}:${pad(on.getUTCSeconds())}.${String(on.getUTCMilliseconds()).padStart(3, "0")}`;
  return { utc: `${pad(on.getUTCHours())}${rest}`, here: `${pad((on.getUTCHours() + 1) % 24)}${rest}` };
};

test("a timeline in UTC says UTC's clock, its titles both, and the page says the zone once, on every tab", async () => {
  await openPage(at("trace"), inZone("UTC"));
  await until(() => timeline().length > 2, "the trace never drew");
  const entries = times().filter((one) => one.closest(".tf-tl-at") !== null);
  expect(entries.length).toBe(timeline().length);
  for (const entry of entries) {
    const { utc, here } = clocks(entry.dateTime);
    expect(text(entry)).toBe(utc);
    expect(entry.title).toBe(`${utc} UTC · ${here} here`);
  }
  expect(words()).toEqual([{ said: "Times in UTC", before: true }]);
  for (const tab of ["Overview", "Messages", "Variables", "Changes", "Diagram"]) {
    press([...shown()!.querySelectorAll<HTMLAnchorElement>(".tf-tabs a")].find((one) => text(one) === tab)!);
    await until(() => text(shown()?.querySelector('.tf-tabs a[aria-current="page"]')) === tab, `${tab} never opened`);
    expect(words(), tab).toEqual([{ said: "Times in UTC", before: true }]);
  }
});

test("the overview's tables and its call tree say UTC too, a cell from a start in its title", async () => {
  await openPage(at(""), inZone("UTC"));
  await until(() => shown()?.querySelector(".tf-ctree time") !== null && times().length > 10, "the overview never drew");
  for (const one of times()) expect(one.title, one.outerHTML).toMatch(/ UTC · .* here$/);
  const began = times().find((one) => text(one) === "+10.00 s")!;
  const { utc, here } = clocks(began.dateTime);
  expect(began.title).toBe(`${utc} UTC · ${here} here`);
  const started = shown()!.querySelector<HTMLTimeElement>(".tf-ctree time")!;
  expect(text(started)).toBe(clocks(started.dateTime).utc.slice(0, 5));
  const span = shown()!.querySelector<HTMLElement>(".tf-span[title]")!;
  expect(span.title).toMatch(/^\d\d:\d\d to \d\d:\d\d UTC · \d\d:\d\d to \d\d:\d\d here/);
});

test("Step by step's clock times follow the zone, and the time since the run began says no clock", async () => {
  await openPage(at("variables"), inZone("UTC"));
  await until(() => stepByStep().length > 0, "the steps never drew");
  const began = () => [...stepByStep.element()!.querySelectorAll<HTMLTimeElement>(".tf-sbs-row time")];
  expect(began().map((one) => one.title)).toEqual(["", "", "", "", ""]);
  stepSwitches.press("Clock times");
  await until(() => !stepByStep()[0]![2]!.startsWith("+"), "Clock times never said the clock");
  for (const one of began()) {
    const { utc, here } = clocks(one.dateTime);
    expect(text(one)).toBe(utc);
    expect(one.title).toBe(`${utc} UTC · ${here} here`);
  }
});

test.each([["the reader's own zone", "Europe/Berlin"], ["a zone nobody knows", "Europe/Berln"]])("a view in %s says the reader's clock and no word", async (_, zone) => {
  await openPage(at("trace"), inZone(zone));
  await until(() => timeline().length > 2, "the trace never drew");
  for (const entry of times().filter((one) => one.closest(".tf-tl-at") !== null)) {
    expect(text(entry)).toBe(clocks(entry.dateTime).here);
    expect(entry.hasAttribute("title")).toBe(false);
  }
  expect(words()).toEqual([]);
});

test("a view with no head says the zone in the bar that stands in for it", async () => {
  const view: SourceView = { zone: "UTC", actions: [], sections: [{ id: "page", title: "Yard", count: null, deferred: false, blocks: [{ type: "text", text: "Nothing here.", markdown: false }] }] };
  await openPage(`${YARD}/somewhere`, (handlers) => ({ ...handlers, page_view: () => view }));
  await until(() => text(shown()).includes("Nothing here."), "the view never drew");
  expect(words()).toEqual([{ said: "Times in UTC", before: true }]);
  expect(shown()!.querySelector(".tf-live-bar .tf-live-zone")).not.toBeNull();
});
