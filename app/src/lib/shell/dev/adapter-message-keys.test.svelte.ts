/**
 * The shell's keys on a transfer's messages over the fake (spec #2838, #2846; ADR-0066: an adapter declares no keys).
 * `[` and `]` move the *file list*'s pick to the message before and after and write it to the address. `J` and `K`,
 * from a transfer opened from the yard, keep the tab, and where the next transfer's view draws a file list the shell
 * picks the message with the path picked before, from that answer alone: the address names no pick until the reader
 * moves it.
 */
import { flushSync } from "svelte";
import { expect, test } from "vitest";

import type { SourceView, ViewBlock } from "../../ipc/entity";
import { goLaunched } from "../../tf/opener";
import { drawnRows, key, keyOn, lines, cells, openPage, press, shown, text, until, usePageHarness, YARD, type Handlers } from "./page-harness";

usePageHarness();

/** The yard's failed *Restow* transfer, as the Messages tests use it: its five messages, then a failed one's three more (#2843). */
const TRANSFER = "rail-89806311";
const AT = `${YARD}/transfer/${TRANSFER}`;
const MESSAGES = `${AT}?tab=messages`;
/** Its address with message `n` (from 1) picked. */
const picking = (n: number, transfer = TRANSFER) => `${YARD}/transfer/${transfer}?message=${transfer}-m${n}&tab=messages`;

/** The list's rows by name, the picked one marked `*`. */
const files = () =>
  [...(shown()?.querySelectorAll(".tf-filelist-file") ?? [])].map((row) => `${text(row.querySelector(".tf-filelist-name :is(b, .tf-filelist-chip)"))}${row.getAttribute("aria-current") === "true" ? " *" : ""}`);
const picked = () => files().find((row) => row.endsWith(" *"))?.slice(0, -2) ?? null;
const viewer = () => shown()?.querySelector<HTMLElement>(".tf-loose") ?? null;
/** The crumbs of the page drawn, the transfer's key last of them. */
const crumbs = () => text(shown()?.querySelector(".tf-crumbs"));
/** The viewer's header: the picked file's path. */
const viewed = () => text(viewer()?.querySelector("header .tf-p"));

test("] and [ move the pick to the next and the previous message and write it to the address, and stop at the ends", async () => {
  await openPage(MESSAGES);
  await until(() => files().length === 8 && viewer() !== null, "the messages never drew");
  expect(picked()).toBe("statusIn");

  key("[");
  expect(location.hash, "nothing before the first").toBe(MESSAGES);
  key("]");
  expect(location.hash).toBe(picking(2));
  await until(() => picked() === "ordersOut" && viewed() === "Restow/ordersOut", "] never moved the pick");
  key("]");
  key("]");
  key("]");
  expect(location.hash).toBe(picking(5));
  // The fifth is statusIn written again (#2848); the failed transfer's three more follow it (#2843).
  await until(() => files()[4] === "statusIn *", "] never reached the fifth");
  key("]");
  key("]");
  key("]");
  const last = `${AT}?message=${TRANSFER}-gone&tab=messages`;
  expect(location.hash).toBe(last);
  await until(() => picked() === "ackIn", "] never reached the last");
  key("]");
  expect(location.hash, "nothing after the last").toBe(last);
  location.hash = picking(5);
  await until(() => files()[4] === "statusIn *", "the fifth was never picked again");
  key("[");
  expect(location.hash).toBe(picking(4));
  await until(() => picked() === "desadvOut" && viewed() === "Restow/desadvOut", "[ never moved the pick back");
});

/**
 * `handlers` with every transfer's messages under one flow, `Flow/<name>`, so their paths match from one transfer to
 * the next, and then the paths `edits` holds for a transfer, read as each answer is made.
 */
function oneFlow(edits: ReadonlyMap<string, (paths: string[]) => string[]> = new Map()): (handlers: Handlers) => Handlers {
  return (handlers) => {
    const view = handlers["page_view"]!;
    return {
      ...handlers,
      page_view: (args) => {
        const answer = view(args) as SourceView | null;
        const path = (args["address"] as { path: string }).path;
        if (answer === null || !path.startsWith("transfer/")) return answer;
        const grown = structuredClone(answer);
        const lists = grown.sections.flatMap((section) => section.blocks).filter((block): block is Extract<ViewBlock, { type: "file_list" }> => block.type === "file_list");
        for (const list of lists) {
          const paths = list.files.map((entry) => `Flow/${entry.file.path.slice(entry.file.path.lastIndexOf("/") + 1)}`);
          const edited = edits.get(path.slice("transfer/".length))?.(paths) ?? paths;
          list.files.forEach((entry, at) => (entry.file.path = edited[at]!));
        }
        return grown;
      },
    };
  };
}

/** The yard's rows by key, in the order drawn. */
const rowKeys = () => drawnRows().map((row) => lines(cells(row)[1])[0]!);

/**
 * Opens the yard with `change`, opens {@link TRANSFER}'s row, its *Messages* tab and its message `n`, each by a press as
 * the reader would; answers the keys of the two transfers after it in the yard.
 */
