/**
 * A long trace over the fake (spec #2857, #2861): the transfer of 527 entries is read from its newest end, so *Trace*
 * shows where it stopped and says which entries it shows; *Read the 500 before* opens the window before and *Read the
 * newest* leads back. Every part of the page that is drawn from the trace shows the same window and says so: the steps
 * bar and the messages too. A step's press brings its entry into view inside a window, and a window that slides as a
 * running trace grows moves nothing under a reader who scrolled into it.
 */
import { expect, test } from "vitest";

import type { SourceView, TimelineEntry } from "../../ipc/entity";
import { LONG } from "./fake/views/adapter-page";
import { advanceWatch, fakeClock, type Handlers, NOON, openPage, press, reads, shown, steps, text, timeline, until, usePageHarness, valueDialog, watchScrolls, YARD } from "./page-harness";

usePageHarness();

const AT = `${YARD}/transfer/${LONG}`;
const TRACE = `${AT}?tab=trace`;
/** The window before: the same address with the view state the adapter's link names. */
const BEFORE = `${AT}?from=0&tab=trace`;

const files = () => [...(shown()?.querySelectorAll(".tf-filelist-name b") ?? [])].map(text);
const listNote = () => text(shown()?.querySelector(".tf-filelist-cut"));
const barNote = () => text(shown()?.querySelector(".tf-sbpart"));
const link = (words: string) => [...(shown()?.querySelectorAll<HTMLAnchorElement>("a") ?? [])].find((a) => text(a) === words);

test("a trace past the source's limit opens at its newest end and says which entries it shows", async () => {
  await openPage(TRACE);
  await until(() => timeline.elements().length === 500, "the trace never drew");
  expect(timeline.line()).toBe("Showing entries 27 to 526 of 527. Read the 500 before");
  expect(timeline()[0]!.words).toEqual(["Weigh", "Weigh worked"]);
  expect(timeline().at(-1)!.words[1]).toMatch(/^Weigh failed\./);
  press(timeline.show("Problems"));
  expect(timeline.line()).toBe("5 of entries 27 to 526 of 527. Read the 500 before");
});

test("Read the 500 before opens the window before at the same address, and nothing is before that", async () => {
  await openPage(TRACE);
  await until(() => timeline.elements().length === 500, "the trace never drew");
  const before = link("Read the 500 before")!;
  expect(before.getAttribute("href")).toBe(BEFORE);
  reads.length = 0;
  press(before);
  await until(() => timeline()[0]?.words[1] === "Step 1 of 4", "the window before never drew");
  expect(location.hash).toBe(BEFORE);
  expect(reads).toContain(`a-yard transfer/${LONG}?from=0&tab=trace`);
  expect(timeline.line()).toBe("Showing entries 0 to 499 of 527. Read the newest");
  expect(barNote()).toBe("Entries 0 to 499 of 527");
});

test("Read the newest is the way back from a window before to the newest end", async () => {
  await openPage(TRACE);
  await until(() => timeline.elements().length === 500, "the trace never drew");
  press(link("Read the 500 before")!);
  await until(() => link("Read the newest") !== undefined, "the window before never offered the way back");
  press(link("Read the newest")!);
  await until(() => timeline.line() === "Showing entries 27 to 526 of 527. Read the 500 before", "the newest end never drew");
  expect(location.hash).toBe(TRACE);
  expect(timeline().at(-1)!.words[1]).toMatch(/^Weigh failed\./);
});

test("a window between the two ends leads both ways", async () => {
  await openPage(`${AT}?from=10&tab=trace`);
  await until(() => timeline.elements().length > 0, "the trace never drew");
  expect(timeline.line()).toBe("Showing entries 10 to 509 of 527. Read the 500 before · Read the newest");
});

test("a way back that names no view state opens the plain address, where the trace is the page's first tab", async () => {
  const entry: TimelineEntry = { at: "2026-12-01T11:59:40.250Z", tone: "ok", label: "Lift", text: "Done" };
  const view: SourceView = {
    actions: [],
    sections: [{ id: "page", title: "Yard", count: null, deferred: false, blocks: [{ type: "timeline", entries: [entry], total: 3, start: 1, earlier: { label: "Read the one before", state: { from: ["0"] } }, later: { label: "Read the newest" } }] }],
  };
  await openPage(`${AT}?from=1`, (handlers) => ({ ...handlers, page_view: () => view }));
  await until(() => link("Read the newest") !== undefined, "the way back never drew");
  expect(timeline.line()).toBe("Showing entries 1 to 1 of 3. Read the one before · Read the newest");
  expect(link("Read the newest")!.getAttribute("href")).toBe(AT);
  press(link("Read the newest")!);
  await until(() => location.hash === AT, "the press never left the window");
});

