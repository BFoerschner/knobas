/**
 * The yard's channels over the fake (#2796, spec #2784): the *Channels* tab is drawn at the yard and at each lane, with
 * the lane column only where the scope is wider than one lane; each row offers only the writes its state allows;
 * *Stop…* asks in the fixture's sentence, *Start* and *Reset* only under *Ask before every write*; a write echoes on its
 * row and lands as the channel's new state.
 */
import { expect, test } from "vitest";

import { actions, advanceWatch, cells, dialog, dialogButton, drawnRows, fakeClock, headers, lines, openPage, press, rowOf, text, until, usePageHarness, writes, YARD } from "./page-harness";

usePageHarness();

const CHANNELS = `${YARD}?tab=channels`;

async function channels(hash = CHANNELS, change?: Parameters<typeof openPage>[1]) {
  fakeClock();
  await openPage(hash, change);
  await until(() => headers().includes("Direction"), "the channels table never drew");
}

/** A row's write buttons, by their words. */
const buttons = (row: HTMLElement | undefined): HTMLButtonElement[] => [...(actions(row)?.querySelectorAll<HTMLButtonElement>("button") ?? [])];
const words = (row: HTMLElement | undefined): string[] => buttons(row).map(text);
/** A row's state as its mark names it to a reader (`Running`, `Stopped`). */
const state = (row: HTMLElement | undefined): string => (row === undefined ? "" : (cells(row)[0]?.querySelector("[role=img]")?.getAttribute("aria-label") ?? ""));

test("the yard's Channels tab lists every channel with a lane column, a lane's its own without one", async () => {
  await channels();
  expect(headers()).toEqual(["", "Channel", "Lane", "Type", "Direction", "Steps", "Last error", "Failed at", "Actions"]);
  expect(drawnRows()).toHaveLength(7);
  expect(lines(cells(rowOf("REEFER_CRANE_OUT")!)[1]), "its reference with its name").toEqual(["REEFER_CRANE_OUT", "Reefer cranes"]);

  location.hash = `${CHANNELS}&scope=reefer`;
  await until(() => !headers().includes("Lane") && drawnRows().length === 3, "the lane's channels never drew");
  expect(drawnRows().map((row) => lines(cells(row)[1])[0])).toEqual(["REEFER_GATE_IN", "REEFER_CRANE_OUT", "REEFER_PLUG_OUT"]);
});

test("each row offers only the writes its state allows, and Stop asks in the fixture's sentence", async () => {
  await channels();
  for (const row of drawnRows()) {
    expect(words(row), lines(cells(row)[1])[0]).toEqual(state(row) === "Stopped" ? ["Start"] : ["Stop", "Reset"]);
  }
  expect(state(rowOf("REEFER_PLUG_OUT"))).toBe("Stopped");
  press(buttons(rowOf("FEEDER_LASH_OUT"))[0]!);
  expect(text(dialog())).toContain("Stop FEEDER_LASH_OUT? Nothing goes through it until it is started again: a transfer that reaches Unlash or Lash waits for it.");
  expect(writes, "nothing goes before the reader confirms").toEqual([]);
});

test("Start asks nothing, echoes on its row, and lands as the channel's new state", async () => {
  await channels();
  press(buttons(rowOf("REEFER_PLUG_OUT"))[0]!);
  await advanceWatch(0);
  expect(dialog(), "Start asks nothing").toBeNull();
  expect(writes).toEqual([{ SourceAction: { entity: "a-yard:channel-REEFER_PLUG_OUT", id: "start_channel", fields: {} } }]);
  expect(text(actions(rowOf("REEFER_PLUG_OUT")))).toBe("Start queued");
  await advanceWatch(700);
  expect(text(actions(rowOf("REEFER_PLUG_OUT")))).toBe("Start sent");
  await advanceWatch(2_100);
  await until(() => state(rowOf("REEFER_PLUG_OUT")) === "Running", "the channel never showed running");
  expect(words(rowOf("REEFER_PLUG_OUT"))).toEqual(["Stop", "Reset"]);
});

test("with Ask before every write on, Start and Reset ask in the shell's sentence", async () => {
  await channels(CHANNELS, (h) => {
    h["set_page_asks_first"]!({ id: "a-yard", on: true });
    return h;
  });
  press(buttons(rowOf("REEFER_PLUG_OUT"))[0]!);
  expect(text(dialog())).toContain("Start on REEFER_PLUG_OUT goes to Harbour yard.");
  press(dialogButton("Cancel"));
  await until(() => dialog() === null, "the dialog never closed");
  press(buttons(rowOf("FEEDER_LASH_OUT"))[1]!);
  expect(text(dialog())).toContain("Reset on FEEDER_LASH_OUT goes to Harbour yard.");
  expect(writes).toEqual([]);
});
