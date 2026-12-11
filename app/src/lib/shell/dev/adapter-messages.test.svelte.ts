/**
 * A transfer's *Messages* tab over the fake (spec #2838, #2842, #2843): a *file list* block of its five messages, and a
 * failed one's three more (too large, kept, gone), in the order written, each with the step that wrote it and its size, and beside the picked one the Code page's viewer on it. The
 * pick is in the address; with none the first is picked. The fake runs no real pipeline, so these check the viewer is
 * wired up (what opens it, the offer, the bar), not what a chain decodes: the app's tests run the real one.
 */
import { expect, test } from "vitest";

import type { LooseFile, SourceView, ViewBlock } from "../../ipc/entity";
import { frameLoose, unframeLoose } from "../../ipc/sources";
import { sized } from "../../render/pipeline";
import { lengthenInvoices } from "./fake/views/messages";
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
  [...(shown()?.querySelectorAll(".tf-filelist-file") ?? [])].map((row) => {
    const parts = [...row.querySelectorAll(".tf-filelist-name > *, .tf-filelist-size")].map(text);
    return `${parts.join(" ")}${row.getAttribute("aria-current") === "true" ? " *" : ""}`;
  });
const viewer = () => shown()?.querySelector<HTMLElement>(".tf-loose") ?? null;
/** The viewer's header: the file's path. */
const viewed = () => text(viewer()?.querySelector("header .tf-p"));
/** What draws the viewer's file: a renderer's id, or how its read stands. */
const drawnAs = () => viewer()?.dataset["shows"] ?? null;
const offer = () => text(viewer()?.querySelector(".tf-suggest b"));

/** The line the viewer draws in a file's place, or above a kept one. */
const why = () => text(viewer()?.querySelector(".tf-loose-why, .tf-loose-kept"));

/** `handlers` with every byte read counted, by key. */
function countingBytes(asked: string[]): (handlers: Handlers) => Handlers {
  return (handlers) => ({
    ...handlers,
    loose_bytes: (args) => {
      asked.push((args["file"] as { key: string }).key);
      return handlers["loose_bytes"]!(args);
    },
  });
}

test("Messages lists the five messages in order with their steps and sizes, the second statusIn marked written again, and the first is picked and shown", async () => {
  const asked: string[] = [];
  await openPage(MESSAGES, countingBytes(asked));
  await until(() => files().length === 8, "the messages never drew");
  expect(files()).toEqual([
    "statusIn Written by Unlash 213 B *",
    "ordersOut Written by Lift 185 B",
    // Its size and its content type are known only once it was read (#2891).
    "invoiceOut Written by Lash",
    "desadvOut Written by Unlash 121 B",
    // It follows the first (#2848): the list says so, from `follows` alone (story 5, #2869).
    "statusIn Written by Lift · written again 210 B",
    // The failed transfer's three more (#2843): the last has no size its view knows.
    "manifestOut Written by Lash 3.0 MB",
    "statusOut Written by Lash 117 B",
    "ackIn Written by Lash",
  ]);
  await until(() => drawnAs() !== "reading", "the first message was never read");
  expect(viewed()).toBe("Restow/statusIn");
  // The first is picked without a word in the address, and only it was read.
  expect(location.hash).toBe(MESSAGES);
  expect(asked).toEqual([`${TRANSFER}-m1`]);
  // 213 bytes of gzip: the offer, and nothing applied until it is pressed.
  expect(offer()).toBe("These bytes look gzip-compressed.");
});

test("a pick in the address opens that message, and the XML one, whose type nobody knows yet, opens in the XML view by its text", async () => {
  await openPage(picking(3));
  await until(() => drawnAs() === "xml", "the invoice never opened in the XML view");
  expect(viewed()).toBe("Restow/invoiceOut");
  expect(files().filter((row) => row.endsWith("*"))).toEqual(["invoiceOut Written by Lash *"]);
  // Nothing on a message opens a file: no link in what it draws.
  expect(viewer()!.querySelectorAll("a[href]")).toHaveLength(0);
});

