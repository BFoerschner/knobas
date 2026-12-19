/**
 * A *Timeline* block over the fake (#2794): a transfer's *Trace* tab lists its entries with their times to the
 * millisecond, a step's start drawn as a heading, and a chip that opens its address. Its filter is its own and reads
 * nothing; under the watch new entries join at the end and the drawn ones stay; past the source's limit it says it shows
 * the first and how many there are.
 */
import { expect, test, vi } from "vitest";

import type { SourceView, TimelineEntry, ViewBlock } from "../../ipc/entity";
import { lengthenTraces, LONG, STOPPED_COUNT } from "./fake/views/adapter-page";
import { advanceWatch, changesOf, fakeClock, key, NOON, openPage, press, reads, shown, steps, text, timeline, until, usePageHarness, valueDialog, watchScrolls, YARD, type Handlers } from "./page-harness";

usePageHarness();

/** The yard's only failed transfer, a *Restow* (Unlash, Lift, Lash) that failed at *Lift*, in the Rail lane. */
const FAILED = "rail-89806311";
/** Its address, and its address on the *Trace* tab. */
const AT = `${YARD}/transfer/${FAILED}`;
const TRACE = `${AT}?tab=trace`;

const FAILURE = "Lift failed. The crane did not answer within 30 s.";

/** The tabs the shown page's head draws, the open one marked `*`. */
const tabs = () => [...(shown()?.querySelectorAll("nav.tf-tabs a") ?? [])].map((a) => `${text(a)}${a.getAttribute("aria-current") === "page" ? "*" : ""}`);

test("a transfer has the tabs Overview, Trace, Messages, Variables, Changes and Diagram, and its trace stands on Trace alone", async () => {
  await openPage(AT);
  await until(() => tabs().length > 0, "the tabs never drew");
  expect(tabs()).toEqual(["Overview*", "Trace", "Messages", "Variables", "Changes", "Diagram"]);
  expect(timeline()).toEqual([]);
  press(shown()!.querySelector('nav a[href$="tab=trace"]')!);
  await until(() => timeline().length > 0, "the trace never drew");
  expect(tabs()).toEqual(["Overview", "Trace*", "Messages", "Variables", "Changes", "Diagram"]);
});

test("Trace lists a transfer's entries oldest first to the millisecond, a step's start drawn as a heading", async () => {
  fakeClock();
  await openPage(TRACE);
  await until(() => timeline().length > 0, "the trace never drew");
  const entries = timeline();
  expect(entries.map(({ heading, words }) => [heading, ...words])).toEqual([
    // The messages a step wrote are named by its heading's changes (#2860).
    [true, "Unlash", "Step 1 of 3"],
    [true, "Lift", "Step 2 of 3"],
    [false, "Lift", FAILURE, "Rail lane"],
  ]);
  // The fake's clock stands at noon: each step's heading 120 ms into its second, the failure 600 ms into its own.
  expect(entries.map((entry) => entry.at.replace(/^\d\d:\d\d:\d\d/, "hh:mm:ss"))).toEqual(["hh:mm:ss.120", "hh:mm:ss.120", "hh:mm:ss.600"]);
  expect(entries[1]!.at > entries[0]!.at && entries[2]!.at > entries[1]!.at, "oldest first").toBe(true);
  expect(Date.now()).toBe(NOON);
});

test("a chip opens its address: the failure's lane opens the yard's table scoped to the lane", async () => {
  await openPage(TRACE);
  await until(() => timeline().length === 3, "the trace never drew");
  const [failure] = timeline().slice(-1);
  expect(failure!.opens).toEqual([`${YARD}?scope=rail`]);
  reads.length = 0;
  press(shown()!.querySelector(`a[href="${YARD}?scope=rail"]`)!);
  await until(() => reads.includes("a-yard ?scope=rail"), "the chip's address was never read");
  expect(location.hash).toBe(`${YARD}?scope=rail`);
});

