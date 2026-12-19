/**
 * What the reader has read on an adapter page (#3020, ADR-0073), over the fake, the app's own mount: the rail's red
 * counts are the failed transfers nobody read, and opening one, its row's menu, a rail row's menu, *Mark all as read* and
 * *Undo* each change them in the rail, the nav and the list at once. The yard has one failed transfer, on the rail lane.
 */
import { flushSync } from "svelte";
import { beforeEach, expect, test } from "vitest";

import { NEW_KEY } from "../../tf/adapter-page/unread";
import { itemMarks } from "../../tf/adapter-page/item-marks.svelte";
import { forgetFakeMarks } from "./fake/views/adapter-page";
import { advanceWatch, drawnRows, openPage, pills, press, shown, text, until, usePageHarness, YARD, type Handlers } from "./page-harness";

usePageHarness();
beforeEach(() => {
  forgetFakeMarks();
  itemMarks.forget();
});

const FAILED = "rail-89806311";
const NARROWED = `${YARD}?${encodeURIComponent(NEW_KEY)}=transfer.err`;

const railRow = (label: string): HTMLElement => {
  const row = [...(shown()?.querySelectorAll<HTMLElement>(".tf-prl-row") ?? [])].find((one) => text(one.querySelector(".tf-prl-nm")) === label);
  if (row === undefined) throw new Error(`no rail row ${label}`);
  return row;
};
const red = (label: string): HTMLAnchorElement | null => railRow(label).querySelector<HTMLAnchorElement>(".tf-ub-red");
const reds = (): string[] => [...(shown()?.querySelectorAll(".tf-ub-red") ?? [])].map(text);
const onNav = (): string => text(document.querySelector('[data-testid="page-counts"] [data-tone="err"]'));
const row = (key: string): HTMLElement | undefined => drawnRows().find((one) => one.dataset["key"] === key);
const dot = (key: string): boolean => row(key)?.querySelector(".tf-vt-new") != null;
const readAll = (): HTMLButtonElement => shown()!.querySelector<HTMLButtonElement>(".tf-vf .tf-readall")!;

/** The toast's *Undo*, which stands outside the page. */
const undo = (): HTMLButtonElement | undefined => [...document.querySelectorAll("button")].find((one) => text(one) === "Undo");

/** Right-click `on`, and the words of the menu that opens. */
async function menu(on: Element): Promise<string[]> {
  on.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: 5, clientY: 5 }));
  flushSync();
  await until(() => document.querySelector("[role=menu]") !== null, "no menu opened");
  return [...document.querySelectorAll("[role=menu] [role=menuitem]")].map(text);
}
function choose(words: string): void {
  const item = [...document.querySelectorAll<HTMLElement>("[role=menu] [role=menuitem]")].find((one) => text(one).startsWith(words));
  if (item === undefined) throw new Error(`no ${words}`);
  press(item);
}

async function openYard(hash = YARD, change?: (handlers: Handlers) => Handlers): Promise<void> {
  await openPage(hash, change);
  await until(() => drawnRows().length > 0 && shown()!.querySelector(".tf-prl-row") !== null, "the yard never drew");
}

test("the red counts are the unread ones, and each says both numbers", async () => {
  await openYard();
  await until(() => dot(FAILED), "the failed transfer never got its dot");
  expect(red("Rail lane")!.title).toBe("1 new, 1 failed transfer in Rail lane");
  expect(reds(), "its source, the group and its lane").toHaveLength(3);
  expect(drawnRows().filter((one) => one.querySelector(".tf-vt-new") !== null)).toHaveLength(1);
  expect(onNav()).toBe("1");
});

test("*Mark all as read* clears the red everywhere, and *Undo* brings it back", async () => {
  await openYard();
  await until(() => reds().length === 3 && dot(FAILED), "nothing was new");
  press(readAll());
  await until(() => reds().length === 0 && onNav() === "" && !dot(FAILED) && undo() !== undefined, "the red stayed, or no toast offered Undo");
  press(undo()!);
  await until(() => reds().length === 3 && onNav() === "1" && dot(FAILED), "Undo brought nothing back");
});