test("a row is a link to its message's address, and pressed it opens that message", async () => {
  await openPage(MESSAGES);
  await until(() => files().length === 8, "the messages never drew");
  const row = shown()!.querySelectorAll<HTMLAnchorElement>(".tf-filelist-file")[1]!;
  expect(row.getAttribute("href")).toBe(picking(2));
  press(row);
  await until(() => viewed() === "Restow/ordersOut" && drawnAs() !== "reading", "the EDIFACT message never opened");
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
        piped.push((args["file"] as { key: string }).key);
        return counted["loose_piped"]!(args);
      },
      // Each read of the transfer after the first finds a sixth message, every answer new objects as from the bridge.
      page_view: (args) => {
        const answer = view(args) as SourceView | null;
        if (answer === null || (args["address"] as { path: string }).path !== `transfer/${TRANSFER}` || n++ === 0) return answer;
        const grown = structuredClone(answer);
        const list = grown.sections.flatMap((section) => section.blocks).find((block): block is Extract<ViewBlock, { type: "file_list" }> => block.type === "file_list");
        list?.files.push({ file: { key: `${TRANSFER}-m6`, path: "Restow/receiptIn", content_type: "application/xml", size: 64, unchanging: true }, line: "Written by Lash" });
        return grown;
      },
    };
  });
  await until(() => offer() !== "", "the offer never came");
  press([...viewer()!.querySelectorAll("button")].find((b) => text(b) === "Unwrap with gunzip")!);
  await until(() => drawnAs() === "json", "what gunzip gave was never drawn as JSON");
  const rows = [...shown()!.querySelectorAll(".tf-filelist-file")];
  expect([asked, piped]).toEqual([[`${TRANSFER}-m1`], [`${TRANSFER}-m1`]]);

  await advanceWatch(2_000);
  await until(() => files().length === 9, "the watch never brought another message");
  expect(files().at(-1)).toBe("receiptIn Written by Lash 64 B");
  const now = [...shown()!.querySelectorAll(".tf-filelist-file")];
  expect(rows.filter((row, at) => row !== now[at]), "the drawn rows are the same nodes, not drawn anew").toEqual([]);
  await advanceWatch(2_000);
  expect(drawnAs()).toBe("json");
  expect([asked, piped], "a watch read asks the open viewer nothing").toEqual([[`${TRANSFER}-m1`], [`${TRANSFER}-m1`]]);
});

test("leaving the tab reads the open message again for nothing (#2866)", async () => {
  const asked: string[] = [];
  // The IDoc, which may change: the backend would ask the source for it anew.
  await openPage(picking(4), countingBytes(asked));
  await until(() => drawnAs() !== null && drawnAs() !== "reading", "the message never opened");
  press(shown()!.querySelector('nav a[href$="tab=trace"]')!);
  await until(() => viewer() === null, "the tab never closed");
  expect(asked).toEqual([`${TRANSFER}-m4`]);
});

test("leaving the tab reads neither version of a comparison again (#2866)", async () => {
  const asked: string[] = [];
  await openPage(picking(5), countingBytes(asked));
  await until(() => compare() !== null, "the message never opened");
  press(compare()!);
  await until(() => asked.length === 2, "the one before was never read");
  press(shown()!.querySelector('nav a[href$="tab=trace"]')!);
  await until(() => viewer() === null, "the tab never closed");
  expect(asked).toEqual([`${TRANSFER}-m5`, `${TRANSFER}-m1`]);
});