test("the filter answers in the frame after the press and reads nothing: Steps keeps the headings, Problems the problem under its heading", async () => {
  await openPage(TRACE);
  await until(() => timeline().length === 3, "the trace never drew");
  expect(timeline.shows()).toEqual(["Everything*", "Steps", "Problems"]);
  expect(timeline.line()).toBe("");
  reads.length = 0;

  press(timeline.show("Steps"));
  expect(timeline().map((entry) => entry.words[1])).toEqual(["Step 1 of 3", "Step 2 of 3"]);
  expect(timeline.shows()).toEqual(["Everything", "Steps*", "Problems"]);
  expect(timeline.line()).toBe("2 of 3 entries.");

  press(timeline.show("Problems"));
  expect(timeline().map((entry) => entry.words[1])).toEqual(["Step 2 of 3", FAILURE]);
  expect(timeline.line()).toBe("2 of 3 entries.");

  press(timeline.show("Everything"));
  expect(timeline()).toHaveLength(3);
  expect(timeline.line()).toBe("");
  expect(reads, "the filter is the block's own").toEqual([]);
});

/** A view of a head and a timeline of `entries`, holding `total` and leading to `focus` where given. */
function traced(entries: TimelineEntry[], total?: number, focus?: number): SourceView {
  return {
    actions: [],
    sections: [
      {
        id: "page",
        title: "Yard",
        count: null,
        deferred: false,
        blocks: [
          { type: "page_head", crumbs: [], title: "A long one", chip: "running", tone: "info", sub: null, facts: [], actions: [], pace: "2s" },
          { type: "timeline", entries, ...(total === undefined ? {} : { total }), ...(focus === undefined ? {} : { focus }) },
        ],
      },
    ],
  };
}

/** Entry `n` of a running thing's trace: a step's heading every tenth, a warning every seventh, one a second from noon. */
const entry = (n: number): TimelineEntry => ({
  at: new Date(NOON + n * 1000 + 250).toISOString(),
  tone: n % 7 === 6 ? "warn" : "info",
  ...(n % 10 === 0 ? { heading: true } : {}),
  label: `Step ${Math.floor(n / 10) + 1}`,
  text: `Entry ${n}`,
});

/** The fake's handlers with `page_view` answering `view(n)` at the n-th read of the address `path` (from 0). */
const answering = (path: string, view: (n: number) => SourceView) => (handlers: Handlers) => {
  const orig = handlers["page_view"]!;
  let n = 0;
  return {
    ...handlers,
    page_view: (args: Record<string, unknown>) => ((args["address"] as { path: string }).path === path ? view(n++) : orig(args)),
  };
};

test("under the watch new entries join at the end, the drawn ones stay where they are, and the filter holds", async () => {
  fakeClock();
  // Each read of the address finds two more entries than the one before.
  await openPage(`${YARD}/long`, answering("long", (n) => traced(Array.from({ length: 12 + 2 * n }, (_, i) => entry(i)))));
  await until(() => timeline().length === 12, "the trace never drew");
  const drawn = timeline.elements();

  await advanceWatch(2_000);
  await until(() => timeline().length === 14, "the watch never brought the next entries");
  expect(timeline().map((e) => e.words[1])).toEqual(Array.from({ length: 14 }, (_, i) => `Entry ${i}`));
  // By identity: `toEqual` holds DOM nodes equal by `isEqualNode`, which a list drawn anew passes too.
  const now = timeline.elements();
  expect(drawn.filter((el, at) => el !== now[at]), "the drawn entries are the same nodes, not drawn anew").toEqual([]);

  // Entries 0 and 10 head steps; 6 and 13 are warnings.
  press(timeline.show("Problems"));
  expect(timeline().map((e) => e.words[1])).toEqual(["Entry 0", "Entry 6", "Entry 10", "Entry 13"]);
  await advanceWatch(2_000);
  await until(() => reads.filter((one) => one === "a-yard long").length >= 3, "the watch never read again");
  await until(() => timeline.line() === "4 of 16 entries.", "the third read never drew");
  expect(timeline.shows(), "the filter holds across a read").toEqual(["Everything", "Steps", "Problems*"]);
  expect(timeline().map((e) => e.words[1])).toEqual(["Entry 0", "Entry 6", "Entry 10", "Entry 13"]);
});

