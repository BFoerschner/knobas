/**
 * A loop's box (#2947) with the value dialog (#2973): a list's entry that holds a file says its index and the file's
 * tag, `[0000] 418`, not the entry's name twice (#2976, fault 5), and one with no tag keeps the chip's words; a press on
 * an entry, its chip or a row's name opens the dialog at the box's last entry.
 */
import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, test } from "vitest";

import type { HeldValue } from "../../ipc/entity";
import type { DialogAsk } from "./value-dialog";
import { keptRows } from "./loop-own";
import TfLoopBox from "./TfLoopBox.svelte";

const message = (key: string, label: string, tag?: string): HeldValue => ({
  type: "file",
  file: { key, path: `Count/${label}` },
  opens: { label, path: "transfer/rail-1", state: { tab: ["messages"], message: [key] } },
  ...(tag === undefined ? {} : { tag }),
});

let shown: ReturnType<typeof mount> | null = null;
afterEach(() => {
  if (shown !== null) unmount(shown);
  shown = null;
  document.body.replaceChildren();
});

test("a list's entry says its index and the file's tag, and a press opens the dialog at the box's last entry", () => {
  const asked: DialogAsk[] = [];
  const rows = keptRows([
    { name: "msgs[0000]", entry: 4, at: "2026-12-01T12:00:04Z", after: message("m-418", "msgs[0000]", "418") },
    { name: "msgs[0001]", entry: 5, at: "2026-12-01T12:00:05Z", after: message("m-419", "msgs[0001]") },
    { name: "msg", entry: 6, at: "2026-12-01T12:00:06Z", after: message("m-420", "msg", "420") },
  ]);
  shown = mount(TfLoopBox, { target: document.body, props: { rows, until: 6, hrefOf: () => "#/messages", onvalue: (ask: DialogAsk) => asked.push(ask) } });
  flushSync();
  const entries = [...document.querySelectorAll<HTMLElement>(".tf-sbs-entry")];
  expect(entries.map((entry) => entry.textContent?.replace(/\s+/g, " ").trim())).toEqual(["[0000] 418", "[0001] msgs[0001]"]);
  // A tag alone in a list's entry; beside the chip's words elsewhere.
  expect(entries[0]!.querySelector(".tf-vbs-tag")).toBeNull();
  const chip = [...document.querySelectorAll<HTMLElement>("button.tf-chip")].find((one) => one.textContent?.includes("420"))!;
  expect([chip.textContent?.replace(/\s+/g, " ").trim(), chip.querySelector(".tf-vbs-tag")?.textContent]).toEqual(["msg 420", "420"]);

  entries[0]!.querySelector<HTMLElement>("button.tf-chip")!.click();
  entries[1]!.querySelector<HTMLElement>(".tf-mono")!.click();
  [...document.querySelectorAll<HTMLElement>(".tf-vbs-name")].find((one) => one.textContent === "msgs")!.click();
  expect(asked).toEqual([
    { kind: "file", file: message("m-418", "msgs[0000]", "418"), until: 6 },
    { kind: "name", name: "msgs[0001]", until: 6 },
    { kind: "name", name: "msgs", list: true, until: 6 },
  ]);
});