test("a rail row's menu marks what its bubble counts, and a row with nothing new offers none", async () => {
  await openYard();
  await until(() => red("Rail lane") !== null, "nothing was new");
  expect(await menu(railRow("Reefer lane"))).not.toContainEqual(expect.stringContaining("as read"));
  document.body.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
  flushSync();
  expect(await menu(railRow("Rail lane"))).toContain("Mark 1 as read");
  choose("Mark 1 as read");
  await until(() => reds().length === 0, "the lane's red stayed");
});

test("a list's row turns read and unread from its menu", async () => {
  await openYard();
  await until(() => dot(FAILED), "nothing was new");
  expect(await menu(row(FAILED)!)).toContain("Mark as read");
  choose("Mark as read");
  await until(() => !dot(FAILED) && reds().length === 0, "its dot stayed");
  expect(await menu(row(FAILED)!)).toContain("Mark as unread");
  choose("Mark as unread");
  await until(() => dot(FAILED) && reds().length === 3, "it stayed read");
});

test("a press on the bubble lists the new ones with a *New* pill, which comes off, and no adapter is handed its key", async () => {
  const asked: unknown[] = [];
  await openYard(YARD, (handlers) => ({
    ...handlers,
    page_view: (args) => {
      asked.push(args);
      return handlers["page_view"]!(args);
    },
  }));
  await until(() => reds().length === 3, "nothing was new");
  expect(pills().some((one) => one.startsWith("New"))).toBe(false);
  press(red("Rail lane")!);
  await until(() => drawnRows().length === 1 && pills().includes("New 1*"), "the list was never narrowed");
  expect(location.hash).toContain(`${encodeURIComponent(NEW_KEY)}=transfer.err`);
  expect(railRow("Rail lane").getAttribute("aria-current"), "its row stays picked").toBe("true");
  const last = asked.at(-1) as { address: { state: Record<string, string[]> }; unread: unknown };
  expect(last.address.state, "knobas' own key goes to no adapter").not.toHaveProperty(NEW_KEY);
  expect(last.unread).toEqual({ of: { kind: "transfer", tone: "err" }, under: ["a-yard:lane-rail"] });

  press(shown()!.querySelector(".tf-vf-new button")!);
  await until(() => !pills().some((one) => one.startsWith("New")), "the pill stayed");
  expect(location.hash).not.toContain(encodeURIComponent(NEW_KEY));
});

test("the pill stays at nothing new, and a value that names nothing is the whole list", async () => {
  await openYard(NARROWED);
  await until(() => drawnRows().length === 1 && pills().includes("New 1*"), "the address never narrowed the list");
  press(readAll());
  await until(() => pills().includes("New*"), "the pill went, or kept its number");
  location.hash = `${YARD}?${encodeURIComponent(NEW_KEY)}=transfer`;
  await until(() => drawnRows().length === 39 && !pills().some((one) => one.startsWith("New")), "a bad value narrowed the list");
});