test("a trace past the source's limit shows the first entries and says how many there are", async () => {
  await openPage(`${YARD}/long`, answering("long", () => traced(Array.from({ length: 500 }, (_, i) => entry(i)), 1204)));
  await until(() => timeline.elements().length === 500, "the trace never drew");
  expect(timeline.line()).toBe("Showing the first 500 of 1,204 entries.");
  press(timeline.show("Steps"));
  expect(timeline()).toHaveLength(50);
  expect(timeline.line()).toBe("50 of the first 500 of 1,204 entries.");
});

test("at the frame budget's scale (`?fake-page-trace=500`) a transfer's trace holds 500 entries: its steps, entries under each, oldest first, its failure last", async () => {
  lengthenTraces(500);
  await openPage(TRACE);
  await until(() => timeline.elements().length > 3, "the long trace never drew");
  // The window first, the rest under it on the frames after.
  expect(timeline.elements().length).toBeLessThan(500);
  await until(() => timeline.elements().length === 500, "the rest never joined");
  const entries = timeline();
  // The steps and the failure stay as the fixture's: the headings in order, the failure last.
  expect(entries.filter((e) => e.heading).map((e) => e.words.slice(0, 2))).toEqual([
    ["Unlash", "Step 1 of 3"],
    ["Lift", "Step 2 of 3"],
  ]);
  expect(entries.at(-1)!.words.slice(0, 2)).toEqual(["Lift", FAILURE]);
  expect(entries[1]!.words.slice(0, 1)).toEqual(["Unlash"]);
  expect(entries.every((e, i) => i === 0 || e.at > entries[i - 1]!.at), "oldest first, none at the same moment").toBe(true);
  // The steps bar still opens each step's heading on *Trace*.
  expect(steps().map((one) => one.pressable)).toEqual([true, true]);
  press(timeline.show("Steps"));
  expect(timeline()).toHaveLength(2);
});

// -- What an entry changed (#2860).

/** What each entry of the failed *Restow* changed, as its lines say it; a local one is marked `~`. */
const CHANGED = [
  ["status = unlashing", "container = QWRU 1297919", "statusIn = statusIn m1", "desadvOut = desadvOut m4", "~gang = Gang 3"],
  ["~gang Gang 3 → gone", "status unlashing → lifting", "bay = B17", "ordersOut = ordersOut m2", "statusIn statusIn m1 → statusIn · written again m5", "~crane = STS-01"],
  ["status lifting → stopped"],
];

test("Trace names under each entry what it changed, a line each: before and after, a local one dashed, one gone said so", async () => {
  await openPage(TRACE);
  await until(() => timeline().length === 3, "the trace never drew");
  expect(timeline().map((entry) => entry.changes)).toEqual(CHANGED);
  // What a local one is local to is said on hover.
  const says = changesOf(timeline.elements()[1]).map((change) => change.querySelector<HTMLElement>(".tf-tl-name")!.title);
  expect(says).toEqual(["gang, local to Unlash", "status", "bay", "ordersOut", "statusIn", "crane, local to Lift"]);
});

test("a message an entry wrote is a chip in its change that opens it in the value dialog with the way to Messages, and no chip beside the entry names it twice", async () => {
  await openPage(TRACE);
  await until(() => timeline().length === 3, "the trace never drew");
  const again = changesOf(timeline.elements()[1]).find((change) => text(change).startsWith("statusIn"))!;
  const chips = [...again.querySelectorAll<HTMLElement>("button.tf-chip")];
  expect(chips.map((chip) => chip.querySelector(".tf-vbs-tag")?.textContent)).toEqual(["m1", "m5"]);
  press(chips[1]!);
  expect(valueDialog()?.title).toMatch(/ m5$/);
  const open = valueDialog.element()!.querySelector<HTMLAnchorElement>("a.tf-btn")!;
  expect(open.getAttribute("href")).toBe(`${AT}?message=${FAILED}-m5&tab=messages`);
  press(open);
  await until(() => location.hash === `${AT}?message=${FAILED}-m5&tab=messages`, "the message never opened");
  await until(() => shown()?.querySelector(".tf-loose") != null, "the viewer never drew");
});

