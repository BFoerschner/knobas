/**
 * Ways into a message over the fake (spec #2838, #2847): a trace entry that heads a step names each message the step
 * wrote among its changes (#2860), as a chip, a stopped transfer's *Problem* block links the message its step read and the answer it got,
 * and *Overview* lists the messages short, without the viewer. Each opens the *Messages* tab with that message picked,
 * in one press. A row of the yard opens the transfer's *Messages* tab in one press too (story 57, #2869). A link writes nothing, so over a draw from the mirror it stays a link while the block's actions are
 * disabled.
 */
import { expect, test } from "vitest";

import { cells, drawnRows, key, lines, openPage, press, rowOf, shown, text, until, usePageHarness, valueDialog, writes, YARD } from "./page-harness";

usePageHarness();

/** The yard's failed *Restow* transfer: it failed at *Lift*, its second step. */
const TRANSFER = "rail-89806311";
const AT = `${YARD}/transfer/${TRANSFER}`;
/** Its address with message `n` (from 1) picked on *Messages*. */
const picking = (n: number) => `${AT}?message=${TRANSFER}-m${n}&tab=messages`;

const viewer = () => shown()?.querySelector<HTMLElement>(".tf-loose") ?? null;
/** The viewer's header: the picked file's path. */
const viewed = () => text(viewer()?.querySelector("header .tf-p"));
/** The file list's rows by name, the picked one marked `*`. */
const files = () =>
  [...(shown()?.querySelectorAll(".tf-filelist-file") ?? [])].map((row) => `${text(row.querySelector(".tf-filelist-name b"))}${row.getAttribute("aria-current") === "true" ? " *" : ""}`);
const problem = () => shown()?.querySelector<HTMLElement>(".tf-problem") ?? null;
/** The problem block's links, by their words. */
const links = () => [...(problem()?.querySelectorAll<HTMLAnchorElement>("a[href]") ?? [])];

/** Waits for the *Messages* tab with message `n` picked and shown. */
async function opened(n: number, name: string): Promise<void> {
  await until(() => location.hash === picking(n), `the address never picked ${name}`);
  await until(() => viewer() !== null && viewed() === `Restow/${name}`, `${name} never opened`);
  expect(files().filter((row) => row.endsWith(" *"))).toEqual([`${name} *`]);
}

test("a trace chip on the step that wrote a message opens it in the value dialog, and from there Messages with it picked", async () => {
  await openPage(`${AT}?tab=trace`);
  const chip = () => [...(shown()?.querySelectorAll<HTMLElement>("button.tf-tl-chip") ?? [])].find((one) => text(one.closest("li")).startsWith("ordersOut")) ?? null;
  await until(() => chip() !== null, "the trace never drew the chip");
  // *Lift*, the second step, wrote the second message: its heading's change carries the chip.
  expect(text(chip()!.closest("li.tf-tl-e")?.querySelector(".tf-tl-label"))).toContain("Lift");
  press(chip()!);
  press(valueDialog.element()!.querySelector<HTMLAnchorElement>("a.tf-btn")!);
  await opened(2, "ordersOut");
});

test("the problem block links the message its step read and the answer it got, beside its action, and each opens it", async () => {
  await openPage(AT);
  await until(() => links().length === 2, "the problem's links never drew");
  expect(links().map(text)).toEqual(["Message read: statusIn", "Answer: ordersOut"]);
  expect([...problem()!.querySelectorAll("button")].map(text)).toEqual(["Retry"]);
  press(links()[1]!);
  await opened(2, "ordersOut");
  expect(writes, "a link writes nothing").toEqual([]);
});

test("Overview lists the first messages short, says how many there are, with no viewer, and a row opens Messages with it picked", async () => {
  await openPage(AT);
  await until(() => files().length === 4, "the short list never drew");
  expect(files(), "nothing is picked on the short list").toEqual(["statusIn", "ordersOut", "invoiceOut", "desadvOut"]);
  // Cut at a limit (#2869), the list says so, as a timeline does: a failed transfer wrote eight (#2843).
  expect(text(shown()!.querySelector(".tf-filelist-cut"))).toBe("Showing the first 4 of 8 files. All files");
  expect(viewer()).toBeNull();
  // It draws no viewer, so `[` and `]` do nothing here and it says no keys (#2892).
  expect(shown()!.querySelector(".tf-filelist-keys")).toBeNull();
  const row = shown()!.querySelectorAll<HTMLAnchorElement>(".tf-filelist-file")[2]!;
  expect(row.getAttribute("href")).toBe(picking(3));
  press(row);
  await opened(3, "invoiceOut");
});

test("the short list's cut line opens Messages, which holds the whole list, with no message picked in the address (#2892)", async () => {
  await openPage(AT);
  await until(() => files().length === 4, "the short list never drew");
  press(shown()!.querySelector(".tf-filelist-cut a")!);
  await until(() => files().length === 8 && viewer() !== null, "Messages never drew the whole list");
  expect(location.hash).toBe(`${AT}?tab=messages`);
});

test("a yard row's Messages link opens the transfer's Messages tab in one press, and J steps on keeping it", async () => {
  await openPage(YARD);
  await until(() => rowOf(TRANSFER) !== undefined, "the yard never drew the transfer");
  const keys = drawnRows().map((row) => lines(cells(row)[1])[0]!);
  const next = keys[keys.indexOf(TRANSFER) + 1]!;
  const link = rowOf(TRANSFER)!.querySelector<HTMLAnchorElement>(".tf-vt-links a")!;
  expect(text(link)).toBe("Messages");
  expect(link.getAttribute("href")).toBe(`${AT}?tab=messages`);
  press(link);
  await until(() => location.hash === `${AT}?tab=messages` && files().length === 8 && viewer() !== null, "the Messages tab never opened");
  expect(writes, "a link writes nothing").toEqual([]);
  // Opened from the row, the yard is the list `J` walks, and the next transfer opens on its tab.
  key("j");
  expect(location.hash).toBe(`${YARD}/transfer/${next}?tab=messages`);
});

test("over a draw from the mirror the problem's action is disabled and its links are not", async () => {
  // The source never answers: what the page draws is the mirror's.
  await openPage(AT, (handlers) => ({ ...handlers, page_view: () => new Promise(() => {}) }));
  await until(() => problem() !== null && links().length === 2, "the mirror's draw never came with the links");
  const retry = [...problem()!.querySelectorAll("button")].find((b) => text(b) === "Retry")!;
  expect(retry.getAttribute("aria-disabled")).toBe("true");
  expect(links().map((a) => [a.getAttribute("aria-disabled"), a.getAttribute("href")])).toEqual([
    [null, picking(1)],
    [null, picking(2)],
  ]);
});
