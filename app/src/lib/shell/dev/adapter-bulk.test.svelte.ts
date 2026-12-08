/**
 * The bulk bar on the adapter page over the fake (spec #2784, #2800): while rows are picked, a bar says how many and
 * offers each bulk-able action they carry, matched by its write and its fixed values. Each acts on the picked rows whose
 * own action is enabled and says how many it leaves out, in the words of those rows' disabled reasons. A bulk always
 * asks, in the shell's sentence with the count and then the action's own; confirmed, it queues one write for each row
 * in one command, in the table's order, each row echoing its own, and the picks clear.
 */
import { expect, test } from "vitest";

import { actions, advanceWatch, bar, barButton, box, bulks, dialog, dialogButton, drawnRows, fakeClock, offers, openPage, picked, press, rowOf, text, until, usePageHarness, writes, YARD, type Handlers } from "./page-harness";

usePageHarness();

/** The fake yard at noon: running rows carry *Pause*, a waiting one a disabled *Pause*, the failed one *Retry…*. */
const RUNNING = ["reefer-89806319", "feeder-89806318", "rail-89806317"];
const DONE = "reefer-89806316";
const WAITING = "rail-89806314";
const FAILED = "rail-89806311";
const PAUSED = "rail-89806305";
const WAITS = "A waiting transfer can be paused once the yard lets it go.";

async function yard(change?: (handlers: Handlers) => Handlers) {
  fakeClock();
  await openPage(YARD, change);
  await until(() => drawnRows().length === 39, "the table never drew");
}

/** The open dialog's paragraphs: what it says. */
const dialogLines = () => [...(dialog()?.querySelectorAll("p") ?? [])].map(text);

/** Ticks the boxes of the rows keyed `keys`, one press each. */
function pick(...keys: string[]) {
  for (const key of keys) press(box(rowOf(key))!);
}

test("picking rows shows the bar with the count and each bulk action they carry; clearing the picks hides it", async () => {
  await yard();
  expect(bar(), "nothing picked, no bar").toBeNull();

  pick(RUNNING[0]!, RUNNING[1]!);
  expect(bar()?.querySelector("b")?.textContent).toBe("2 picked");
  expect(offers(), "an action every picked row takes says no count of its own").toEqual(["Pause…"]);

  pick(PAUSED);
  expect(bar()?.querySelector("b")?.textContent).toBe("3 picked");
  expect(offers(), "one for each action the picked rows carry, in the order the rows carry them").toEqual(["Pause 2… (1 left out)", "Resume 1… (2 left out)"]);

  press(barButton("Clear"));
  expect(bar()).toBeNull();
  expect(drawnRows().filter((row) => box(row)?.checked === true)).toEqual([]);
});

test("an action counts only the picked rows where it is enabled, and says how many it leaves out in their disabled reasons", async () => {
  await yard();
  pick(RUNNING[0]!, DONE, WAITING, FAILED);
  expect(offers()).toEqual([`Pause 1… (3 left out: ${WAITS})`, "Retry 1… (3 left out)"]);
});

test("a bulk action no picked row can take is drawn disabled, with its reason", async () => {
  await yard();
  pick(WAITING);
  const pause = barButton("Pause");
  expect(pause.getAttribute("aria-disabled")).toBe("true");
  expect(pause.title).toBe(WAITS);
});

test("a bulk always asks, in the shell's sentence with the count, and the action's own sentence follows where it has one", async () => {
  await yard();
  pick(RUNNING[0]!, RUNNING[1]!, WAITING);
  press(barButton("Pause"));
  expect(text(dialog()?.querySelector("h2, [role=heading], .tf-dtitle") ?? null) || text(dialog())).toContain("Pause on 2 rows");
  expect(dialogLines(), "an action that asks nothing on a row still asks in a bulk").toEqual(["Pause on 2 of the 3 picked rows goes to Harbour yard, one write for each."]);
  expect(writes, "nothing queued before the reader confirms").toEqual([]);
  press(dialogButton("Cancel"));

  pick(RUNNING[0]!, RUNNING[1]!, WAITING, FAILED);
  expect(picked()).toEqual([FAILED]);
  press(barButton("Retry"));
  expect(dialogLines()).toEqual(["Retry on 1 picked row goes to Harbour yard, one write for each.", `Retry ${FAILED} from Lift? It runs the step again with what it had.`]);
});

test("confirmed, a bulk queues one write for each row in one command, in the table's order, and each row echoes queued, sent, then its new state", async () => {
  await yard();
  pick(RUNNING[2]!, RUNNING[0]!, WAITING);
  press(barButton("Pause"));
  press(dialogButton("Pause 2"));
  await advanceWatch(0);
  const pause = (key: string) => ({ SourceAction: { entity: `a-yard:${key}`, id: "pause_transfer", fields: {} } });
  expect(bulks, "one command, the rows in the table's order, the waiting row left out").toEqual([[pause(RUNNING[0]!), pause(RUNNING[2]!)]]);
  expect(dialog()).toBeNull();
  expect(picked(), "the picks clear once the bulk is queued").toEqual([]);
  expect(bar()).toBeNull();
  expect([RUNNING[0]!, RUNNING[2]!, RUNNING[1]!, WAITING].map((key) => text(actions(rowOf(key))))).toEqual(["Pause queued", "Pause queued", "Pause", "Pause"]);

  await advanceWatch(700);
  expect([RUNNING[0]!, RUNNING[2]!].map((key) => text(actions(rowOf(key))))).toEqual(["Pause sent", "Pause sent"]);
  await advanceWatch(2_100);
  expect([RUNNING[0]!, RUNNING[2]!].map((key) => text(actions(rowOf(key)))), "each row's echo went; its own action for its new state stands").toEqual(["Resume", "Resume"]);
});

test("cancelling the ask queues nothing and keeps the picks", async () => {
  await yard();
  pick(RUNNING[0]!, RUNNING[1]!);
  press(barButton("Pause"));
  press(dialogButton("Cancel"));
  await advanceWatch(0);
  expect(dialog()).toBeNull();
  expect(writes).toEqual([]);
  expect(picked()).toEqual([RUNNING[0], RUNNING[1]]);
  expect(offers()).toEqual(["Pause…"]);
});

test("a bulk the queue refuses queues nothing, says why, and keeps the ask open and the picks", async () => {
  await yard((handlers) => ({ ...handlers, submit_writes: () => Promise.reject({ code: "invalid", message: "write 2 of 2: no such transfer" }) }));
  pick(RUNNING[0]!, RUNNING[1]!);
  press(barButton("Pause"));
  press(dialogButton("Pause 2"));
  await advanceWatch(0);
  expect(writes).toEqual([]);
  expect(text(document.querySelector(".tf-toasts") ?? document.body)).toContain("Could not queue the writes: write 2 of 2: no such transfer");
  expect(dialog()).not.toBeNull();
  expect(picked()).toEqual([RUNNING[0], RUNNING[1]]);
  expect(drawnRows().map((row) => text(actions(row))).filter((words) => words.includes("queued"))).toEqual([]);
});