test("a message opened from the window before leaves the tabs beside it in that window, at the entry chosen", async () => {
  await openPage(`${AT}?entry=2&from=0&tab=trace`);
  await until(() => timeline.elements().length > 0, "the trace never drew");
  // The message's chip opens it in the value dialog (#2973), whose way to Messages keeps the window.
  press([...(shown()?.querySelectorAll<HTMLElement>("button.tf-tl-chip") ?? [])].find((chip) => text(chip).startsWith("statusIn"))!);
  press(valueDialog.element()!.querySelector<HTMLAnchorElement>("a.tf-btn")!);
  await until(() => files().length > 0, "the messages never drew");
  expect(location.hash).toBe(`${AT}?entry=2&from=0&message=${LONG}-m1&tab=messages`);
  press(link("Trace")!);
  await until(() => timeline.elements().length > 0, "the trace never came back");
  expect(timeline.line()).toBe("Showing entries 0 to 499 of 527. Read the newest");
  expect(timeline.marked()[0]!.slice(0, 2)).toEqual(["Zero", "Step 2 of 4"]);
});

test("the steps bar and the Messages list say which entries they are drawn from, and a message outside opens the window that holds it", async () => {
  await openPage(`${AT}?tab=messages`);
  await until(() => files().length > 0, "the messages never drew");
  // Pass 129 wrote `statusIn` again; the four messages before entry 27 are the window before's.
  expect(files()).toEqual(["statusIn", "manifestOut", "statusOut", "ackIn"]);
  expect(listNote()).toBe("From entries 27 to 526 of 527.");
  expect(barNote()).toBe("Entries 27 to 526 of 527");
  location.hash = `${AT}?message=${LONG}-m1&tab=messages`;
  await until(() => files()[1] === "ordersOut", "the window that holds the message never drew");
  expect(files()).toEqual(["statusIn", "ordersOut", "invoiceOut", "desadvOut"]);
  expect(listNote()).toBe("From entries 0 to 499 of 527.");
  // A press on another of them leaves the list as it is.
  location.hash = `${AT}?message=${LONG}-m3&tab=messages`;
  await until(() => reads.some((read) => read.includes(`${LONG}-m3`)), "the other message was never read");
  await until(() => text(shown()?.querySelector(".tf-filelist [aria-current]")).includes("invoiceOut"), "the other message was never picked");
  expect(files()).toEqual(["statusIn", "ordersOut", "invoiceOut", "desadvOut"]);
  expect(listNote()).toBe("From entries 0 to 499 of 527.");
  // *Overview*'s short list too.
  location.hash = AT;
  await until(() => listNote() === "From entries 27 to 526 of 527.", "the short list never said its window");
});

test("a step's press marks its entry and brings it into view inside the window", async () => {
  const scrolled = watchScrolls();
  await openPage(BEFORE);
  await until(() => timeline.elements().length === 500, "the window before never drew");
  press(steps.segment(1));
  await until(() => timeline.marked().length === 1, "the step's entry was never marked");
  expect(location.hash).toBe(`${AT}?entry=2&from=0&tab=trace`);
  expect(timeline.marked()[0]!.slice(0, 2)).toEqual(["Zero", "Step 2 of 4"]);
  await until(() => scrolled.length === 1, "the entry was never brought into view");
  expect(scrolled[0]).toBe(timeline.elements()[2]);
  // The same entry's address without its window, from the newest one, opens the one it stands in.
  location.hash = TRACE;
  await until(() => timeline.line().startsWith("Showing entries 27 to 526 of 527."), "the newest window never drew");
  location.hash = `${AT}?entry=2&tab=trace`;
  await until(() => timeline.line() === "Showing entries 0 to 499 of 527. Read the newest", "the entry's window never drew");
  expect(timeline.marked()[0]!.slice(0, 2)).toEqual(["Zero", "Step 2 of 4"]);
});

test("a tick of a late pass opens Trace drawn down to its entry", async () => {
  const scrolled = watchScrolls();
  await openPage(AT);
  await until(() => steps().length > 0, "the steps never drew");
  press(steps.pass(0, 105));
  await until(() => scrolled.length === 1, "the pass's entry was never brought into view");
  expect(scrolled[0]).toBe(shown()!.querySelector('li.tf-tl-e[aria-current="true"]'));
  expect(timeline.marked()[0]!.slice(0, 2)).toEqual(["Place", "Step 3 of 4, pass 111"]);
});

