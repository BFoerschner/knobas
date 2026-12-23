/**
 * A read the reader left is cancelled (#3057): the page's reads ask the backend to call it off (`cancel_read`, naming
 * the read `page_view` was sent under), and its slot of the source's four is freed at once, before the backend answers.
 * A source's watch ticks share one slot, so a page opened while others tick is read at once, and at a tick the page's
 * own read takes that slot before its rail's. Over the fake bridge: the
 * store sends its reads through the app's own IPC calls, and the test sees the commands as the backend would.
 */
import { beforeEach, expect, test, vi } from "vitest";

import type { PageAddress, SourceView } from "../../ipc/entity";
import { pageHeld, pageRail, pageRailDrawn, pageView } from "../../ipc/sources";
import { installFakeTauri } from "../../shell/dev/fake-tauri";
import { PageRails } from "./rail.svelte";
import { PageReads } from "./reads.svelte";
import { type Landed, PACE_MS, PageWatch } from "./watch.svelte";

const at = (path: string): PageAddress => ({ page: "yard", path, state: {} });
const answer = (path: string): SourceView => ({
  sections: [{ id: "page", title: path, count: null, deferred: false, blocks: [] }],
  actions: [],
});

/** Every `page_view` the backend was sent: its path, the name it was sent under, whether it is a tick. */
let sent: { path: string; read: string | null; behind: boolean }[];
/** Every read the backend was asked to call off, by the path it read. */
let cancelled: string[];
/** The `page_view`s the backend has not answered, by path: `land(path)` answers one. */
let out: Map<string, () => void>;

const pathOf = (read: unknown) => sent.find((one) => one.read === read)?.path ?? `unknown read ${String(read)}`;
const settled = async () => {
  for (let n = 0; n < 5; n += 1) await new Promise((resolve) => setTimeout(resolve, 0));
};
const viewsSent = () => sent.map((one) => one.path);
/** What was sent and never called off. */
const running = () => viewsSent().filter((path) => !cancelled.includes(path) && out.has(path));
const reads = () => new PageReads({ pageView, pageHeld });

beforeEach(() => {
  sent = [];
  cancelled = [];
  out = new Map();
  installFakeTauri({
    page_view: (args) => {
      const path = (args["address"] as PageAddress).path;
      sent.push({ path, read: (args["read"] as string | null | undefined) ?? null, behind: args["behind"] === true });
      // The source holds every read until the test lands it.
      return new Promise((resolve) => out.set(path, () => resolve(answer(path))));
    },
    page_held: () => Promise.resolve(null),
    cancel_read: (args) => {
      cancelled.push(pathOf(args["read"]));
      return Promise.resolve(true);
    },
  });
});

test("leaving an address cancels its read and frees its slot at once", async () => {
  // Three of the source's four slots held by other pages' reads, which never answer here.
  for (const path of ["rail-a", "rail-b", "rail-c"]) void reads().read("y", at(path));
  const page = reads();
  const first = page.read("y", at("transfer/1"));
  await settled();
  expect(viewsSent()).toEqual(["rail-a", "rail-b", "rail-c", "transfer/1"]);

  void page.read("y", at("transfer/2"));
  await settled();

  expect(cancelled).toEqual(["transfer/1"]);
  // The fourth slot is free before the backend answers the cancelled read: the next address went at once.
  expect(viewsSent()).toEqual(["rail-a", "rail-b", "rail-c", "transfer/1", "transfer/2"]);
  await expect(first).resolves.toBe("gone" satisfies Landed);
});

test("five J presses leave one read running", async () => {
  const page = reads();
  for (let n = 1; n <= 5; n += 1) {
    void page.read("y", at(`transfer/${n}`));
    await settled();
  }

  expect(cancelled).toEqual(["transfer/1", "transfer/2", "transfer/3", "transfer/4"]);
  expect(running()).toEqual(["transfer/5"]);
});

test("leaving before pageHeld settles never sends page_view", async () => {
  const page = reads();
  for (let n = 1; n <= 5; n += 1) void page.read("y", at(`transfer/${n}`));
  await settled();

  expect(viewsSent()).toEqual(["transfer/5"]);
  expect(cancelled).toEqual([]);
  expect(running()).toEqual(["transfer/5"]);
});

