/**
 * A list narrowed as the reader types, over the fake (#2974), as the fixture's 1.17.0 build hands it: the yard's
 * *Transfer*, *Container*, *Lane and flow*, *At* and *Seal and gang* are searched, and the search's key `q` is one the
 * page does not name. Each letter narrows the rows the table holds through the app's ranking (the fake's stand-in,
 * `fakeHeldRank`), with no read, best first, the letters marked; the foot says how many match and offers the server's
 * own search, `ask`, with its field.
 */
import { expect, test } from "vitest";

import { SEARCH_PAUSE_MS } from "../../tf/blocks/TfBlockFilters.svelte";
import { joinYard } from "./fake/views/adapter-page";

import { advanceWatch, button, cells, choice, choose, drawnRows, key, keyOn, openPage, openYard, press, reads, searchField, shown, table, text, typeSearch, until, usePageHarness, YARD, fakeClock, type Handlers } from "./page-harness";

usePageHarness();

/** A drawn row's key: its cell's words are marked in pieces while words are typed. */
const keyOf = (row: HTMLElement): string => row.dataset["key"]!;
/** The drawn rows' keys, in the order drawn. */
const keys = (): string[] => drawnRows().map(keyOf);
/** The table's foot: what the words narrowed. */
const foot = (): HTMLElement | null => table()?.querySelector<HTMLElement>(".tf-vt-foot") ?? null;
/** The words of a cell's marks. */
const marked = (cell: Element | undefined): string[] => [...(cell?.querySelectorAll("mark") ?? [])].map(text);
/** A row's pairs cell, the last before its links and actions. */
const pairsCell = (row: HTMLElement): HTMLElement => row.querySelector<HTMLElement>(".tf-vt-plist")!;
/** A row's pairs as drawn: `name value` each, in the order drawn. */
const pairsOf = (row: HTMLElement): string[] => [...pairsCell(row).querySelectorAll(".tf-vt-pair")].map(text);

/** The fake's held ranking, answered in the reverse order: the table draws the ranking's order, whatever it is. */
const reversed = (handlers: Handlers): Handlers => ({
  ...handlers,
  fuzzy_rank_held: (args) => [...(handlers["fuzzy_rank_held"]!(args) as unknown[])].reverse(),
});

test("each letter narrows the rows held, with no read, in the ranking's order, the matched letters marked", async () => {
  await openYard(reversed);
  const held = keys();
  const before = reads.length;
  typeSearch("r");
  typeSearch("ra");
  typeSearch("rai");
  typeSearch("rail");
  const rail = held.filter((one) => one.startsWith("rail-"));
  // No pause waited for: the list narrows as the letter lands.
  await until(() => drawnRows().length === rail.length, `the rail transfers alone: ${drawnRows().length}`);
  // The ranking's best first: here, as the stand-in answered reversed, the last rail transfer held.
  expect(keys()).toEqual([...rail].reverse());
  const first = drawnRows()[0]!;
  // The ranking marks a word where it first matched: in the key.
  await until(() => marked(cells(drawnRows()[0]!)[1]).length > 0, "the marks land with the answer");
  expect(marked(cells(first)[1])).toEqual(["rail"]);
  // The words go to the address after the pause, and nothing is read for them.
  await advanceWatch(SEARCH_PAUSE_MS + 10);
  await until(() => location.hash.includes("q=rail"), `the address takes the words: ${location.hash}`);
  expect(reads.slice(before)).toEqual([]);
  expect(shown()?.querySelector(".tf-fsearch select"), "the field's choice is not in the box").toBeNull();

  // Cleared, the rows return to their places.
  typeSearch("");
  await until(() => drawnRows().length === held.length, "every row again");
  expect(keys()).toEqual(held);
});