test("arriving at an item reads it, a read behind it does not, and arriving again does", async () => {
  const opened: string[] = [];
  await openYard(YARD, (handlers) => ({
    ...handlers,
    mark_item_opened: (args) => {
      opened.push((args["address"] as { path: string }).path);
      return handlers["mark_item_opened"]!(args);
    },
  }));
  await until(() => dot(FAILED), "nothing was new");
  expect(opened, "a list is no item").toEqual([]);
  press(row(FAILED)!);
  await until(() => opened.length === 1 && onNav() === "", "opening it read nothing");
  expect(opened).toEqual([`transfer/${FAILED}`]);

  // Marked unread again, as an item that failed anew while its page stands open is: the watch reads on and marks nothing.
  await itemMarks.unmark([`a-yard:${FAILED}`]);
  await until(() => onNav() === "1", "it was not unread again");
  await advanceWatch(16_000);
  let hidden = true;
  Object.defineProperty(document, "visibilityState", { configurable: true, get: () => (hidden ? "hidden" : "visible") });
  document.dispatchEvent(new Event("visibilitychange"));
  flushSync();
  hidden = false;
  document.dispatchEvent(new Event("visibilitychange"));
  flushSync();
  location.hash = `${YARD}/transfer/${FAILED}?tab=trace`;
  await until(() => location.hash.endsWith("tab=trace") && shown()!.querySelector('[aria-selected="true"], [aria-current="page"]') !== null, "the tab never opened");
  expect(opened, "no read behind it, hidden window or tab is an arrival").toHaveLength(1);
  expect(onNav()).toBe("1");
  location.hash = YARD;
  await until(() => drawnRows().length === 39, "the yard never came back");
  location.hash = `${YARD}/transfer/${FAILED}`;
  await until(() => opened.length === 2 && onNav() === "", "arriving again read nothing");
});

test("a row nothing can be counted for holds the press, and a page that reads nothing is as before", async () => {
  await openYard(`${YARD}?scope=rail`, (handlers) => {
    const uncounted = (answer: unknown) => {
      const rail = structuredClone(answer) as { rows: { rows: { entity?: string }[] }[] };
      for (const lane of rail.rows[0]!.rows) delete lane.entity;
      return rail;
    };
    return {
      ...handlers,
      page_rail: async (args) => uncounted(await handlers["page_rail"]!(args)),
      page_rail_drawn: async (args) => uncounted(await handlers["page_rail_drawn"]!(args)),
    };
  });
  await until(() => red("Rail lane") !== null, "the adapter's own count went");
  expect(red("Rail lane")!.title).toBe("1 failed transfer in Rail lane");
  expect(readAll().getAttribute("aria-disabled")).toBe("true");
  expect(readAll().title).toBe("Mark all as read: knobas can't tell which items this row holds");
  press(readAll());
  expect(onNav(), "it marks nothing").toBe("1");
});

test("a page whose kinds name nothing readable draws no pill, no control and no dot", async () => {
  await openYard(YARD, (handlers) => ({
    ...handlers,
    installed_pages: async (args) => ((await handlers["installed_pages"]!(args)) as object[]).map((page) => ({ ...page, readable: false })),
  }));
  expect(shown()!.querySelector(".tf-vf-new, .tf-vf .tf-readall, .tf-vt-new")).toBeNull();
});

test("the nav entry's menu marks every source of the page, and a mark that fails puts the dots back", async () => {
  let fails = false;
  await openYard(YARD, (handlers) => ({
    ...handlers,
    mark_items_read: (args) => {
      if (fails) throw { code: "internal", message: "the database is away", source_id: null };
      return handlers["mark_items_read"]!(args);
    },
  }));
  await until(() => dot(FAILED) && onNav() === "1", "nothing was new");
  fails = true;
  await menu(row(FAILED)!);
  choose("Mark as read");
  await until(() => document.body.textContent!.includes("Could not mark as read") && dot(FAILED), "the dot never came back");
  fails = false;
  const entry = document.querySelector('[data-testid="page-counts"]')!.closest("a")!;
  expect(await menu(entry)).toContain("Mark all as read");
  choose("Mark all as read");
  await until(() => reds().length === 0 && onNav() === "" && !dot(FAILED), "the nav's mark left something new");
});

test("an address narrowed to the new ones reaches no adapter by any other read or write either", async () => {
  const sent: string[] = [];
  await openYard(NARROWED, (handlers) =>
    Object.fromEntries(
      Object.entries(handlers).map(([name, answer]) => [
        name,
        (args: Record<string, unknown>) => {
          if (JSON.stringify(args ?? {}).includes(NEW_KEY)) sent.push(name);
          return answer(args);
        },
      ]),
    ),
  );
  await until(() => drawnRows().length === 1 && pills().includes("New 1*"), "the address never narrowed the list");
  await advanceWatch(16_000);
  expect(sent).toEqual([]);
});