test("a tick never holds an open behind it", async () => {
  // A tick in flight on each of four addresses (four pages, each with its own watch).
  const ticks = ["lane/1", "lane/2", "lane/3", "lane/4"].map((path) => reads().read("y", at(path), "tick"));
  await settled();
  // The ticks share one slot: one goes, the rest wait for it.
  expect(sent.filter((one) => one.behind).map((one) => one.path)).toEqual(["lane/1"]);

  void reads().read("y", at("transfer/9"));
  await settled();
  expect(viewsSent()).toContain("transfer/9");

  // The ticks go on one at a time as each lands.
  out.get("lane/1")!();
  await settled();
  expect(sent.filter((one) => one.behind).map((one) => one.path)).toEqual(["lane/1", "lane/2"]);
  await expect(ticks[0]).resolves.toBe("answered" satisfies Landed);
});

test("a tick of a page no longer shown is cancelled, and a person's read runs on", async () => {
  const ticking = reads();
  const tick = ticking.read("y", at("lane/1"), "tick");
  const opened = reads();
  void opened.read("y", at("transfer/1"));
  await settled();

  ticking.hide();
  opened.hide();
  await settled();

  expect(cancelled).toEqual(["lane/1"]);
  await expect(tick).resolves.toBe("gone" satisfies Landed);
  expect(running()).toEqual(["transfer/1"]);
});

test("a read that waited for its slot and was left is never sent", async () => {
  for (const path of ["rail-a", "rail-b", "rail-c", "rail-d"]) void reads().read("y", at(path));
  const page = reads();
  void page.read("y", at("transfer/1"));
  void page.read("y", at("transfer/2"));
  await settled();
  out.get("rail-a")!();
  await settled();

  expect(viewsSent()).toEqual(["rail-a", "rail-b", "rail-c", "rail-d", "transfer/2"]);
  expect(cancelled).toEqual([]);
});

test("at a tick, the page's own read takes the tick slot and its rail's waits behind it", async () => {
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "setInterval", "clearInterval", "Date"] });
  try {
    const rails: { source: string; behind: boolean }[] = [];
    const railsOut: (() => void)[] = [];
    installFakeTauri({
      page_view: (args) => {
        const path = (args["address"] as PageAddress).path;
        sent.push({ path, read: (args["read"] as string | null | undefined) ?? null, behind: args["behind"] === true });
        return new Promise((resolve) => out.set(path, () => resolve(answer(path))));
      },
      page_held: () => Promise.resolve(null),
      page_rail: (args) => {
        rails.push({ source: String(args["sourceId"]), behind: args["behind"] === true });
        return new Promise((resolve) => railsOut.push(() => resolve(null)));
      },
      cancel_read: () => Promise.resolve(true),
    });
    const page = reads();
    const rail = new PageRails({ pageRail, pageRailDrawn, pageUnread: () => Promise.resolve([]) });
    const watch = new PageWatch({ read: (how) => page.read("y", at("transfer/1"), how) });
    // The page's source is one of its rail's, as every source of the page is (`TfAdapterPage`'s join).
    watch.join((how) => {
      if (how !== "first") rail.read("y", "transfers", how === "tick");
    });
    watch.show(true);
    watch.start();
    await vi.advanceTimersByTimeAsync(0);
    out.get("transfer/1")!();
    await vi.advanceTimersByTimeAsync(0);
    expect(watch.reading).toBe(false);

    await vi.advanceTimersByTimeAsync(PACE_MS["15s"]!);
    expect(sent.filter((one) => one.behind).map((one) => one.path), "the page's tick went at once").toEqual(["transfer/1"]);
    expect(rails, "the rail's tick waits for the tick slot").toEqual([]);

    out.get("transfer/1")!();
    await vi.advanceTimersByTimeAsync(0);
    expect(rails).toEqual([{ source: "y", behind: true }]);
    for (const release of railsOut) release();
    await vi.advanceTimersByTimeAsync(0);
    watch.stop();
  } finally {
    // The hooks after each test wait on the real clock.
    vi.useRealTimers();
  }
});

test("a person's read that finds four slots taken, one by a tick, calls the tick off and goes at once", async () => {
  const tick = reads().read("y", at("lane/1"), "tick");
  for (const path of ["rail-a", "rail-b", "rail-c"]) void reads().read("y", at(path));
  await settled();
  expect(viewsSent()).toEqual(["lane/1", "rail-a", "rail-b", "rail-c"]);

  void reads().read("y", at("transfer/9"));
  await settled();

  expect(cancelled, "the tick is called off at the backend").toEqual(["lane/1"]);
  expect(viewsSent(), "the opened page's read went before the tick answered").toContain("transfer/9");
  expect(running()).toEqual(["rail-a", "rail-b", "rail-c", "transfer/9"]);
  await expect(tick, "no failure").resolves.toBe("put off" satisfies Landed);
});

