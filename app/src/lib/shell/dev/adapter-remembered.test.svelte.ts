/**
 * The page's last answers in memory (spec #3047, #3058), over the fake, the app's own mount. A transfer gone back to
 * within its pace paints from memory and is not read again until its pace has passed since that answer. `J` and `K`
 * paint at once: from a row opened from the yard, the draws of the transfers they lead to are asked of the mirror once
 * the row is drawn, and never of the source; `J` then paints the next transfer from that draw as the address moves,
 * while its source read is still out.
 */
import { flushSync } from "svelte";
import { expect, test } from "vitest";

import type { PageAddress } from "../../ipc/entity";
import { advanceWatch, drawnRows, fakeClock, key, openPage, press, reads, title, until, usePageHarness, YARD } from "./page-harness";

usePageHarness();

/** The title of the page head an answer draws. */
function headTitle(answer: unknown): string | null {
  if (typeof answer !== "object" || answer === null) return null;
  const one = answer as Record<string, unknown>;
  if (one["type"] === "page_head" && typeof one["title"] === "string") return one["title"];
  for (const inner of Object.values(one)) {
    const found = headTitle(inner);
    if (found !== null) return found;
  }
  return null;
}

test("from the yard, J and K's draws are asked of the mirror alone, and J paints the next transfer as the address moves", async () => {
  /** Each `page_held` asked, by path, with its answer once it came. */
  const held = new Map<string, unknown>();
  let holdReads = false;
  const heldReads: (() => void)[] = [];
  await openPage(YARD, (handlers) => ({
    ...handlers,
    page_held: async (args) => {
      const path = (args["address"] as PageAddress).path;
      held.set(path, undefined);
      const answer: unknown = await handlers["page_held"]!(args);
      held.set(path, answer);
      return answer;
    },
    page_view: (args) =>
      holdReads ? new Promise((resolve) => heldReads.push(() => resolve(handlers["page_view"]!(args)))) : handlers["page_view"]!(args),
  }));
  await until(() => drawnRows().length > 3, "the yard never drew");
  press(drawnRows()[1]!);
  const opened = location.hash.slice(`${YARD}/`.length);
  await until(() => reads.includes(`a-yard ${opened}`) && title() !== "", "the transfer never opened");
  const ahead = () => [...held.keys()].filter((path) => path !== opened && path !== "");
  await until(() => ahead().length === 2 && ahead().every((path) => held.get(path) !== undefined), "the neighbours were never drawn ahead");
  expect(
    reads.filter((one) => ahead().some((path) => one === `a-yard ${path}`)),
    "the source is not read for them",
  ).toEqual([]);

  holdReads = true;
  const arrived = new Promise((resolve) => window.addEventListener("hashchange", resolve, { once: true }));
  key("j");
  const next = location.hash.slice(`${YARD}/`.length);
  expect(ahead(), "J goes to one of the two drawn ahead").toContain(next);
  await arrived;
  flushSync();
  const drawnAhead = headTitle(held.get(next));
  expect(drawnAhead).not.toBeNull();
  expect(title(), "painted from the draw ahead, with nothing awaited after the address moved").toContain(drawnAhead);
  expect([...held.keys()].filter((path) => path === next), "its draw was not asked again").toHaveLength(1);
  await until(() => heldReads.length === 1, "the next transfer was never read from the source behind its draw");
  expect(reads.at(-1)).toBe(`a-yard ${next}`);
  for (const release of heldReads) release();
});

test("a transfer gone back to within its pace paints from memory, and the watch reads it one pace after that answer", async () => {
  // A transfer's address names a pace of 2 s of its own (the fake's `head`).
  const [one, other] = ["transfer/rail-89806311", "transfer/feeder-89806318"];
  fakeClock();
  await openPage(`${YARD}/${one}`);
  await until(() => reads.includes(`a-yard ${one}`) && title() !== "", "the first transfer never drew");
  const first = title();
  location.hash = `${YARD}/${other}`;
  await until(() => reads.includes(`a-yard ${other}`) && title() !== first && title() !== "", "the other transfer never drew");
  await advanceWatch(1_000);
  reads.length = 0;

  location.hash = `${YARD}/${one}`;
  await until(() => title() === first, "the first transfer was not drawn again");
  expect(reads, "read within its pace: the source is not asked").toEqual([]);
  // Its answer was read a second ago: the watch reads it a pace after that, not a pace after the return.
  await advanceWatch(1_100);
  expect(reads).toEqual([`a-yard ${one}`]);
});