test("a change's name or value opens every write of the name the trace holds, at the one pressed, and marked words open nothing (#2973)", async () => {
  await openPage(TRACE);
  await until(() => timeline().length === 3, "the trace never drew");
  const status = changesOf(timeline.elements()[1]).find((change) => text(change).startsWith("status ") || text(change).startsWith("status="))!;
  const value = status.querySelector<HTMLElement>(".tf-tl-value:not(.tf-tl-was)")!;
  getSelection()!.selectAllChildren(value);
  press(value);
  expect(valueDialog(), "the press marked words").toBeNull();
  getSelection()!.removeAllRanges();
  press(value);
  const dialog = valueDialog()!;
  expect([dialog.title, dialog.heading]).toEqual(["status", "Every write"]);
  expect(dialog.writes.filter(([step]) => step!.endsWith("*"))).toHaveLength(1);
  key("Escape");
  expect(valueDialog()).toBeNull();
  press(status.querySelector<HTMLElement>("button.tf-tl-name")!);
  expect(valueDialog()?.title).toBe("status");
  key("Escape");
});

test("a value longer than its line is drawn cut, with its whole on hover", async () => {
  await openPage(`${YARD}/transfer/${STOPPED_COUNT}?tab=trace`);
  await until(() => timeline().length > 3, "the trace never drew");
  const list = changesOf(timeline.elements()[0]).find((change) => text(change).startsWith("packingList"))!;
  const value = list.querySelector<HTMLElement>(".tf-tl-value")!;
  expect(text(value)).toMatch(/^00001;.*…$/);
  expect(text(value).length).toBeLessThan(250);
  // The fake's list is 70,000 bytes, which the adapter cuts at what a value holds (64 KiB) and says so.
  expect(value.title.startsWith("00001;")).toBe(true);
  expect(value.title.length).toBeGreaterThan(65_000);
  expect(value.title).toMatch(/\(cut by the source\)$/);
  // A short value says itself on hover too.
  const status = changesOf(timeline.elements()[0]).find((change) => text(change).startsWith("status "))!;
  expect(status.querySelector<HTMLElement>(".tf-tl-value")!.title).toBe("opening");
});

test("Steps and Problems keep the changes of the entries they keep", async () => {
  await openPage(TRACE);
  await until(() => timeline().length === 3, "the trace never drew");
  press(timeline.show("Steps"));
  expect(timeline().map((entry) => entry.changes)).toEqual(CHANGED.slice(0, 2));
  press(timeline.show("Problems"));
  expect(timeline().map((entry) => entry.changes)).toEqual(CHANGED.slice(1));
});

test("an entry that names no changes draws no list of them", async () => {
  await openPage(`${YARD}/long`, answering("long", () => traced([entry(0), { ...entry(1), changes: [] }])));
  await until(() => timeline().length === 2, "the trace never drew");
  expect(timeline.elements().map((one) => one.childElementCount)).toEqual([4, 4]);
});

// -- A step's press brings its entry into view (#2810).

/** The failed transfer's steps bar: *Unlash* (entry 0) passed, *Lift* (entry 1) failed. */
const UNLASH = ["Unlash", "Step 1 of 3"];
/** The failed transfer's *Trace* at entry `n`, as a step's press writes it. */
const AT_ENTRY = (n: number) => `${AT}?entry=${n}&tab=trace`;
const LIFT = ["Lift", "Step 2 of 3"];