test("four slots taken by a person's reads alone: the fifth waits, and nothing is called off", async () => {
  for (const path of ["rail-a", "rail-b", "rail-c", "rail-d"]) void reads().read("y", at(path));
  void reads().read("y", at("transfer/9"));
  await settled();
  expect(cancelled).toEqual([]);
  expect(viewsSent()).not.toContain("transfer/9");
});

test("the rail's tick is named, and a person's read beside three others calls it off with no failure", async () => {
  const rails: { read: string | null; behind: boolean }[] = [];
  installFakeTauri({
    page_view: (args) => {
      const path = (args["address"] as PageAddress).path;
      sent.push({ path, read: (args["read"] as string | null | undefined) ?? null, behind: args["behind"] === true });
      return new Promise((resolve) => out.set(path, () => resolve(answer(path))));
    },
    page_held: () => Promise.resolve(null),
    page_rail: (args) => {
      rails.push({ read: (args["read"] as string | null | undefined) ?? null, behind: args["behind"] === true });
      return new Promise(() => undefined);
    },
    cancel_read: (args) => {
      const read = String(args["read"]);
      cancelled.push(read.startsWith("rail:") ? "rail" : pathOf(read));
      return Promise.resolve(true);
    },
  });
  const rail = new PageRails({ pageRail, pageRailDrawn, pageUnread: () => Promise.resolve([]) });
  rail.read("y", "transfers", true);
  for (const path of ["rail-a", "rail-b", "rail-c"]) void reads().read("y", at(path));
  await settled();
  expect(rails).toHaveLength(1);
  expect(rails[0]!.behind).toBe(true);
  expect(rails[0]!.read, "the rail's tick goes under a name").toMatch(/^rail:/);

  void reads().read("y", at("transfer/9"));
  await settled();

  expect(cancelled).toEqual(["rail"]);
  expect(viewsSent()).toContain("transfer/9");
  expect(rail.answers.get("y")?.failed ?? null, "a tick put off is no failure").toBeNull();
  expect(rail.due("y", PACE_MS["15s"]!), "nor a silence").toBe(true);
});

test("a tick put off counts no failure, keeps the source's backoff, and reads again at its next pace", async () => {
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "setInterval", "clearInterval", "Date"] });
  try {
    // The page's first read fails, so the watch waits twice its pace before the tick.
    let first = true;
    installFakeTauri({
      page_view: (args) => {
        const path = (args["address"] as PageAddress).path;
        sent.push({ path, read: (args["read"] as string | null | undefined) ?? null, behind: args["behind"] === true });
        if (first) {
          first = false;
          return Promise.reject(new Error("the source did not answer"));
        }
        return new Promise((resolve) => out.set(path, () => resolve(answer(path))));
      },
      page_held: () => Promise.resolve(null),
      cancel_read: (args) => {
        cancelled.push(pathOf(args["read"]));
        return Promise.resolve(true);
      },
    });
    const page = reads();
    const watch = new PageWatch({ read: (how) => page.read("y", at("transfer/1"), how) });
    watch.show(true);
    watch.start();
    await vi.advanceTimersByTimeAsync(0);
    expect(watch.fails).toBe(1);
    const backedOffWait = 2 * PACE_MS["15s"]!;

    await vi.advanceTimersByTimeAsync(backedOffWait);
    const ticks = () => sent.filter((one) => one.behind).length;
    expect(ticks(), "the tick went").toBe(1);
    for (const path of ["rail-a", "rail-b", "rail-c"]) void reads().read("y", at(path));
    void reads().read("y", at("transfer/9"));
    await vi.advanceTimersByTimeAsync(0);
    expect(cancelled).toEqual(["transfer/1"]);
    expect(watch.fails, "no failure counted, and the one before stands").toBe(1);
    expect(watch.reading).toBe(false);
    // One of the person's reads lands, so a slot is free for the next tick.
    out.get("rail-a")!();

    await vi.advanceTimersByTimeAsync(backedOffWait - 1);
    expect(ticks(), "not read again before its next pace").toBe(1);
    await vi.advanceTimersByTimeAsync(1);
    expect(ticks(), "read again one pace on").toBe(2);
    watch.stop();
  } finally {
    vi.useRealTimers();
  }
});
