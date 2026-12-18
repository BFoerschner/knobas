/**
 * The adapter page's writes over the fake (#2748, #2749, #2750; restored for #2798): a row's action, the head's action
 * to the address, and *Ask before every write*, each queued, asked and echoed where it was pressed. These pin the one
 * write path (`tf/adapter-page/writes.svelte.ts`) that a bulk and an action naming its items will share.
 */
import { expect, test, vi } from "vitest";

import { chooseAsks } from "../../tf/adapter-page/asks.svelte";
import { carryFourActions } from "./fake/views/adapter-page";
import { actions, advanceWatch, button, dialog, dialogButton, drawnRows, head, openYard, press, reads, rowOf, shown, text, until, usePageHarness, writes, YARD } from "./page-harness";

usePageHarness();

/** The yard's first transfer, running; and its only failed one. */
const RUNNING = "reefer-89806319";
const FAILED = "rail-89806311";

/** The words of the head's title line, where a write to the address echoes. */
const headline = () => text(head()?.querySelector("h1"));
/** The value of the head's fact *gate*. */
const gate = () => text([...(shown()?.querySelectorAll("dt") ?? [])].find((term) => text(term) === "gate")?.nextElementSibling);

test("a row's action that asks nothing is queued at once, echoes queued then sent on its row, and goes once a read shows the state", async () => {
  await openYard();
  press(button("Pause"));
  await advanceWatch(0);
  expect(writes).toEqual([{ SourceAction: { entity: `a-yard:${RUNNING}`, id: "pause_transfer", fields: {} } }]);
  expect(text(actions(rowOf(RUNNING))), "the echo stands where the action was").toBe("Pause queued");
  expect(location.hash, "pressing an action opens no row").toBe(YARD);

  await advanceWatch(700);
  expect(text(actions(rowOf(RUNNING)))).toBe("Pause sent");
  reads.length = 0;
  await advanceWatch(2_100);
  expect(reads.length, "landed, the page is read 2 s on").toBeGreaterThan(0);
  expect(text(actions(rowOf(RUNNING))), "the echo went; the row's own action for its new state stands").toBe("Resume");
  await advanceWatch(16_000);
  expect(reads.length, "every 2 s for 20 s").toBeGreaterThanOrEqual(8);
});

test("a row's action that declares a dialog asks in the adapter's sentence, and queues on its primary", async () => {
  await openYard();
  press(button("Retry"));
  expect(text(dialog())).toContain(`Retry ${FAILED} from`);
  expect(writes, "nothing queued before the reader confirms").toEqual([]);
  press(dialogButton("Retry"));
  await advanceWatch(0);
  expect(writes).toEqual([{ SourceAction: { entity: `a-yard:${FAILED}`, id: "retry_transfer", fields: {} } }]);
  expect(text(actions(rowOf(FAILED)))).toBe("Retry queued");
  expect(dialog(), "asked once").toBeNull();
});

test("the head's action names no item: it is written to the address, and its echo stands in the head and on no row", async () => {
  await openYard();
  expect(gate()).toBe("open");
  press(button("Close the gate"));
  expect(text(dialog())).toContain("Close the yard's gate? No transfer starts until it is opened again.");
  press(dialogButton("Close the gate"));
  await advanceWatch(0);
  expect(writes).toEqual([
    {
      SourceAction: {
        entity: "a-yard:wasm-fixture:survey-desk/",
        id: "close_gate",
        fields: { "knobas:address": JSON.stringify({ page: "wasm-fixture:survey-desk", path: "", state: {} }) },
      },
    },
  ]);
  expect(headline()).toContain("Close the gate queued");
  expect(drawnRows().map((row) => text(actions(row))).filter((words) => words.includes("queued")), "no row echoes a write to the address").toEqual([]);
  await advanceWatch(700);
  expect(headline()).toContain("Close the gate sent");
  await advanceWatch(2_100);
  expect(headline(), "a read asked after it was sent shows the state itself").not.toContain("Close the gate");
  expect(gate()).toBe("closed");

  press(button("Open the gate"));
  await advanceWatch(0);
  expect(writes, "Open the gate asks nothing: it goes at once").toHaveLength(2);
  expect(headline()).toContain("Open the gate queued");
});

test("with Ask before every write on, a row's action that declares no dialog asks in the shell's sentence naming the source", async () => {
  await openYard((h) => {
    h["set_page_asks_first"]!({ id: "a-yard", on: true });
    return h;
  });
  press(button("Pause"));
  expect(text(dialog()), "the action's name, its target's title and the source").toContain(`Pause on ${RUNNING} goes to Harbour yard.`);
  expect(writes, "nothing goes before the reader says so").toEqual([]);
  press(dialogButton("Pause"));
  await advanceWatch(0);
  expect(writes).toEqual([{ SourceAction: { entity: `a-yard:${RUNNING}`, id: "pause_transfer", fields: {} } }]);
  expect(text(actions(rowOf(RUNNING)))).toBe("Pause queued");
});

test("with Ask before every write on, an action that declares a dialog asks in the adapter's sentence, once", async () => {
  await openYard((h) => {
    h["set_page_asks_first"]!({ id: "a-yard", on: true });
    return h;
  });
  press(button("Retry"));
  expect(document.querySelectorAll("[role=dialog]"), "one dialog").toHaveLength(1);
  expect(text(dialog())).toContain(`Retry ${FAILED} from`);
  expect(text(dialog()), "not the shell's sentence").not.toContain("goes to Harbour yard");
  press(dialogButton("Retry"));
  await advanceWatch(0);
  expect(writes).toHaveLength(1);
  expect(dialog()).toBeNull();
});

test("with Ask before every write on, the head's write to the address asks too, by the address's title", async () => {
  await openYard();
  press(button("Close the gate"));
  press(dialogButton("Close the gate"));
  await advanceWatch(700);
  await advanceWatch(2_100);
  await until(() => gate() === "closed", "the gate never closed");
  await chooseAsks("a-yard", true);
  await advanceWatch(0);
  writes.length = 0;
  press(button("Open the gate"));
  expect(text(dialog())).toContain("Open the gate on Yard goes to Harbour yard.");
  expect(writes).toEqual([]);
});

test("a write pressed from a row's … menu asks as its button does, and its echo stands in the row's actions (#3015)", async () => {
  // A table too narrow for a button beside its columns, where every action is behind the ….
  const width = vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockReturnValue(700);
  try {
    await openYard((handlers) => (carryFourActions(true), handlers));
    const WAITING = "rail-89806314";
    const entry = (words: string) => {
      press(actions(rowOf(WAITING))!.querySelector("[aria-haspopup=menu]")!);
      return [...document.querySelectorAll<HTMLElement>("[role=menuitem]")].find((one) => text(one) === words)!;
    };
    press(entry("Delete"));
    expect(text(dialog())).toContain(`Delete ${WAITING}?`);
    expect(writes, "nothing queued before the reader confirms").toEqual([]);
    press(dialogButton("Cancel"));

    press(entry("Recover"));
    await advanceWatch(0);
    expect(writes).toEqual([{ SourceAction: { entity: `a-yard:${WAITING}`, id: "recover_transfer", fields: {} } }]);
    expect(text(actions(rowOf(WAITING)))).toBe("Recover queued");
    expect(location.hash, "an entry opens no row").toBe(YARD);
  } finally {
    width.mockRestore();
  }
});
