/**
 * A search's choice of field on the adapter page over the fake (#2824): the yard's search offers *Key* and *Container*.
 * Beside a list narrowed as the reader types (#2974, the fixture's 1.17.0 build), the choice stands in the table's foot,
 * beside the way to the server's own search: a choice changes the address and the page reads it again, with the words
 * typed kept, and the server is then asked for the words in the field chosen. The table stays the one drawn.
 */
import { expect, test } from "vitest";

import { advanceWatch, button, choice, choose, cells, drawnRows, lines, openYard, pills, press, reads, searchField, table, text, typeSearch, until, usePageHarness } from "./page-harness";

usePageHarness();

test("the search's choice of field stands in the foot, and the server is asked in the field chosen", async () => {
  await openYard();
  const drawn = table();
  const row = drawnRows()[5]!;
  const key = lines(cells(row)[1])[0]!;
  // The container's number alone: the digits of one container, in no transfer's key.
  const number = text(cells(row)[2]).split(" ")[1]!;

  typeSearch(number);
  await until(() => drawnRows().length === 1, `one row holds ${number}: ${drawnRows().length}`);
  expect(choice("Search in")).toEqual(["Key*", "Container"]);
  choose("Search in", "Container");
  await until(() => reads.at(-1)?.includes("in=container") === true, `a read of the choice: ${JSON.stringify(reads.slice(-2))}`);
  expect(choice("Search in")).toEqual(["Key", "Container*"]);
  expect(searchField()?.value, "the words stay typed").toBe(number);

  press(button("Ask the server for a transfer"));
  await until(() => reads.at(-1)?.includes(`ask=${number}`) === true, `a read that asks: ${JSON.stringify(reads.slice(-2))}`);
  await until(() => text(table()?.querySelector(".tf-vt-foot p")) === `The server was asked for "${number}" in Container. 1 of its 1 matches.`, `the asked foot: ${text(table()?.querySelector(".tf-vt-foot"))}`);
  expect(lines(cells(drawnRows()[0]!)[1])[0]).toBe(key);
  expect(table()).toBe(drawn);
});

/** How many transfers the filter bar's pills count, together: one pill each state. */
const counted = (): number => pills().reduce((sum, one) => sum + Number(one.replace(/\*$/, "").split(" ").at(-1)), 0);

test("a range chosen with the focus left on its select: the filter bar counts the narrowed table (#2913)", async () => {
  await openYard();
  const every = drawnRows().length;
  expect(counted(), "the pills count every transfer the table lists").toBe(every);

  choose("Started", "Last 5 minutes");
  expect(document.activeElement?.getAttribute("aria-label"), "the reader is still on the choice").toBe("Started");
  await until(() => reads.at(-1) === "a-yard ?range=5m", `a read of the range: ${JSON.stringify(reads.slice(-2))}`);
  await until(() => drawnRows().length < every, "the narrowed table never drew");
  expect(counted(), "a read lands under a choice, which holds no half-typed words").toBe(drawnRows().length);
  expect(document.activeElement?.getAttribute("aria-label"), "and the reader is still on it").toBe("Started");
});
