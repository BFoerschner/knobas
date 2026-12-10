/**
 * A transfer's *Messages* tab over the fake (spec #2838, #2842): a *file list* block of its five messages, in the order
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

test("Messages lists the five messages in order with their steps and sizes, and the first is picked and shown", async () => {
  const asked: string[] = [];
  await openPage(MESSAGES, countingBytes(asked));
  await until(() => files().length === 5, "the messages never drew");
  expect(files()).toEqual([
    "statusIn.json.gz Written by Unlash 213 B *",
    "ordersOut.edi Written by Lift 185 B",
    "invoiceOut Written by Lash 710 B",
    "desadvOut.idoc Written by Unlash 121 B",
    "statusIn.json.gz Written by Lift 210 B",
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
  await until(() => files().length === 5, "the messages never drew");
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
      // Each read of the transfer after the first finds a sixth message, every answer new objects as from the bridge.
      page_view: (args) => {
        const answer = view(args) as SourceView | null;
        if (answer === null || (args["address"] as { path: string }).path !== `transfer/${TRANSFER}` || n++ === 0) return answer;
        const grown = structuredClone(answer);
        const list = grown.sections.flatMap((section) => section.blocks).find((block): block is Extract<ViewBlock, { type: "file_list" }> => block.type === "file_list");
        list?.files.push({ file: { key: `${TRANSFER}-m6`, path: "Restow/ackIn.xml", content_type: "application/xml", size: 64, unchanging: true }, line: "Written by Lash" });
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
  await until(() => files().length === 6, "the watch never brought the sixth message");
  expect(files().at(-1)).toBe("ackIn.xml Written by Lash 64 B");
  const now = [...shown()!.querySelectorAll(".tf-flist-file")];
  expect(rows.filter((row, at) => row !== now[at]), "the drawn rows are the same nodes, not drawn anew").toEqual([]);
  await advanceWatch(2_000);
  expect(drawnAs()).toBe("json");
  expect([asked, piped], "a watch read asks the open viewer nothing").toEqual([[`${TRANSFER}-m1`], [`${TRANSFER}-m1`]]);
});

test("an address naming a key the list does not hold says so in the viewer's place", async () => {
  await openPage(picking("rail-1-m9"));
  await until(() => files().length === 5, "the messages never drew");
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

/** The viewer's header choice between the message and *Compare with before*, `null` where it offers none. */
const compare = () => [...(viewer()?.querySelectorAll<HTMLButtonElement>("header .tf-seg button") ?? [])].find((b) => text(b) === "Compare with before") ?? null;
const unwrap = () => press([...viewer()!.querySelectorAll("button")].find((b) => text(b) === "Unwrap with gunzip")!);

test("Compare with before shows only on a message written again, and runs gunzip on both to show the changed field", async () => {
  const piped: string[] = [];
  await openPage(picking(1), (handlers) => ({
    ...handlers,
    loose_piped: (args) => {
      piped.push(String(args["key"]));
      return handlers["loose_piped"]!(args);
    },
  }));
  await until(() => drawnAs() !== "reading", "the first message was never read");
  expect(compare(), "the first message follows none").toBeNull();

  location.hash = picking(5);
  await until(() => viewed() === "Restow/statusIn.json.gz" && offer() !== "" && compare() !== null, "the message written again never opened");
  unwrap();
  await until(() => drawnAs() === "json", "what gunzip gave was never drawn as JSON");
  expect(piped).toEqual([`${TRANSFER}-m5`]);
  press(compare()!);
  await until(() => viewer()!.querySelector(".tf-xsd-crow") !== null, "the comparison never drew");
  // The chain in the bar ran on the one before too, and the two JSON bodies compare by element.
  expect(piped).toEqual([`${TRANSFER}-m5`, `${TRANSFER}-m1`]);
  const rows = [...viewer()!.querySelectorAll(".tf-xsd-crow")].map((row) => `${text(row.querySelector(".tf-xsd-cmark"))} ${text(row.querySelector(".tf-xsd-cname"))}`);
  expect(rows).toEqual(["Changed .shipment.status"]);
  press(viewer()!.querySelector<HTMLButtonElement>(".tf-xsd-cbtn")!);
  expect(text(viewer()!.querySelector(".tf-xsd-cfacts"))).toContain('"delivered" → "returned"');
  // By line, the one line that differs.
  press([...viewer()!.querySelectorAll<HTMLButtonElement>(".tf-lcmp .tf-seg button")].find((b) => text(b) === "Lines")!);
  await until(() => viewer()!.querySelector(".tf-lcmp .tf-add-n") !== null, "the lines never drew");
  expect([text(viewer()!.querySelector(".tf-lcmp .tf-add-n")), text(viewer()!.querySelector(".tf-lcmp .tf-del-n"))]).toEqual(["+1", "−1"]);
  expect(viewer()!.querySelector(".tf-xsd-crow")).toBeNull();
});

test("a side whose chain fails is named with its reason in place of the diff", async () => {
  await openPage(picking(5), (handlers) => ({
    ...handlers,
    loose_piped: (args) =>
      args["key"] === `${TRANSFER}-m1`
        ? { outcome: "failed", failure: { index: 0, name: "gunzip", why: "error", error: "invalid gzip header", input: { size: 213, head: "", binary: true } } }
        : handlers["loose_piped"]!(args),
  }));
  await until(() => offer() !== "" && compare() !== null, "the message written again never opened");
  unwrap();
  await until(() => drawnAs() === "json", "what gunzip gave was never drawn as JSON");
  press(compare()!);
  await until(() => viewer()!.querySelector(".tf-lcmp [role=alert]") !== null, "the failed side was never named");
  expect(text(viewer()!.querySelector(".tf-lcmp [role=alert]"))).toBe(
    "Could not compare the two versions. The version before: its pipeline failed at step 1, gunzip: invalid gzip header.",
  );
  expect(viewer()!.querySelector(".tf-xsd-crow")).toBeNull();
});

test("a version whose read is refused is named in the comparison's place, beside the one before", async () => {
  await openPage(picking(5), (handlers) => ({
    ...handlers,
    loose_bytes: (args) => {
      if (args["key"] === `${TRANSFER}-m5`) throw { code: "invalid", message: "the server no longer has it", source_id: null };
      return handlers["loose_bytes"]!(args);
    },
  }));
  await until(() => drawnAs() === "refused" && compare() !== null, "the refused read was never said");
  press(compare()!);
  await until(() => viewer()!.querySelector(".tf-lcmp [role=alert]") !== null, "the comparison never named its sides");
  expect(text(viewer()!.querySelector(".tf-lcmp [role=alert]"))).toBe(
    "Could not compare the two versions. The version before: it is binary, with no text to compare: put a step that decodes it on the pipeline. This version: it could not be read: the server no longer has it.",
  );
});