test("a press on a step opens Trace with that step's heading in view and marked", async () => {
  const scrolled = watchScrolls();
  await openPage(AT);
  await until(() => steps().length === 2, "the steps bar never drew");
  expect(timeline()).toEqual([]);

  press(steps.segment(1));
  await until(() => timeline().length === 3, "the trace never drew");
  expect(location.hash).toBe(AT_ENTRY(1));
  expect(tabs()).toEqual(["Overview", "Trace*", "Messages", "Variables", "Changes", "Diagram"]);
  expect(timeline.marked()).toEqual([LIFT]);
  await until(() => scrolled.length > 0, "the step's entry was never brought into view");
  expect(scrolled).toEqual([timeline.elements()[1]]);

  // Another step's press, from Trace, moves the mark and brings that entry into view.
  press(steps.segment(0));
  await until(() => timeline.marked()[0]?.[0] === "Unlash", "the mark never moved");
  expect(timeline.marked()).toEqual([UNLASH]);
  await until(() => scrolled.length === 2, "the other step's entry was never brought into view");
  expect(scrolled[1]).toBe(timeline.elements()[0]);
});

test("Trace opened on its own leads to no entry: nothing is marked and nothing scrolls", async () => {
  const scrolled = watchScrolls();
  await openPage(TRACE);
  await until(() => timeline().length === 3, "the trace never drew");
  await new Promise((resolve) => setTimeout(resolve, 0));
  expect(timeline.marked()).toEqual([]);
  expect(scrolled).toEqual([]);
});

test("a watch read that leaves the focus the same does not scroll, though it brings entries", async () => {
  fakeClock();
  const scrolled = watchScrolls();
  // Each read of the address finds two more entries than the one before, and leads to entry 10, a step's heading.
  await openPage(`${YARD}/long`, answering("long", (n) => traced(Array.from({ length: 12 + 2 * n }, (_, i) => entry(i)), undefined, 10)));
  await until(() => timeline().length === 12, "the trace never drew");
  await until(() => scrolled.length === 1, "the entry was never brought into view");
  expect(scrolled[0]).toBe(timeline.elements()[10]);
  const drawn = timeline.elements();

  await advanceWatch(2_000);
  await until(() => timeline().length === 14, "the watch never brought the next entries");
  await advanceWatch(2_000);
  await until(() => timeline().length === 16, "the watch never read again");
  expect(timeline.marked()).toEqual([["Step 2", "Entry 10"]]);
  expect(scrolled, "a read that leaves the focus the same scrolls nothing").toHaveLength(1);
  const now = timeline.elements();
  expect(drawn.filter((el, at) => el !== now[at]), "the drawn entries stay").toEqual([]);
});

test("an entry already in view is marked and nothing scrolls", async () => {
  const scrolled = watchScrolls({ inView: true });
  await openPage(AT);
  await until(() => steps().length === 2, "the steps bar never drew");
  press(steps.segment(1));
  await until(() => timeline.marked().length === 1, "the entry was never marked");
  expect(timeline.marked()).toEqual([LIFT]);
  // One look after the draw, where a scroll would have come.
  await Promise.resolve();
  await new Promise((resolve) => setTimeout(resolve, 0));
  expect(scrolled).toEqual([]);
});

test("a step's press shows Everything where the filter hid its entry; a filter pressed after it scrolls nothing", async () => {
  const scrolled = watchScrolls();
  await openPage(AT_ENTRY(1));
  await until(() => scrolled.length === 1, "the entry was never brought into view");

  // Problems keeps Lift's heading (the failure falls under it), not Unlash's.
  press(timeline.show("Problems"));
  expect(timeline().map((e) => e.words[1])).toEqual(["Step 2 of 3", FAILURE]);
  expect(timeline.marked()).toEqual([LIFT]);
  press(timeline.show("Steps"));
  press(timeline.show("Problems"));
  expect(scrolled, "a filter's press scrolls nothing").toHaveLength(1);

  press(steps.segment(0));
  await until(() => timeline.shows()[0] === "Everything*", "the filter never showed Everything");
  expect(timeline.marked()).toEqual([UNLASH]);
  await until(() => scrolled.length === 2, "the entry was never brought into view");
  expect(scrolled[1]).toBe(timeline.elements()[0]);
});

