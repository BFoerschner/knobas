/**
 * A transfer's *Messages* tab over the fake (spec #2838, #2842): a *file list* block of its four messages, in the order
 * written, each with the step that wrote it and its size, and beside the picked one the Code page's viewer on it. The
 * pick is in the address; with none the first is picked. The fake runs no real pipeline, so these check the viewer is
 * wired up (what opens it, the offer, the bar), not what a chain decodes: the app's tests run the real one.
 */
import { expect, test } from "vitest";

import type { SourceView, ViewBlock } from "../../ipc/entity";
import { advanceWatch, fakeClock, key, openPage, press, shown, text, until, usePageHarness, YARD, type Handlers } from "./page-harness";

usePageHarness();

/** The yard's failed *Restow* transfer, as the timeline's tests use it. */
const TRANSFER = "rail-89806311";
const AT = `${YARD}/transfer/${TRANSFER}`;
const MESSAGES = `${AT}?tab=messages`;
/** Its address with message `n` (from 1) picked. */
const picking = (n: number | string) => `${AT}?message=${typeof n === "number" ? `${TRANSFER}-m${n}` : n}&tab=messages`;

/** The list's rows: name, line and size, the picked one marked `*`. */
const files = () =>
  [...(shown()?.querySelectorAll(".tf-flist-file") ?? [])].map((row) => {
    const parts = [...row.querySelectorAll(".tf-flist-name > *, .tf-flist-size")].map(text);
    return `${parts.join(" ")}${row.getAttribute("aria-current") === "true" ? " *" : ""}`;
  });
const viewer = () => shown()?.querySelector<HTMLElement>(".tf-loose") ?? null;
/** The viewer's header: the file's path. */
const viewed = () => text(viewer()?.querySelector("header .tf-p"));
/** What draws the viewer's file: a renderer's id, or how its read stands. */
const drawnAs = () => viewer()?.dataset["shows"] ?? null;
const offer = () => text(viewer()?.querySelector(".tf-suggest b"));

/** `handlers` with every byte read counted, by key. */
function countingBytes(asked: string[]): (handlers: Handlers) => Handlers {
  return (handlers) => ({
    ...handlers,
    loose_bytes: (args) => {
      asked.push(String(args["key"]));
      return handlers["loose_bytes"]!(args);
    },
  });
}

test("Messages lists the four messages in order with their steps and sizes, and the first is picked and shown", async () => {
  const asked: string[] = [];
  await openPage(MESSAGES, countingBytes(asked));
  await until(() => files().length === 4, "the messages never drew");
  expect(files()).toEqual([
    "statusIn.json.gz Written by Unlash 213 B *",
    "ordersOut.edi Written by Lift 185 B",
    "invoiceOut Written by Lash 710 B",
    "desadvOut.idoc Written by Unlash 121 B",
  ]);
  await until(() => drawnAs() !== "reading", "the first message was never read");
  expect(viewed()).toBe("Restow/statusIn.json.gz");
  // The first is picked without a word in the address, and only it was read.
  expect(location.hash).toBe(MESSAGES);
  expect(asked).toEqual([`${TRANSFER}-m1`]);
  // 213 bytes of gzip: the offer, and nothing applied until it is pressed.
  expect(offer()).toBe("These bytes look gzip-compressed.");
});

test("a pick in the address opens that message, and the XML one opens in the XML view by its content type", async () => {
  await openPage(picking(3));
  await until(() => drawnAs() === "xml", "the invoice never opened in the XML view");
  expect(viewed()).toBe("Restow/invoiceOut");
  expect(files().filter((row) => row.endsWith("*"))).toEqual(["invoiceOut Written by Lash 710 B *"]);
  // Nothing on a message opens a file: no link in what it draws.
  expect(viewer()!.querySelectorAll("a[href]")).toHaveLength(0);
});

test("a row is a link to its message's address, and pressed it opens that message", async () => {
  await openPage(MESSAGES);
  await until(() => files().length === 4, "the messages never drew");
  const row = shown()!.querySelectorAll<HTMLAnchorElement>(".tf-flist-file")[1]!;
  expect(row.getAttribute("href")).toBe(picking(2));
  press(row);
  await until(() => viewed() === "Restow/ordersOut.edi" && drawnAs() !== "reading", "the EDIFACT message never opened");
  // ISO 8859-1 with an `ü`: not UTF-8, offered as Windows-1252.
  expect(offer()).toBe("These bytes are not UTF-8.");
});

test("the gunzip offer pressed puts the step on the message's pipeline and draws what it gave", async () => {
  await openPage(MESSAGES);
  await until(() => offer() !== "", "the offer never came");
  press([...viewer()!.querySelectorAll("button")].find((b) => text(b) === "Unwrap with gunzip")!);
  await until(() => drawnAs() === "json", "what gunzip gave was never drawn as JSON");
  expect(offer()).toBe("");
  expect([...viewer()!.querySelectorAll(".tf-pipe .tf-pname")].map(text)).toEqual(["gunzip"]);
});