test("a long trace draws its first entries first, and whole at once on the way back to it", async () => {
  await openPage(TRACE);
  /** How many entries the trace held when it first drew. */
  const landed = () =>
    new Promise<number>((done) => {
      const seen = new MutationObserver(() => {
        const n = document.querySelectorAll("li.tf-tl-e").length;
        if (n === 0) return;
        seen.disconnect();
        done(n);
      });
      seen.observe(document.body, { childList: true, subtree: true });
    });
  await until(() => timeline.elements().length === 500, "the trace never drew");
  location.hash = `${AT}?tab=messages`;
  await until(() => files().length > 0 && timeline.elements().length === 0, "the messages never drew");
  const back = landed();
  history.back();
  expect(await back, "the reader stands where they left at once").toBe(500);
  location.hash = AT;
  await until(() => timeline.elements().length === 0, "Overview never drew");
  const anew = landed();
  location.hash = `${AT}?from=0&tab=trace`;
  expect(await anew).toBe(60);
  await until(() => timeline.elements().length === 500, "the rest never joined");
});

// -- A window that slides.

/** Entry `n` of a running thing's trace, one a second from noon. */
const entry = (n: number): TimelineEntry => ({ at: new Date(NOON + n * 1000).toISOString(), tone: "info", label: "Weigh", text: `Entry ${n}` });

/** The address `long`, which answers at its n-th read the ten newest of `20 + 2n` entries, leading to entry 15 where `focused`. */
const sliding = (focused: boolean) => (handlers: Handlers) => {
  const orig = handlers["page_view"]!;
  let n = 0;
  const view = (): SourceView => {
    const start = 10 + 2 * n++;
    const entries = Array.from({ length: 10 }, (_, i) => entry(start + i));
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
            { type: "timeline", entries, start, total: start + 10, ...(focused ? { focus: 15 - start } : {}) },
          ],
        },
      ],
    };
  };
  return { ...handlers, page_view: (args: Record<string, unknown>) => ((args["address"] as { path: string }).path === "long" ? view() : orig(args)) };
};

test("as a running trace's window slides, the entries drawn stay the same nodes and the one it leads to is not scrolled to again", async () => {
  fakeClock();
  const scrolled = watchScrolls();
  await openPage(`${YARD}/long`, sliding(true));
  await until(() => timeline().length === 10, "the trace never drew");
  await until(() => scrolled.length === 1, "the entry was never brought into view");
  const drawn = timeline.elements();
  await advanceWatch(2_000);
  await until(() => timeline()[0]?.words[1] === "Entry 12", "the window never slid");
  const now = timeline.elements();
  expect(drawn.slice(2).filter((el, at) => el !== now[at]), "the entries still shown are the same nodes").toEqual([]);
  expect(timeline.marked()).toEqual([["Weigh", "Entry 15"]]);
  expect(scrolled, "its place in the whole is the same").toHaveLength(1);
});

test("entries leaving above a reader who scrolled into the list move nothing under them", async () => {
  fakeClock();
  await openPage(`${YARD}/long`, sliding(false));
  await until(() => timeline().length === 10, "the trace never drew");
  const list = timeline.elements()[0]!.parentElement!;
  const scroller = document.createElement("div");
  scroller.style.overflowY = "auto";
  const block = list.parentElement!;
  block.replaceWith(scroller);
  scroller.append(block);
  // jsdom lays nothing out: each entry is 20 px high, in a list that begins at the scroller's top.
  let top = 110;
  Object.defineProperty(scroller, "scrollTop", { get: () => top, set: (to: number) => (top = to) });
  const box = (y: number, height: number) => ({ top: y, bottom: y + height, height }) as DOMRect;
  scroller.getBoundingClientRect = () => box(0, 60);
  list.getBoundingClientRect = () => box(-top, 200);
  const orig = Element.prototype.getBoundingClientRect;
  Element.prototype.getBoundingClientRect = function (this: Element) {
    return this.parentElement === list ? box([...list.children].indexOf(this) * 20 - top, 20) : orig.call(this);
  };
  try {
    await advanceWatch(2_000);
    await until(() => timeline()[0]?.words[1] === "Entry 12", "the window never slid");
    expect(top, "two entries of 20 px left above").toBe(70);
    // At the list's start the reader watches it slide.
    top = 0;
    await advanceWatch(2_000);
    await until(() => timeline()[0]?.words[1] === "Entry 14", "the window never slid again");
    expect(top).toBe(0);
  } finally {
    Element.prototype.getBoundingClientRect = orig;
  }
});
