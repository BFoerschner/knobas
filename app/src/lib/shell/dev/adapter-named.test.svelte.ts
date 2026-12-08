/**
 * An action that names its items on the adapter page over the fake (spec #2784, #2801): the yard's head scoped to a
 * lane offers *Retry all N…* over that lane's failed transfers. Pressed, it behaves as a bulk of those items: one ask
 * with the count, then the action's own sentence; confirmed, one write for each item in one command, each echoed on its
 * row where the table draws it. The items are the ones the view named at the press, so one that fails afterwards is not
 * written to. It needs no picking.
 */
import { expect, test } from "vitest";

import type { SourceView, ViewAction } from "../../ipc/entity";
import { actions, advanceWatch, bulks, dialog, dialogButton, fakeClock, head, openPage, picked, press, rowOf, text, until, usePageHarness, writes, YARD, type Handlers } from "./page-harness";

usePageHarness();

/** The fake yard's one failed transfer at noon, of the rail lane, and a done one of the same lane. */
const FAILED = "rail-89806311";
const DONE = "rail-89806302";
const RAIL = `${YARD}?scope=rail`;
const retry = (key: string) => ({ SourceAction: { entity: `a-yard:${key}`, id: "retry_transfer", fields: {} } });

async function rail(change?: (handlers: Handlers) => Handlers) {
  fakeClock();
  await openPage(RAIL, change);
  await until(() => rowOf(FAILED) !== undefined, "the rail lane's table never drew its failed transfer");
}

/** The head's button whose words start with `words`, or `undefined`. */
const headButton = (words: string) => [...(head()?.querySelectorAll<HTMLButtonElement>("button") ?? [])].find((b) => text(b).startsWith(words));
/** The open dialog's title, and its paragraphs: what it says. */
const dialogTitle = () => text(dialog()?.querySelector("h2, [role=heading], .tf-dtitle") ?? null);
const dialogLines = () => [...(dialog()?.querySelectorAll("p") ?? [])].map(text);

test("the lane's head offers Retry all N… over its failed transfers; pressed, it asks once with the count, then the action's own sentence", async () => {
  await rail();
  expect(text(headButton("Retry all")!), "drawn without its ellipsis, as every head button").toBe("Retry all 1");
  press(headButton("Retry all")!);
  expect(dialogTitle()).toBe("Retry all 1");
  expect(dialogLines()).toEqual(["Retry all 1 goes to Harbour yard as one write to the item it names.", "Each runs the step it failed at again with what it had."]);
  expect(writes, "nothing queued before the reader confirms").toEqual([]);
  expect(bulks).toEqual([]);
  expect(picked(), "it needs no picking").toEqual([]);
});

test("the yard as a whole offers no Retry all", async () => {
  fakeClock();
  await openPage(YARD);
  await until(() => rowOf(FAILED) !== undefined, "the yard never drew");
  expect(headButton("Retry all")).toBeUndefined();
});

test("confirmed, it queues one write for each item it names in one command, and the item's row echoes its own", async () => {
  await rail();
  press(headButton("Retry all")!);
  press(dialogButton("Retry all 1"));
  await advanceWatch(0);
  expect(bulks, "one command, one write for each named item").toEqual([[retry(FAILED)]]);
  expect(writes, "and no other write").toEqual([retry(FAILED)]);
  expect(dialog()).toBeNull();
  expect(text(actions(rowOf(FAILED)!)), "the item's row echoes its write").toBe("Retry all 1 queued");
  expect(text(actions(rowOf(DONE)!)), "a row it does not name stays as it was").toBe("");
  await advanceWatch(700);
  expect(text(actions(rowOf(FAILED)!))).toBe("Retry all 1 sent");
});

test("the items are fixed at the press: a transfer that fails after it is not written to", async () => {
  let later = false;
  const growing = (handlers: Handlers): Handlers => {
    const orig = handlers["page_view"]!;
    return {
      ...handlers,
      page_view: async (args) => {
        const view = (await orig(args)) as SourceView | null;
        const block = view?.sections[0]?.blocks[0];
        if (!later || block?.type !== "page_head") return view;
        // Another transfer of the lane failed since the press: the head now names it too.
        block.actions = block.actions.map((one: ViewAction) => (one.items === undefined ? one : { ...one, label: "Retry all 2…", items: [...one.items, `a-yard:${DONE}`] }));
        return view;
      },
    };
  };
  await rail(growing);
  press(headButton("Retry all")!);
  later = true;
  await advanceWatch(5_000);
  await until(() => text(headButton("Retry all") ?? null) === "Retry all 2", "the head never named the transfer that failed later");
  expect(dialogLines()[0], "the ask keeps the count of the press").toBe("Retry all 1 goes to Harbour yard as one write to the item it names.");
  press(dialogButton("Retry all 1"));
  await advanceWatch(0);
  expect(bulks, "only the item named at the press").toEqual([[retry(FAILED)]]);
});

test("naming two, it queues a write to each in the order named, and each row echoes its own", async () => {
  // The rail lane holds one failed transfer at noon: here its head names a second, the done one, after it.
  const two = (handlers: Handlers): Handlers => {
    const orig = handlers["page_view"]!;
    return {
      ...handlers,
      page_view: async (args) => {
        const view = (await orig(args)) as SourceView | null;
        const block = view?.sections[0]?.blocks[0];
        if (block?.type !== "page_head") return view;
        block.actions = block.actions.map((one: ViewAction) => (one.items === undefined ? one : { ...one, label: "Retry all 2…", items: [...one.items, `a-yard:${DONE}`] }));
        return view;
      },
    };
  };
  await rail(two);
  press(headButton("Retry all 2")!);
  expect(dialogTitle()).toBe("Retry all 2");
  expect(dialogLines()[0]).toBe("Retry all 2 goes to Harbour yard as one write for each of the 2 items it names.");
  press(dialogButton("Retry all 2"));
  await advanceWatch(0);
  expect(bulks, "one command, a write to each item in the order named").toEqual([[retry(FAILED), retry(DONE)]]);
  expect(text(actions(rowOf(FAILED)!))).toBe("Retry all 2 queued");
  expect(text(actions(rowOf(DONE)!))).toBe("Retry all 2 queued");
});