async function onMessage(n: number, change: (handlers: Handlers) => Handlers): Promise<[string, string]> {
  await openPage(YARD, change);
  await until(() => rowKeys().includes(TRANSFER), "the yard never drew the transfer");
  const keys = rowKeys();
  const at = keys.indexOf(TRANSFER);
  press(drawnRows()[at]!);
  // The page head's tab, not a yard row's link to it (#2869), which the yard still draws the moment the address moves.
  const tab = () => shown()?.querySelector<HTMLAnchorElement>('a[href$="tab=messages"]:not(.tf-vt-links a)') ?? null;
  await until(() => location.hash === AT && tab() !== null, "the transfer never opened");
  press(tab()!);
  await until(() => files().length === 8 && viewer() !== null, "the messages never drew");
  press(shown()!.querySelectorAll(".tf-filelist-file")[n - 1]!);
  await until(() => location.hash === picking(n) && files()[n - 1]!.endsWith(" *") && viewed().endsWith(`/${picked()}`), "the message never opened");
  return [keys[at + 1]!, keys[at + 2]!];
}

test("J from a transfer with ordersOut picked lands on the next transfer's Messages tab with its ordersOut, the address picking nothing", async () => {
  const [next] = await onMessage(2, oneFlow());
  expect(viewed()).toBe("Flow/ordersOut");
  key("j");
  expect(location.hash).toBe(`${YARD}/transfer/${next}?tab=messages`);
  await until(() => crumbs().includes(`›${next}`) && viewer() !== null && viewed() === "Flow/ordersOut", "the next transfer's ordersOut was never shown");
  expect(files()).toEqual(["statusIn", "ordersOut *", "invoiceOut", "desadvOut", "statusIn"]);
  expect(location.hash, "the pick is not written").toBe(`${YARD}/transfer/${next}?tab=messages`);
  // `]` moves on from the message shown, and writes it.
  key("]");
  expect(location.hash).toBe(picking(3, next));
  await until(() => picked() === "invoiceOut", "] never moved the pick");
  // `K` goes back on the same tab and carries the message shown now.
  key("k");
  expect(location.hash).toBe(MESSAGES);
  await until(() => crumbs().includes(`›${TRANSFER}`) && viewer() !== null && viewed() === "Flow/invoiceOut", "K never carried invoiceOut back");
});

/** The keys the list says under its files (#2892). */
const said = () => [...(shown()?.querySelectorAll(".tf-filelist-keys span") ?? [])].map(text);

test("opened by its address the list says [ and ], and not J and K, which do nothing there (#2892)", async () => {
  await openPage(MESSAGES);
  await until(() => files().length === 8 && viewer() !== null, "the messages never drew");
  expect(said()).toEqual(["[] file"]);
});

test("a list of one file says neither [ nor ], which have no file to go to (#2892)", async () => {
  await openPage(MESSAGES, (handlers) => {
    const view = handlers["page_view"]!;
    return {
      ...handlers,
      page_view: (args) => {
        const one = structuredClone(view(args)) as SourceView | null;
        for (const block of one?.sections.flatMap((section) => section.blocks) ?? []) if (block.type === "file_list") block.files = block.files.slice(0, 1);
        return one;
      },
    };
  });
  await until(() => files().length === 1 && viewer() !== null, "the one message never drew");
  expect(shown()!.querySelector(".tf-filelist-keys")).toBeNull();
});

test("opened from a table the list says J and K too, from the press of J to the page it lands on (#2892)", async () => {
  const [next] = await onMessage(2, oneFlow());
  expect(said()).toEqual(["[] file", "JK row"]);
  const line = shown()!.querySelector(".tf-filelist-keys span:last-child")!;
  key("j");
  flushSync();
  expect(line.isConnected, "J's press took the line away").toBe(true);
  await until(() => crumbs().includes(`›${next}`) && viewer() !== null, "J never landed");
  expect(said()).toEqual(["[] file", "JK row"]);
});

test("the launcher to the transfer the walk stands at is another way in: J does nothing there", async () => {
  await onMessage(2, oneFlow());
  goLaunched(MESSAGES);
  await until(() => location.hash === MESSAGES && picked() === "statusIn", "the launcher never opened the tab");
  key("j");
  expect(location.hash, "no walk from the launcher's address").toBe(MESSAGES);
});

test("J lands on the later of two messages with the path picked, and on the first message where none has it", async () => {
  const edits = new Map<string, (paths: string[]) => string[]>();
  const [next, after] = await onMessage(2, oneFlow(edits));
  // The next transfer wrote ordersOut twice, the one after it never.
  edits.set(next, (paths) => paths.map((path, at) => (at === 3 ? "Flow/ordersOut" : path)));
  edits.set(after, (paths) => paths.map((path) => path.replace("ordersOut", "ordersIn")));
  key("j");
  await until(() => crumbs().includes(`›${next}`) && viewer() !== null && files()[3] === "ordersOut *", "the later ordersOut was never picked");
  expect(files().filter((row) => row.endsWith("*"))).toHaveLength(1);
  key("j");
  expect(location.hash).toBe(`${YARD}/transfer/${after}?tab=messages`);
  await until(() => crumbs().includes(`›${after}`) && viewer() !== null && files()[1] === "ordersIn", "the transfer after it never drew");
  expect(files()).toEqual(["statusIn *", "ordersIn", "invoiceOut", "desadvOut", "statusIn"]);
  expect(viewed()).toBe("Flow/statusIn");
});

