/**
 * *Keep finished…* on an adapter page (#2753, ADR-0068): the shell's dialog for a parent of the rail, a keep time per
 * resting state for the parent and for each group seen under it, each saying where an inherited value comes from; a
 * choice saves at once, and *Inherit* puts it back.
 */
import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, beforeEach, expect, test } from "vitest";

import { reset as resetToasts } from "../../shell/toasts.svelte";
import type { Keep, ParentKindKeeps } from "../../ipc/sources";
import TfKeepDialog, { type KeepDialogPorts } from "./TfKeepDialog.svelte";

let target: HTMLElement;
let view: ReturnType<typeof mount> | undefined;
let saved: Array<[string, string, string | null, string, string, Keep | null]>;
let closed: number;

const REEFER: ParentKindKeeps = {
  kind: "transfer",
  plural: "Transfers",
  group_label: "Flow",
  scopes: [
    {
      group: null,
      states: [
        { value: "done", tone: "ok", keep: null, inherited: "7d", from: "source" },
        { value: "failed", tone: "err", keep: "30d", inherited: "7d", from: "adapter" },
      ],
    },
    {
      group: "Load",
      states: [
        { value: "done", tone: "ok", keep: null, inherited: "7d", from: "source" },
        { value: "failed", tone: "err", keep: null, inherited: "30d", from: "parent" },
      ],
    },
  ],
};

function ports(): KeepDialogPorts {
  return {
    read: () => Promise.resolve([structuredClone(REEFER)]),
    save: (source, parent, group, kind, state, keep) => {
      saved.push([source, parent, group, kind, state, keep]);
      return Promise.resolve([structuredClone(REEFER)]);
    },
  };
}

async function open() {
  view = mount(TfKeepDialog, {
    target,
    props: { source: "yard", parent: "yard:lane-reefer", label: "Reefer lane", ports: ports(), onclose: () => (closed += 1) },
  });
  await tick();
  await tick();
  flushSync();
}

beforeEach(() => {
  target = document.createElement("div");
  document.body.append(target);
  saved = [];
  closed = 0;
  resetToasts();
});

afterEach(() => {
  if (view) unmount(view);
  view = undefined;
  target.remove();
});

function select(label: string): HTMLSelectElement {
  const found = document.querySelector<HTMLSelectElement>(`select[aria-label="${label}"]`);
  if (found === null) throw new Error(`no select ${label}: ${[...document.querySelectorAll("select")].map((s) => s.getAttribute("aria-label")).join(", ")}`);
  return found;
}

test("the parent and each group seen under it list each resting state, an inherited one saying where it comes from", async () => {
  await open();
  expect(document.querySelector(".tf-dialog h2, .tf-dialog [id^='tf-dlg']")?.textContent).toContain("Keep finished items in Reefer lane");
  expect([...document.querySelectorAll(".tf-keep-scope h3")].map((h) => h.textContent)).toEqual(["Reefer lane", "Flow Load"]);
  const done = select("Keep done transfers in Reefer lane");
  expect([...done.options].map((o) => o.textContent)).toEqual([
    "Inherit: 7 days, from the source",
    "Do not keep",
    "1 day",
    "7 days",
    "30 days",
    "90 days",
    "Forever",
  ]);
  expect(done.value).toBe("");
  expect(select("Keep failed transfers in Reefer lane").value).toBe("30d");
  expect(select("Keep failed transfers in Reefer lane").options[0]!.textContent).toBe("Inherit: 7 days, the adapter's suggestion");
  expect(select("Keep failed transfers in Flow Load").options[0]!.textContent).toBe("Inherit: 30 days, from Reefer lane");
});

test("a choice saves at once for its scope, and Inherit puts it back", async () => {
  await open();
  const done = select("Keep done transfers in Flow Load");
  done.value = "none";
  done.dispatchEvent(new Event("change", { bubbles: true }));
  await tick();
  await tick();
  const failed = select("Keep failed transfers in Reefer lane");
  failed.value = "";
  failed.dispatchEvent(new Event("change", { bubbles: true }));
  await tick();
  await tick();
  expect(saved).toEqual([
    ["yard", "yard:lane-reefer", "Load", "transfer", "done", "none"],
    ["yard", "yard:lane-reefer", null, "transfer", "failed", null],
  ]);
});
