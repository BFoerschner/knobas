/**
 * A search's choice of field on the adapter page over the fake (#2824): the yard's search offers *Key* and *Container*,
 * drawn in the search's box. A choice changes the address and the page reads it again, with the words typed kept; the
 * words are then matched against the field chosen. The table stays the one drawn: nothing is drawn anew for a choice.
 */
import { expect, test } from "vitest";

import { SEARCH_PAUSE_MS } from "../../tf/blocks/TfBlockFilters.svelte";

import { advanceWatch, choice, choose, cells, drawnRows, lines, openYard, pills, reads, searchField, table, text, typeSearch, until, usePageHarness } from "./page-harness";

usePageHarness();

test("the search's choice of field reads the address again and narrows by the field chosen", async () => {
  await openYard();
  expect(choice("Search in")).toEqual(["Key*", "Container"]);
  const drawn = table();
  const row = drawnRows()[5]!;
  const key = lines(cells(row)[1])[0]!;
  // The container's number alone: the digits of one container, in no transfer's key.
  const number = text(cells(row)[2]).split(" ")[1]!;

  choose("Search in", "Container");
  await until(() => reads.at(-1) === "a-yard ?in=container", `a read of the choice: ${JSON.stringify(reads.slice(-2))}`);
  expect(location.hash).toContain("in=container");
  expect(choice("Search in")).toEqual(["Key", "Container*"]);

  typeSearch(number);
  // Past the pause, and the `hashchange` jsdom queues when the field sets the address.
  await advanceWatch(SEARCH_PAUSE_MS + 10);
  await until(() => drawnRows().length === 1, `one row for ${number}: ${drawnRows().length}`);
  expect(lines(cells(drawnRows()[0]!)[1])[0]).toBe(key);
  expect(table()).toBe(drawn);

  // Back to *Key*: the words stay typed and are read against the key, where no transfer has them.
  choose("Search in", "Key");
  await until(() => drawnRows().length === 0, `no row has ${number} in its key: ${drawnRows().length}`);
  expect(searchField()?.value).toBe(number);
  expect(location.hash).not.toContain("in=");
  expect(choice("Search in")).toEqual(["Key*", "Container"]);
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