// -- An entry far down a long trace (#2868).

/** Of the transfer of 527 entries, whose trace holds the newest 500: the address of entry `n` of the whole. */
const LONG_AT = (n: number) => `${YARD}/transfer/${LONG}?entry=${n}&tab=trace`;

/**
 * Lays the trace out as a browser does, for a scroll that moves: entries of 30 px, the list 400 px into a page whose
 * scroller shows 800 px, and `scrollIntoView` to its top. Put back by {@link closePage} as {@link watchScrolls}' is.
 */
function layOut(): { scroller: () => HTMLElement; top: (el: Element) => number } {
  watchScrolls();
  const scroller = () => {
    const box = shown()!.querySelector<HTMLElement>(".tf-scroller")!;
    // The stylesheet's, which no test loads.
    box.style.overflowY = "auto";
    return box;
  };
  // The room of the entries not drawn is as high as it says.
  const height = (el: Element) => (el.getAttribute("aria-hidden") === "true" ? parseFloat((el as HTMLElement).style.height) : 30);
  // Reckoned once for a list as it stands: each of 500 entries is asked for its box in one hold.
  let laid = { of: "", at: new Map<Element, number>() };
  const top = (el: Element) => {
    const list = el.parentElement!;
    const of = `${list.childElementCount} ${height(list.firstElementChild!)}`;
    if (laid.of !== of || !laid.at.has(el)) {
      let next = 400;
      laid = { of, at: new Map([...list.children].map((one) => [one, (next += height(one)) - height(one)])) };
    }
    return laid.at.get(el)! - scroller().scrollTop;
  };
  const entryOf = (el: Element) => el.matches(".tf-tl-list > li");
  Object.defineProperty(Element.prototype, "getBoundingClientRect", {
    configurable: true,
    value(this: Element) {
      const [from, to] = entryOf(this) ? [top(this), top(this) + height(this)] : this.matches(".tf-tl-list") ? [400 - scroller().scrollTop, 400 - scroller().scrollTop + this.childElementCount * 30] : [0, 800];
      return { top: from, bottom: to, left: 0, right: 1000, x: 0, y: from, width: 1000, height: to - from };
    },
  });
  Object.defineProperty(Element.prototype, "scrollIntoView", {
    configurable: true,
    value(this: Element) {
      if (entryOf(this)) scroller().scrollTop += top(this);
    },
  });
  return { scroller, top };
}

/** The instants of the entries drawn, in order. */
const instants = () => timeline.elements().map((el) => el.querySelector("time")!.dateTime);

test("a tick in the middle of a long trace draws its entry and the window around it first, then the rest above and below in order", async () => {
  const scrolled = watchScrolls();
  await openPage(`${YARD}/transfer/${LONG}`);
  await until(() => steps().length > 0, "the steps bar never drew");
  press(shown()!.querySelector('[aria-label="Steps"] a[href*="entry=272&"]')!);
  await until(() => scrolled.length > 0, "the entry was never brought into view");
  const first = timeline.elements();
  expect(first.length, "the frame it lands in").toBeLessThanOrEqual(80);
  const target = first.find((el) => el.getAttribute("aria-current") === "true")!;
  expect(scrolled).toEqual([target]);
  expect(first.indexOf(target), "a few stand above it").toBeGreaterThan(0);

  await until(() => timeline.elements().length === 500, "the rest never joined");
  expect(instants()).toEqual([...instants()].sort());
  // The trace holds entries 27 to 526.
  expect(timeline.elements().indexOf(target), "the same element, at its place").toBe(272 - 27);
  expect(first.every((el) => el.isConnected)).toBe(true);
  expect(scrolled, "nothing scrolls again").toHaveLength(1);
});