test("under the watch a new message joins at the end, the drawn rows stay, and the open message is read again by nothing", async () => {
  fakeClock();
  const asked: string[] = [];
  const piped: string[] = [];
  await openPage(MESSAGES, (handlers) => {
    const counted = countingBytes(asked)(handlers);
    const view = counted["page_view"]!;
    let n = 0;
    return {
      ...counted,
      loose_piped: (args) => {
        piped.push(String(args["key"]));
        return counted["loose_piped"]!(args);
      },
      // Each read of the transfer after the first finds a fifth message, every answer new objects as from the bridge.
      page_view: (args) => {
        const answer = view(args) as SourceView | null;
        if (answer === null || (args["address"] as { path: string }).path !== `transfer/${TRANSFER}` || n++ === 0) return answer;
        const grown = structuredClone(answer);
        const list = grown.sections.flatMap((section) => section.blocks).find((block): block is Extract<ViewBlock, { type: "file_list" }> => block.type === "file_list");
        list?.files.push({ file: { key: `${TRANSFER}-m5`, path: "Restow/ackIn.xml", content_type: "application/xml", size: 64, unchanging: true }, line: "Written by Lash" });
        return grown;
      },
    };
  });
  await until(() => offer() !== "", "the offer never came");
  press([...viewer()!.querySelectorAll("button")].find((b) => text(b) === "Unwrap with gunzip")!);
  await until(() => drawnAs() === "json", "what gunzip gave was never drawn as JSON");
  const rows = [...shown()!.querySelectorAll(".tf-flist-file")];
  expect([asked, piped]).toEqual([[`${TRANSFER}-m1`], [`${TRANSFER}-m1`]]);

  await advanceWatch(2_000);
  await until(() => files().length === 5, "the watch never brought the fifth message");
  expect(files().at(-1)).toBe("ackIn.xml Written by Lash 64 B");
  const now = [...shown()!.querySelectorAll(".tf-flist-file")];
  expect(rows.filter((row, at) => row !== now[at]), "the drawn rows are the same nodes, not drawn anew").toEqual([]);
  await advanceWatch(2_000);
  expect(drawnAs()).toBe("json");
  expect([asked, piped], "a watch read asks the open viewer nothing").toEqual([[`${TRANSFER}-m1`], [`${TRANSFER}-m1`]]);
});

test("an address naming a key the list does not hold says so in the viewer's place", async () => {
  await openPage(picking("rail-1-m9"));
  await until(() => files().length === 4, "the messages never drew");
  await until(() => text(shown()?.querySelector(".tf-flist-view")) !== "", "nothing was said");
  expect(text(shown()!.querySelector(".tf-flist-view"))).toBe("This list holds no file “rail-1-m9”.");
  expect(viewer()).toBeNull();
  expect(files().some((row) => row.endsWith("*"))).toBe(false);
});

test("Zen works on a message as on a file: Z draws the page in Zen mode while the viewer stands, and not elsewhere", async () => {
  const zen = () => document.querySelector("main.tf-main")?.classList.contains("tf-zen") ?? false;
  await openPage(AT);
  await until(() => shown()?.querySelector("h1") !== null, "the transfer never drew");
  key("z");
  expect(zen()).toBe(false);
  location.hash = MESSAGES;
  await until(() => viewer() !== null, "the viewer never drew");
  key("z");
  await until(zen, "Z never turned Zen mode on");
  expect(viewer()).not.toBeNull();
  location.hash = AT;
  await until(() => viewer() === null, "the viewer stayed");
  await until(() => !zen(), "Zen mode outlived the viewer");
});

test("Download saves what the chain gave, asked of the backend by the message's key, path and steps", async () => {
  const saved: unknown[] = [];
  await openPage(MESSAGES, (handlers) => ({
    ...handlers,
    loose_piped_save: (args) => {
      saved.push({ key: args["key"], path: args["path"], steps: args["steps"] });
      return handlers["loose_piped_save"]!(args);
    },
  }));
  await until(() => offer() !== "", "the offer never came");
  press([...viewer()!.querySelectorAll("button")].find((b) => text(b) === "Unwrap with gunzip")!);
  await until(() => drawnAs() === "json", "what gunzip gave was never drawn as JSON");
  press([...viewer()!.querySelectorAll("button")].find((b) => text(b) === "Download")!);
  await until(() => saved.length === 1 && text(document.querySelector(".tf-toasts")).includes("Saved"), "Download never saved");
  expect(saved).toEqual([{ key: `${TRANSFER}-m1`, path: "Restow/statusIn.json.gz", steps: [{ step: "gunzip" }] }]);
  expect(text(document.querySelector(".tf-toasts"))).toContain("Saved statusIn.json to Downloads");
});

test("Download on a chain that failed is off and says why", async () => {
  await openPage(picking(4));
  await until(() => drawnAs() !== "reading", "the IDoc message was never read");
  press([...viewer()!.querySelectorAll("button")].find((b) => text(b) === "Pipeline")!);
  press([...viewer()!.querySelectorAll("button")].find((b) => text(b) === "Add step…")!);
  press([...document.querySelectorAll<HTMLButtonElement>("[role=menuitem]")].find((b) => text(b).startsWith("gzip"))!);
  await until(() => viewer()?.querySelector(".tf-stepfail") !== null, "the failing step was never said");
  const download = [...viewer()!.querySelectorAll<HTMLButtonElement>("button")].find((b) => text(b) === "Download")!;
  expect(download.disabled).toBe(true);
  expect(download.title).toBe("Step 1, gunzip, failed: nothing to save");
});