/** `handlers` with every view of a transfer but {@link TRANSFER}'s held until `land` is called. */
function slow(held: (() => void)[]): (handlers: Handlers) => Handlers {
  return (handlers) => {
    const view = handlers["page_view"]!;
    return {
      ...handlers,
      page_view: async (args) => {
        const path = (args["address"] as { path: string }).path;
        if (path.startsWith("transfer/") && path !== `transfer/${TRANSFER}`) await new Promise<void>((land) => held.push(land));
        return view(args);
      },
    };
  };
}

test("J pressed again before the next transfer landed keeps the Messages tab and the message: two presses are two transfers on", async () => {
  const held: (() => void)[] = [];
  const [next, after] = await onMessage(2, (handlers) => slow(held)(oneFlow()(handlers)));
  key("j");
  expect(location.hash).toBe(`${YARD}/transfer/${next}?tab=messages`);
  key("j");
  expect(location.hash).toBe(`${YARD}/transfer/${after}?tab=messages`);
  // And from a page that has landed on its address with nothing drawn yet.
  await until(() => held.length > 0 && viewer() === null, "the next transfer was drawn from nothing");
  key("k");
  key("j");
  expect(location.hash).toBe(`${YARD}/transfer/${after}?tab=messages`);
  await until(() => {
    for (const land of held.splice(0)) land();
    return crumbs().includes(`›${after}`) && viewer() !== null && viewed() === "Flow/ordersOut";
  }, "the message was lost on the way");
  expect(picked()).toBe("ordersOut");
});

test("J from another tab carries no message, not the one the last step came with", async () => {
  const [next, after] = await onMessage(2, oneFlow());
  key("j");
  await until(() => crumbs().includes(`›${next}`) && viewer() !== null && viewed() === "Flow/ordersOut", "the next transfer's ordersOut was never shown");
  location.hash = `${YARD}/transfer/${next}?tab=trace`;
  await until(() => viewer() === null && shown()?.querySelector(".tf-tabs [aria-current=page]")?.textContent?.trim() === "Trace", "the trace never drew");
  key("j");
  expect(location.hash).toBe(`${YARD}/transfer/${after}?tab=trace`);
  await until(() => crumbs().includes(`›${after}`), "the transfer after it never drew");
  location.hash = `${YARD}/transfer/${after}?tab=messages`;
  await until(() => viewer() !== null && picked() !== null, "its messages never drew");
  expect(picked(), "the first message").toBe("statusIn");
});

test("J pressed at once on a transfer a yard row's Messages link opened steps on with the tab", async () => {
  const held: (() => void)[] = [];
  await openPage(YARD, (handlers) => {
    const view = handlers["page_view"]!;
    return {
      ...handlers,
      page_view: async (args) => {
        if ((args["address"] as { path: string }).path.startsWith("transfer/")) await new Promise<void>((land) => held.push(land));
        return view(args);
      },
    };
  });
  await until(() => rowKeys().includes(TRANSFER), "the yard never drew the transfer");
  const keys = rowKeys();
  press(drawnRows()[keys.indexOf(TRANSFER)]!.querySelector(".tf-vt-links a")!);
  await until(() => location.hash === MESSAGES && drawnRows().length === 0 && held.length > 0, "the link never opened the tab");
  key("j");
  expect(location.hash).toBe(`${YARD}/transfer/${keys[keys.indexOf(TRANSFER) + 1]!}?tab=messages`);
});

test("[ and ] do nothing where no file list is drawn, nor in a text field", async () => {
  const unmoved = (name: string) => {
    const event = new KeyboardEvent("keydown", { key: name, bubbles: true, cancelable: true });
    window.dispatchEvent(event);
    return !event.defaultPrevented;
  };
  await openPage(`${AT}?tab=trace`);
  await until(() => crumbs().includes(`›${TRANSFER}`) && shown()?.querySelector(".tf-tl-chip") != null, "the transfer's Trace never drew");
  expect(unmoved("]") && unmoved("["), "the keys are left to others").toBe(true);
  expect(location.hash).toBe(`${AT}?tab=trace`);
  // *Overview*, the way in (#2972), lists no messages, so the keys pass it by too.
  location.hash = AT;
  await until(() => shown()?.querySelector(".tf-bpanel") != null, "the transfer's Overview never drew");
  expect(files()).toEqual([]);
  expect(unmoved("]"), "the key is left to others").toBe(true);
  expect(location.hash).toBe(AT);

  location.hash = MESSAGES;
  await until(() => files().length === 8 && viewer() !== null, "the messages never drew");
  const field = document.createElement("input");
  shown()!.append(field);
  keyOn(field, "]");
  expect(location.hash, "a field types its brackets").toBe(MESSAGES);
  field.remove();
  key("]");
  expect(location.hash).toBe(picking(2));
});