test("the entries that join above leave the entry where the reader sees it", async () => {
  const { top } = layOut();
  await openPage(LONG_AT(272));
  await until(() => timeline.marked().length === 1, "the entry was never marked");
  const target = timeline.elements().find((el) => el.getAttribute("aria-current") === "true")!;
  await until(() => top(target) === 0, "the entry was never brought to the top");
  const tops = new Set<number>();
  await until(() => {
    tops.add(top(target));
    return timeline.elements().length === 500;
  }, "the rest never joined");
  expect([...tops, top(target)]).toEqual([0, 0]);
});

/** Opens entry 272 of the long trace and holds it there half joined: no frame joins more until `go` is called. */
async function halfJoined() {
  const laid = layOut();
  await openPage(LONG_AT(272));
  await until(() => timeline.marked().length === 1 && laid.scroller().scrollTop > 0, "the entry was never brought to the top");
  const waiting: FrameRequestCallback[] = [];
  vi.stubGlobal("requestAnimationFrame", (frame: FrameRequestCallback) => waiting.push(frame));
  await new Promise((resolve) => setTimeout(resolve, 60));
  expect(timeline.elements().length, "half joined").toBeLessThan(500);
  const go = async () => {
    vi.unstubAllGlobals();
    for (const frame of waiting) requestAnimationFrame(frame);
    await until(() => timeline.elements().length === 500, "the rest never joined");
  };
  return { ...laid, go };
}

test("a reader who scrolls up to the first entry drawn sees it stay as the ones above it join", async () => {
  const { scroller, top, go } = await halfJoined();
  const first = timeline.elements()[0]!;
  scroller().scrollTop += top(first) - 200;
  await go();
  expect(timeline.elements().indexOf(first)).toBeGreaterThan(0);
  expect(top(first)).toBe(200);
});

test("a reader who goes to the page's top while a long trace joins stays there", async () => {
  const { scroller, go } = await halfJoined();
  scroller().scrollTop = 0;
  await go();
  expect(scroller().scrollTop).toBe(0);
});

test("an entry already in view is not scrolled to while a long trace joins", async () => {
  const { scroller, top, go } = await halfJoined();
  const near = timeline.elements()[timeline.elements().findIndex((el) => el.hasAttribute("aria-current")) + 3]!;
  const [stood, at] = [scroller().scrollTop, top(near)];
  location.hash = LONG_AT(275);
  await until(() => near.getAttribute("aria-current") === "true", "the mark never moved");
  expect([scroller().scrollTop, top(near)]).toEqual([stood, at]);
  await go();
  expect(top(near)).toBe(at);
});

test("the last entry of a long trace opens with a window's worth above it", async () => {
  const scrolled = watchScrolls();
  await openPage(LONG_AT(526));
  await until(() => scrolled.length > 0, "the entry was never brought into view");
  expect(timeline.elements().length).toBeGreaterThanOrEqual(60);
  expect(timeline.elements().length).toBeLessThanOrEqual(80);
  expect(scrolled).toEqual([timeline.elements().at(-1)]);
});

test("another tick pressed while a long trace is still joining draws the window around that one", async () => {
  const scrolled = watchScrolls();
  await openPage(LONG_AT(272));
  await until(() => scrolled.length === 1, "the first entry was never brought into view");
  location.hash = LONG_AT(480);
  await until(() => scrolled.length === 2, "the second entry was never brought into view");
  expect(scrolled[1]!.getAttribute("aria-current")).toBe("true");
  await until(() => timeline.elements().length === 500, "the rest never joined");
  expect(timeline.elements().indexOf(scrolled[1]!)).toBe(480 - 27);
  expect(instants()).toEqual([...instants()].sort());
});

// -- The way to the last entry (#2903).

/** The button at the end of the bar's line, `undefined` where none is drawn. */
const toLast = (): HTMLButtonElement | undefined => [...(shown()?.querySelectorAll<HTMLButtonElement>(".tf-tl-bar button") ?? [])].find((one) => text(one) === "Go to the last entry");