test("an address naming a key the list does not hold says so in the viewer's place", async () => {
  await openPage(picking("rail-1-m9"));
  await until(() => files().length === 8, "the messages never drew");
  await until(() => text(shown()?.querySelector(".tf-filelist-view")) !== "", "nothing was said");
  expect(text(shown()!.querySelector(".tf-filelist-view"))).toBe("This list holds no file “rail-1-m9”.");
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

test("a message too large says its size and whose limit, one gone says so, and one kept draws under when it was kept", async () => {
  await openPage(picking(`${TRANSFER}-big`));
  await until(() => why() !== "", "the large message said nothing");
  expect(why()).toBe("Not read: manifestOut is 3.0 MB, more than the source hands over (its own limit or its server's).");
  expect(drawnAs()).toBe("large");
  expect(text(viewer()!.querySelector("header .tf-fmeta"))).toBe("3.0 MB · application/xml");

  location.hash = picking(`${TRANSFER}-gone`);
  await until(() => viewed() === "Restow/ackIn" && drawnAs() === "gone", "the gone message never said so");
  expect(why()).toBe("ackIn is no longer on the server, and nothing kept it.");

  location.hash = picking(`${TRANSFER}-kept`);
  await until(() => drawnAs() === "xml", "the kept message was never drawn as XML");
  expect(why()).toMatch(/^The server no longer has statusOut\. This is the copy the source kept \S.* \d{2}:\d{2}\.$/);
});

test("past knobas' own cap the viewer says so with the cap, and the Pipeline offers nothing to run", async () => {
  await openPage(picking(4), (handlers) => ({
    ...handlers,
    loose_bytes: () => frameLoose({ outcome: "too_large", size: 60 * 1024 * 1024, cap: 50 * 1024 * 1024 }),
  }));
  await until(() => why() !== "", "the large message said nothing");
  expect(why()).toBe("Not read: desadvOut is 60.0 MB, more than knobas reads of a loose file (50.0 MB).");
  expect([...viewer()!.querySelectorAll("button")].map(text)).not.toContain("Pipeline");
});

test("a read that failed says why and offers Read again, which reads it again", async () => {
  let failing = true;
  await openPage(MESSAGES, (handlers) => ({
    ...handlers,
    loose_bytes: (args) => {
      if (failing) throw { code: "unreachable", message: "the yard did not answer within 30 s", source_id: "a-yard" };
      return handlers["loose_bytes"]!(args);
    },
  }));
  await until(() => drawnAs() === "refused", "the failure was never drawn");
  expect(text(viewer()!.querySelector("[role=alert]"))).toBe("Could not read statusIn: the yard did not answer within 30 s Read again");
  failing = false;
  press([...viewer()!.querySelectorAll("button")].find((b) => text(b) === "Read again")!);
  await until(() => offer() !== "", "the message was never read again");
  expect(drawnAs()).not.toBe("refused");
});

test("Read again on a message a default's chain runs over runs the chain again too", async () => {
  const hex = { id: "hex-it", name: "Hex it", steps: [{ step: "hex_decode" }] };
  let failing = true;
  const refused = { code: "unreachable", message: "the yard did not answer within 30 s", source_id: "a-yard" };
  await openPage(picking(4), (handlers) => ({
    ...handlers,
    named_pipelines: () => [hex],
    renderer_defaults: () => [{ pattern: "*/desadvOut.*", renderer: "text", pipeline: "hex-it" }],
    loose_bytes: (args) => {
      if (failing) throw refused;
      return handlers["loose_bytes"]!(args);
    },
    loose_piped: (args) => {
      if (failing) throw refused;
      return handlers["loose_piped"]!(args);
    },
  }));
  await until(() => drawnAs() === "refused", "the failure was never drawn");
  failing = false;
  press([...viewer()!.querySelectorAll("button")].find((b) => text(b) === "Read again")!);
  await until(() => viewer()?.querySelector(".tf-stepfail") != null, "the chain never ran again");
  expect(viewer()!.querySelector(".tf-banner.tf-err")).toBeNull();
});

/** The viewer's header choice between the message and *Compare with before*, `null` where it offers none. */
const compare = () => [...(viewer()?.querySelectorAll<HTMLButtonElement>("header .tf-seg button") ?? [])].find((b) => text(b) === "Compare with before") ?? null;
const unwrap = () => press([...viewer()!.querySelectorAll("button")].find((b) => text(b) === "Unwrap with gunzip")!);

test("Compare with before shows only on a message written again, and runs gunzip on both to show the changed field", async () => {
  const piped: string[] = [];
  await openPage(picking(1), (handlers) => ({
    ...handlers,
    loose_piped: (args) => {
      piped.push(String((args["file"] as LooseFile).key));
      return handlers["loose_piped"]!(args);
    },
  }));
  await until(() => drawnAs() !== "reading", "the first message was never read");
  expect(compare(), "the first message follows none").toBeNull();

  location.hash = picking(5);
  await until(() => viewed() === "Restow/statusIn" && offer() !== "" && compare() !== null, "the message written again never opened");
  unwrap();
  await until(() => drawnAs() === "json", "what gunzip gave was never drawn as JSON");
  expect(piped).toEqual([`${TRANSFER}-m5`]);
  expect([...viewer()!.querySelectorAll<HTMLButtonElement>("header button")].find((b) => text(b) === "Download")!.title).toBe("Save what it shows to Downloads");
  press(compare()!);
  await until(() => viewer()!.querySelector(".tf-xsd-crow") !== null, "the comparison never drew");
  // The chain in the bar ran on the one before too, and the two JSON bodies compare by element.
  expect(piped).toEqual([`${TRANSFER}-m5`, `${TRANSFER}-m1`]);
  const rows = [...viewer()!.querySelectorAll(".tf-xsd-crow")].map((row) => `${text(row.querySelector(".tf-xsd-cmark"))} ${text(row.querySelector(".tf-xsd-cname"))}`);
  expect(rows).toEqual(["Changed .shipment.status"]);
  // *Download* saves this version's output, not the comparison drawn (#2869), and says so.
  const download = () => [...viewer()!.querySelectorAll<HTMLButtonElement>("header button")].find((b) => text(b) === "Download")!;
  expect(download().title).toBe("Save this version's output to Downloads");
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
      (args["file"] as LooseFile).key === `${TRANSFER}-m1`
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
      if ((args["file"] as LooseFile).key === `${TRANSFER}-m5`) throw { code: "invalid", message: "the server no longer has it", source_id: null };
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

test("Download saves what the chain gave, asked of the backend by the message's key, path and steps", async () => {
  const saved: unknown[] = [];
  await openPage(MESSAGES, (handlers) => ({
    ...handlers,
    loose_piped_save: (args) => {
      saved.push({ key: (args["file"] as LooseFile).key, path: (args["file"] as LooseFile).path, steps: args["steps"], version: args["version"] });
      return handlers["loose_piped_save"]!(args);
    },
  }));
  await until(() => offer() !== "", "the offer never came");
  press([...viewer()!.querySelectorAll("button")].find((b) => text(b) === "Unwrap with gunzip")!);
  await until(() => drawnAs() === "json", "what gunzip gave was never drawn as JSON");
  press([...viewer()!.querySelectorAll("button")].find((b) => text(b) === "Download")!);
  await until(() => saved.length === 1 && text(document.querySelector(".tf-toasts")).includes("Saved"), "Download never saved");
  expect(saved).toEqual([{ key: `${TRANSFER}-m1`, path: "Restow/statusIn", steps: [{ step: "gunzip" }], version: 1 }]);
  expect(text(document.querySelector(".tf-toasts"))).toContain("Saved statusIn to Downloads");
});

test("Download of the message written again asks for it as the second version, and it saves as statusIn-2", async () => {
  const saved: unknown[] = [];
  await openPage(picking(5), (handlers) => ({
    ...handlers,
    loose_piped_save: (args) => {
      saved.push({ key: (args["file"] as LooseFile).key, version: args["version"] });
      return handlers["loose_piped_save"]!(args);
    },
  }));
  await until(() => offer() !== "", "the offer never came");
  press([...viewer()!.querySelectorAll("button")].find((b) => text(b) === "Unwrap with gunzip")!);
  await until(() => drawnAs() === "json", "what gunzip gave was never drawn as JSON");
  press([...viewer()!.querySelectorAll("button")].find((b) => text(b) === "Download")!);
  await until(() => saved.length === 1 && text(document.querySelector(".tf-toasts")).includes("Saved"), "Download never saved");
  // Both versions share one path (#2891): the count tells the two files apart.
  expect(saved).toEqual([{ key: `${TRANSFER}-m5`, version: 2 }]);
  expect(text(document.querySelector(".tf-toasts"))).toContain("Saved statusIn-2 to Downloads");
});

test("Download counts a file among every file list of its view: the second list's statusIn saves as statusIn-2", async () => {
  const saved: unknown[] = [];
  await openPage(MESSAGES, (handlers) => ({
    ...handlers,
    page_view: (args) => {
      const answer = structuredClone(handlers["page_view"]!(args)) as SourceView;
      for (const section of answer.sections) {
        section.blocks = section.blocks.flatMap((block): ViewBlock[] =>
          block.type === "file_list" ? [{ ...block, files: block.files.slice(0, 4) }, { ...block, pick: "again", files: block.files.slice(4, 5) }] : [block],
        );
      }
      return answer;
    },
    loose_piped_save: (args) => {
      saved.push([(args["file"] as LooseFile).key, args["version"]]);
      return handlers["loose_piped_save"]!(args);
    },
  }));
  const viewers = () => [...(shown()?.querySelectorAll<HTMLElement>(".tf-loose") ?? [])];
  const button = (at: number) => [...(viewers()[at]?.querySelectorAll<HTMLButtonElement>("header button") ?? [])].find((b) => text(b) === "Download");
  await until(() => button(0)?.disabled === false && button(1)?.disabled === false, "the two lists never drew their files");
  press(button(1)!);
  press(button(0)!);
  await until(() => saved.length === 2, "Download never saved");
  expect(saved).toEqual([[`${TRANSFER}-m5`, 2], [`${TRANSFER}-m1`, 1]]);
});

test("Download of a message with no chain ends its name in the type its read told, once the list names it", async () => {
  fakeClock();
  await openPage(picking(3));
  await until(() => drawnAs() === "xml", "the invoice never opened in the XML view");
  const toast = () => text(document.querySelector(".tf-toasts"));
  const download = () => press([...viewer()!.querySelectorAll("header button")].find((b) => text(b) === "Download")!);
  download();
  await until(() => toast().includes("Saved invoiceOut to Downloads"), `nobody knows the type yet: ${toast()}`);
  await advanceWatch(2_000);
  await until(() => files()[2] === "invoiceOut Written by Lash 710 B *", "the watch never brought the size");
  download();
  await until(() => toast().includes("Saved invoiceOut.xml to Downloads"), `the type never named the file: ${toast()}`);
});

/** `handlers` with the first view of the transfer naming no content type, and each after it naming `types`' by key. */
function typedLater(types: Readonly<Record<string, string>>): (handlers: Handlers) => Handlers {
  return (handlers) => {
    const view = handlers["page_view"]!;
    let n = 0;
    return {
      ...handlers,
      page_view: (args) => {
        const answer = structuredClone(view(args)) as SourceView;
        const later = n++ > 0;
        for (const block of answer.sections.flatMap((section) => section.blocks)) {
          if (block.type !== "file_list") continue;
          for (const { file } of block.files) {
            const type = types[file.key];
            if (type === undefined) continue;
            delete file.content_type;
            if (later) file.content_type = type;
          }
        }
        return answer;
      },
    };
  };
}

test("a watch read that brings the open message's content type draws nothing anew: its view, its header and its place stand", async () => {
  fakeClock();
  // Known as Markdown from the second view on, which would draw it in another view.
  await openPage(picking(4), typedLater({ [`${TRANSFER}-m4`]: "text/markdown", [`${TRANSFER}-m2`]: "text/markdown" }));
  await until(() => drawnAs() === "source", "the IDoc never opened as Source");
  const meta = () => text(viewer()!.querySelector("header .tf-fmeta"));
  const [drawn, words] = [[...viewer()!.children], meta()];
  await advanceWatch(2_000);
  await advanceWatch(2_000);
  expect([drawnAs(), meta()]).toEqual(["source", words]);
  expect([...viewer()!.children].filter((node, at) => node !== drawn[at]), "the same nodes").toEqual([]);
  // Opened after the type was known, a message has it.
  location.hash = picking(2);
  await until(() => viewed() === "Restow/ordersOut" && drawnAs() === "markdown", `the type never drew the next one: ${drawnAs() ?? ""}`);
});

test("a content type the watch brings leaves an open comparison as it is and asks for neither side again", async () => {
  fakeClock();
  const asked: string[] = [];
  const types = { [`${TRANSFER}-m1`]: "application/gzip", [`${TRANSFER}-m5`]: "application/gzip" };
  await openPage(picking(5), (handlers) => countingBytes(asked)(typedLater(types)(handlers)));
  await until(() => offer() !== "" && compare() !== null, "the message written again never opened");
  press(compare()!);
  await until(() => viewer()!.querySelector(".tf-lcmp [role=alert]") !== null, "the comparison never answered");
  const panel = viewer()!.querySelector(".tf-lcmp [role=alert]");
  expect(asked).toEqual([`${TRANSFER}-m5`, `${TRANSFER}-m1`]);
  await advanceWatch(2_000);
  await advanceWatch(2_000);
  expect(asked).toEqual([`${TRANSFER}-m5`, `${TRANSFER}-m1`]);
  expect(viewer()!.querySelector(".tf-lcmp [role=alert]")).toBe(panel);
});

test("the header's buttons keep their room, off, while ] reads the next message", async () => {
  let land: (() => void) | null = null;
  await openPage(picking(3), (handlers) => ({
    ...handlers,
    loose_bytes: async (args) => {
      if ((args["file"] as LooseFile).key === `${TRANSFER}-m4`) await new Promise<void>((done) => (land = done));
      return handlers["loose_bytes"]!(args);
    },
  }));
  await until(() => drawnAs() === "xml", "the invoice never opened in the XML view");
  const buttons = () => [...viewer()!.querySelectorAll<HTMLButtonElement>("header .tf-trail button")];
  const before = buttons();
  expect(before.map((b) => [text(b), b.disabled])).toEqual([["Render as XML view", false], ["Pipeline", false], ["Download", false], ["Run…", false]]);
  key("]");
  await until(() => drawnAs() === "reading" && land !== null, "the next message was never read");
  expect(buttons().map((b) => [text(b), b.disabled])).toEqual([["Render as XML view", true], ["Pipeline", true], ["Download", true], ["Run…", true]]);
  expect(buttons(), "the same buttons").toEqual(before);
  (land as unknown as () => void)();
  await until(() => drawnAs() === "source", "the IDoc never opened");
  expect(buttons().map((b) => [text(b), b.disabled])).toEqual([["Render as Source", false], ["Pipeline", false], ["Download", false], ["Run…", false]]);
  expect(buttons(), "the same buttons").toEqual(before);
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

/** The value viewer, where it stands: its dialog. */
const valueViewer = () => document.querySelector<HTMLElement>(".tf-xv-dialog");
/** What the value viewer draws its output as, or how its run stands. */
const valueShows = () => valueViewer()?.querySelector<HTMLElement>(".tf-vstage")?.dataset["shows"] ?? null;
const chips = () => [...(viewer()?.querySelectorAll<HTMLElement>(".tf-xv-chip") ?? [])];

test("the XML message's base64 value has its chip, and pressed it opens the value viewer on the PDF, Take first", async () => {
  const piped: { key: string; steps: string[] }[] = [];
  await openPage(picking(3), (handlers) => ({
    ...handlers,
    loose_piped: (args) => {
      piped.push({ key: String((args["file"] as LooseFile).key), steps: (args["steps"] as { step: string }[]).map((s) => s.step) });
      return handlers["loose_piped"]!(args);
    },
  }));
  await until(() => chips().length > 0, "the attachment's chip never drew");
  const [chip] = chips();
  expect([text(chip!.querySelector("span")), text(chip!.querySelector("b"))]).toEqual(["base64", "PDF"]);
  press(chip!);
  await until(() => valueShows() === "pdf", `the value viewer never drew the PDF (${valueShows() ?? "no viewer"})`);
  // The chain ran in the backend over the message's own bytes: the web view named a range, and `Take` came first.
  expect(piped).toEqual([{ key: `${TRANSFER}-m3`, steps: ["take", "base64_decode"] }]);
});

test("a chain kept for the field, with a pattern that takes the message's path, is offered on its value", async () => {
  const kept = { id: "attachment-pdf", name: "Attachment as PDF", steps: [{ step: "base64_decode" }], fields: [{ files: "*/invoiceOut", field: "invoice/attachment", end: "pdf" }] };
  await openPage(picking(3), (handlers) => ({ ...handlers, named_pipelines: () => [kept] }));
  await until(() => chips().length > 0, "the attachment's chip never drew");
  const [chip] = chips();
  expect(text(chip)).toBe("Attachment as PDF");
  press(chip!);
  await until(() => valueShows() === "pdf", `the kept chain never drew the PDF (${valueShows() ?? "no viewer"})`);
  expect(text(valueViewer()!.querySelector(".tf-xv-flow"))).toContain("Kept as Attachment as PDF.");
});

test("a chain kept for the field in files whose pattern does not take the message's path is not offered on it", async () => {
  const kept = { id: "attachment-pdf", name: "Attachment as PDF", steps: [{ step: "base64_decode" }], fields: [{ files: "*/statusIn*", field: "invoice/attachment", end: "pdf" }] };
  await openPage(picking(3), (handlers) => ({ ...handlers, named_pipelines: () => [kept] }));
  await until(() => chips().length > 0, "the attachment's chip never drew");
  const [chip] = chips();
  expect([text(chip!.querySelector("span")), text(chip!.querySelector("b"))]).toEqual(["base64", "PDF"]);
});

test("a default's pipeline that fails on a message says which step failed, what it said and its input", async () => {
  const hex = { id: "hex-it", name: "Hex it", steps: [{ step: "hex_decode" }] };
  await openPage(picking(4), (handlers) => ({
    ...handlers,
    named_pipelines: () => [hex],
    renderer_defaults: () => [{ pattern: "*/desadvOut.*", renderer: "text", pipeline: "hex-it" }],
  }));
  await until(() => viewer()?.querySelector(".tf-stepfail") != null, "the failed step was never said");
  const said = viewer()!.querySelector(".tf-stepfail")!;
  expect(text(said.querySelector(":scope > b"))).toBe("Step 1, hex_decode, failed.");
  expect([...said.querySelectorAll(".tf-sfcols b")].map(text)).toEqual(["What it said", "Its input, the file's bytes, 121 B"]);
});

test("Render as on a message makes another renderer its default, kept for the page, and the message is drawn by it", async () => {
  const saved: unknown[] = [];
  await openPage(picking(3), (handlers) => ({
    ...handlers,
    set_renderer_defaults: (args) => {
      saved.push(args["defaults"]);
      return handlers["set_renderer_defaults"]!(args);
    },
  }));
  await until(() => drawnAs() === "xml", "the invoice never opened in the XML view");
  press(viewer()!.querySelector(".tf-rsw-face")!);
  const useSource = () => [...document.querySelectorAll<HTMLButtonElement>(".tf-rsw-m button[role=menuitem]")].find((b) => text(b).startsWith("Use Source for "));
  await until(() => useSource() !== undefined, "the menu offered no Use … by default");
  const make = useSource()!;
  expect(text(make)).toBe("Use Source for invoiceOut by default");
  press(make);
  await until(() => drawnAs() === "source", `the message was not drawn as Source (${drawnAs() ?? "nothing"})`);
  // Kept for the page it was made on (#2850, story 38), so a repository's `invoiceOut` is untouched.
  expect(saved).toEqual([[{ pattern: "invoiceOut", renderer: "source", pipeline: null, scope: "wasm-fixture:survey-desk" }]]);
});

test("the value viewer's Download on a message saves what its chain gave, Take first, under the value viewer's name", async () => {
  const saved: unknown[] = [];
  await openPage(picking(3), (handlers) => ({
    ...handlers,
    loose_piped_save: (args) => {
      saved.push({ key: (args["file"] as LooseFile).key, path: (args["file"] as LooseFile).path, steps: (args["steps"] as { step: string }[]).map((s) => s.step), name: args["name"] });
      return handlers["loose_piped_save"]!(args);
    },
  }));
  await until(() => chips().length > 0, "the attachment's chip never drew");
  press(chips()[0]!);
  await until(() => valueShows() === "pdf", `the value viewer never drew the PDF (${valueShows() ?? "no viewer"})`);
  const download = [...valueViewer()!.querySelectorAll<HTMLButtonElement>("button")].find((b) => text(b) === "Download");
  expect(download).toBeDefined();
  press(download!);
  await until(() => saved.length === 1, "Download never asked the backend");
  expect(saved).toEqual([{ key: `${TRANSFER}-m3`, path: "Restow/invoiceOut", steps: ["take", "base64_decode"], name: "attachment-invoiceOut.pdf" }]);
});

test("a chain the backend refuses says why in the bar's place, and nothing is drawn as run", async () => {
  await openPage(MESSAGES, (handlers) => ({
    ...handlers,
    loose_piped: () => {
      throw { code: "unreachable", message: "the yard did not answer within 30 s", source_id: "a-yard" };
    },
  }));
  await until(() => offer() !== "", "the offer never came");
  press([...viewer()!.querySelectorAll("button")].find((b) => text(b) === "Unwrap with gunzip")!);
  await until(() => viewer()?.querySelector(".tf-banner.tf-err") != null, "the refusal was never said");
  expect(text(viewer()!.querySelector(".tf-banner.tf-err"))).toBe("The pipeline could not read the file: the yard did not answer within 30 s");
  expect(viewer()!.querySelector("[role=status]")?.textContent ?? "").not.toMatch(/^Running/);
});

test("at the frame budget's scale (`?fake-page-message=2000`) the invoice holds 2,000 lines of goods, its attachment kept, and opens in the XML view", async () => {
  lengthenInvoices(2000);
  let read: Uint8Array | null = null;
  await openPage(picking(3), (handlers) => ({
    ...handlers,
    loose_bytes: (args) => {
      const answer = handlers["loose_bytes"]!(args);
      if ((args["file"] as { key: string }).key === `${TRANSFER}-m3`) read = unframeLoose(answer as Uint8Array).bytes;
      return answer;
    },
  }));
  await until(() => drawnAs() === "xml", "the long invoice never opened in the XML view");
  const xml = new DOMParser().parseFromString(new TextDecoder().decode(read!), "application/xml");
  expect(xml.querySelector("parsererror")).toBeNull();
  expect(xml.querySelectorAll("invoice > lines > line")).toHaveLength(2000);
  expect(xml.querySelector("invoice > lines > line:last-child")?.getAttribute("no")).toBe("2000");
  // The value viewer's attachment stays where it was: the lines go after it.
  expect(xml.querySelector("invoice > attachment")?.getAttribute("name")).toBe("invoice-0042.pdf");
  // The viewer says the size the read gave, past the fixture's own 710 B.
  expect(text(viewer()!.querySelector("header .tf-fmeta"))).toBe(sized(read!.length));
  expect(read!.length).toBeGreaterThan(100_000);
  // The invoice alone: the messages beside it stay the fixture's.
  expect(files().slice(0, 2)).toEqual(["statusIn Written by Unlash 213 B", "ordersOut Written by Lift 185 B"]);
});

test("the long invoice is one window's: the next one holds the fixture's own", async () => {
  await openPage(picking(3));
  await until(() => drawnAs() === "xml", "the invoice never opened in the XML view");
  expect(text(viewer()!.querySelector("header .tf-fmeta"))).toBe("710 B");
});