test("two words match in any order, each in any searched cell, and a cell's matched pairs come first", async () => {
  await openYard();
  const row = drawnRows().find((one) => keyOf(one).startsWith("rail-") && pairsOf(one)[1] !== "gang empty")!;
  const seal = pairsOf(row)[0]!.split(" ")[1]!;
  const gang = pairsOf(row)[1]!.replace(/^gang /, "");
  expect(pairsOf(row)).toEqual([`seal ${seal}`, `gang ${gang}`]);
  for (const words of [`rail ${seal}`, `${seal} rail`]) {
    typeSearch(words);
    // The ranking's answer, which marks the letters: until it lands the filter as it was draws the row unmarked.
    await until(() => keys().length === 1 && marked(cells(drawnRows()[0]!)[1]).length > 0, `${words} keeps one row, marked: ${keys().length}`);
    expect(keys()).toEqual([keyOf(row)]);
    const one = drawnRows()[0]!;
    expect(marked(cells(one)[1])).toContain("rail");
    expect(marked(pairsCell(one))).toEqual([seal]);
  }
  // The gang matched and the seal not: the gang is drawn first.
  typeSearch("rail gang");
  await until(() => keys().length > 1 && marked(pairsCell(drawnRows()[0]!)).length > 0, `the rail transfers with a gang: ${keys().length}`);
  const first = drawnRows()[0]!;
  expect(pairsOf(first)[0]).toMatch(/^gang Gang \d$/);
  expect(pairsOf(first)[1]).toMatch(/^seal SL-\d+$/);
});

test("a pairs cell draws each pair as its name and its value, an empty value as empty, whole in its title", async () => {
  await openYard();
  const waiting = drawnRows().find((row) => pairsOf(row)[1] === "gang empty")!;
  expect(waiting, "a waiting transfer has no gang").toBeDefined();
  const cell = pairsCell(waiting);
  expect(cell.querySelector(".tf-vt-pair-none")?.textContent).toBe("empty");
  expect([...cell.querySelectorAll(".tf-vt-pair-n")].map(text)).toEqual(["seal", "gang"]);
  expect(cell.title).toMatch(/^seal: SL-\d+, gang: empty$/);
  const working = drawnRows().find((row) => pairsOf(row)[1]!.startsWith("gang Gang"))!;
  expect(pairsCell(working).querySelector(".tf-vt-pair-none")).toBeNull();
  expect(table()?.classList.contains("tf-vt-two"), "two lines high").toBe(true);
});

test("the foot says how many of the rows held match and what the server holds, and asks the server", async () => {
  await openYard();
  expect(foot(), "nothing typed: today's foot").toBeNull();
  typeSearch("rail");
  await until(() => drawnRows().length === 13, `the rail transfers: ${drawnRows().length}`);
  // The fake's log holds one more in the last 30 minutes than the yard: the server holds it.
  expect(text(foot()?.querySelector("p"))).toBe("13 of the newest 39 match. The server holds 40.");
  expect(choice("Search in")).toEqual(["Key*", "Container"]);
  typeSearch("no-such-transfer");
  await until(() => drawnRows().length === 0, "nothing matches");
  expect(text(foot()?.querySelector("p"))).toBe("None of the newest 39 match. The server holds 40.");
  expect(shown()?.querySelector(".tf-vt-none"), "the foot's line is the answer").toBeNull();

  typeSearch("rail");
  await until(() => drawnRows().length === 13, "the rail transfers again");
  const before = reads.length;
  press(button("Ask the server for a transfer"));
  await until(() => reads.slice(before).some((read) => read.includes("ask=rail")), `a read that asks: ${JSON.stringify(reads.slice(before))}`);
  await until(() => text(foot()?.querySelector("p")) === 'The server was asked for "rail" in Key. 13 of its newest 13 match.', `the asked foot: ${text(foot())}`);
  // Once asked, no way to ask again: and with the box cleared, the foot says only what was asked.
  expect(() => button("Ask the server for a transfer")).toThrow();
  typeSearch("");
  await until(() => text(foot()?.querySelector("p")) === 'The server was asked for "rail" in Key.', `the box cleared: ${text(foot())}`);
  typeSearch("rail");
  press(button("Show the list again"));
  await until(() => !location.hash.includes("ask="), "the ask unset");
  await until(() => text(foot()?.querySelector("p")) === "13 of the newest 39 match. The server holds 40.", `the list again: ${text(foot())}`);
});