test("a long trace opens at its top, and Go to the last entry draws it whole and brings its last entry into view, with no address and no read", async () => {
  const scrolled = watchScrolls();
  await openPage(`${YARD}/transfer/${LONG}?tab=trace`);
  await until(() => timeline.elements().length > 0, "the trace never drew");
  expect(scrolled, "nothing scrolls by itself").toEqual([]);
  // At the end of the line, after the adapter's way to the entries before.
  const line = timeline.show("Everything").parentElement!.nextElementSibling!;
  expect(line.lastElementChild).toBe(toLast());
  expect(text(line)).toMatch(/^Showing entries 27 to 526 of 527\. .+ · Go to the last entry$/);

  reads.length = 0;
  const [at, entries] = [location.hash, history.length];
  press(toLast()!);
  // In the press's own frame, every entry between drawn.
  expect(timeline.elements()).toHaveLength(500);
  expect(scrolled).toEqual([timeline.elements().at(-1)]);
  expect(timeline.marked(), "the mark is the address's").toEqual([]);
  expect([location.hash, history.length]).toEqual([at, entries]);
  expect(reads).toEqual([]);
});

test("with a filter on, Go to the last entry goes to the last entry it keeps, and a filter that keeps few draws no such button", async () => {
  const scrolled = watchScrolls();
  // Of 495 entries every seventh is a warning: 70 and their headings. The last problem is entry 489, under heading 480.
  await openPage(`${YARD}/long`, answering("long", () => traced(Array.from({ length: 495 }, (_, i) => entry(i)))));
  await until(() => toLast() !== undefined, "the button never drew");
  press(timeline.show("Steps"));
  expect(timeline()).toHaveLength(50);
  expect(toLast(), "fifty headings are all in the first frame").toBeUndefined();
  press(timeline.show("Problems"));
  press(toLast()!);
  expect(scrolled).toHaveLength(1);
  expect(text(scrolled[0])).toContain("Entry 489");
});

test("a last entry already in view is not scrolled to", async () => {
  const scrolled = watchScrolls({ inView: true });
  await openPage(`${YARD}/long`, answering("long", () => traced(Array.from({ length: 100 }, (_, i) => entry(i)))));
  await until(() => toLast() !== undefined, "the button never drew");
  press(toLast()!);
  expect(scrolled).toEqual([]);
});

test("a short trace, one that stops short of the whole's end, and one in a panel draw no way to the last entry", async () => {
  const many = Array.from({ length: 100 }, (_, i) => entry(i));
  const block = (more: object, entries = many) => ({ type: "timeline", entries, ...more }) as ViewBlock;
  const answers: Record<string, ViewBlock> = {
    ten: block({}, many.slice(0, 10)),
    // An older window, whose way on is the adapter's *Read the newest*.
    older: block({ start: 100, total: 300, earlier: { label: "Read the ones before", state: { from: ["0"] } }, later: { label: "Read the newest", state: {} } }),
    // The first of a longer whole.
    first: block({ total: 300 }),
    panelled: { type: "panel", heading: "The log", block: block({}) },
  };
  await openPage(`${YARD}/ten`, (handlers) => {
    const orig = handlers["page_view"]!;
    return {
      ...handlers,
      page_view: (args: Record<string, unknown>) => {
        const own = answers[(args["address"] as { path: string }).path];
        if (own === undefined) return orig(args);
        const view = traced([]);
        return { ...view, sections: [{ ...view.sections[0]!, blocks: [view.sections[0]!.blocks[0]!, own] }] };
      },
    };
  });
  for (const [path, entries] of [["ten", 10], ["older", 100], ["first", 100], ["panelled", 100]] as const) {
    location.hash = `${YARD}/${path}`;
    await until(() => shown()?.querySelectorAll(".tf-tl-list > li").length === entries && reads.includes(`a-yard ${path}`), `${path} never drew`);
    expect([...shown()!.querySelectorAll("button")].map(text), path).not.toContain("Go to the last entry");
  }
});