test("past the yard's 39 the foot says what the server holds", async () => {
  await openYard();
  choose("Started", "Last 2 hours");
  await until(() => location.hash.includes("range=2h"), "the range set");
  await until(() => reads.at(-1)?.includes("range=2h") === true, "a read of it");
  typeSearch("a");
  // The read of the range lands a few tasks after it is sent (#3057: a named read settles through its call-off).
  await until(() => text(foot()?.querySelector("p")).endsWith("The server holds 160."), `the range's answer: ${text(foot())}`);
  expect(text(foot()?.querySelector("p"))).toMatch(/^\d+ of the newest 39 match\. The server holds 160\.$/);
});

test("a row that joins while the reader types is matched as the others are", async () => {
  await openYard();
  const last = drawnRows().at(-1)!;
  // Its container's number: no other row holds it.
  const number = text(cells(last)[2]).split(" ")[1]!;
  typeSearch(number);
  await until(() => keys().length === 1, `one row has ${number}: ${keys().length}`);
  joinYard(1);
  await advanceWatch(5_000);
  // The fake's joined row is a copy of its last: it holds the number too.
  await until(() => keys().length === 2, `the row that joined matches: ${keys().join(", ")}`);
  expect(keys()).toContain("joined-1");
  expect(marked(cells(drawnRows().find((row) => keyOf(row) === "joined-1")!)[2])).toEqual([number]);
});

test("Enter opens the one match, and J walks the narrowed rows", async () => {
  await openYard();
  typeSearch("rail");
  await until(() => drawnRows().length === 13, "the rail transfers");
  const [first, second] = keys();
  press(drawnRows()[0]!);
  await until(() => location.hash.includes(`transfer/${first}`), `the first opens: ${location.hash}`);
  key("j");
  await until(() => location.hash.includes(`transfer/${second}`), `J walks to the second rail transfer: ${location.hash}`);

  location.hash = YARD;
  await until(() => drawnRows().length === 39, "the yard again");
  const number = text(cells(drawnRows()[3]!)[2]).split(" ")[1]!;
  const one = keyOf(drawnRows()[3]!);
  typeSearch(number);
  keyOn(searchField()!, "Enter");
  await until(() => location.hash.includes(`transfer/${one}`), `Enter opens the one match: ${location.hash}`);
});

test("an address with words narrows the rows held as it opens", async () => {
  fakeClock();
  await openPage(`${YARD}?q=rail`);
  await until(() => drawnRows().length === 13, `the rail transfers: ${drawnRows().length}`);
  expect(searchField()?.value).toBe("rail");
  expect(reads.every((read) => !read.includes("ask=")), "nothing asked of the server").toBe(true);
});

test("while the pointer is on the table a read moves no row: one that newly matches waits until it leaves", async () => {
  await openYard();
  const last = drawnRows().at(-1)!;
  const number = text(cells(last)[2]).split(" ")[1]!;
  typeSearch(number);
  await until(() => keys().length === 1, `one row has ${number}: ${keys().length}`);
  table()!.dispatchEvent(new Event("pointerenter"));
  joinYard(1);
  await advanceWatch(5_000);
  await until(() => reads.length > 1, "a watch read");
  await advanceWatch(0);
  expect(keys(), "the row that joined waits while the reader is on the table").toEqual([keyOf(last)]);
  table()!.dispatchEvent(new Event("pointerleave"));
  await until(() => keys().length === 2, `it joins once the reader leaves: ${keys().join(", ")}`);
  expect(keys()).toContain("joined-1");
});

test("an asked answer with no row says the adapter's own line, and the foot what was asked", async () => {
  await openYard();
  typeSearch("no-such-transfer");
  await until(() => drawnRows().length === 0, "nothing held matches");
  press(button("Ask the server for a transfer"));
  await until(() => text(foot()?.querySelector("p")) === 'The server was asked for "no-such-transfer" in Key.', `the asked foot: ${text(foot())}`);
  await until(() => text(shown()?.querySelector(".tf-vt-none")) === "Searched every transfer of the last 30 minutes: none matches.", "the adapter's line");
});
