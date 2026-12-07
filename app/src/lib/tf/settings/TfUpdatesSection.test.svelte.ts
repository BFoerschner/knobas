/** Settings › Updates (ADR-0052, decisions D13): the box's rooms, the press rule on its forward button, the question. */
import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, test } from "vitest";

import type { UpdateState } from "../../ipc/update";
import { updateSample as fakeUpdate } from "./update-samples";
import { createLayers } from "../layers.svelte";
import TfUpdatesSection from "./TfUpdatesSection.svelte";

let target: HTMLElement;
let view: ReturnType<typeof mount> | null = null;
let calls: string[];

/** A store whose state the test moves, recording each press. */
function store(first: UpdateState) {
  const box = $state({ state: first as UpdateState | null });
  const press = (name: string) => async () => void calls.push(name);
  return {
    get state() {
      return box.state;
    },
    set(next: UpdateState) {
      box.state = next;
    },
    check: press("check"),
    setCheck: async (on: boolean) => void calls.push(`check ${on}`),
    setChannel: async (channel: string) => {
      calls.push(`channel ${channel}`);
      box.state = { ...box.state!, channel: channel as UpdateState["channel"] };
    },
    download: press("download"),
    cancel: press("cancel"),
    install: press("install"),
    later: async () => {
      calls.push("later");
      box.state = { ...box.state!, marked: false };
    },
    notes: async (version: string) => ({ version, markdown: "## Notes", page_url: "https://example.invalid/r" }),
  };
}

beforeEach(() => {
  calls = [];
  target = document.createElement("div");
  target.className = "tf";
  document.body.appendChild(target);
});

afterEach(() => {
  if (view) unmount(view);
  view = null;
  target.remove();
});

async function settle() {
  for (let round = 0; round < 3; round += 1) {
    for (let i = 0; i < 10; i += 1) await Promise.resolve();
    flushSync();
  }
}

function draw(first: UpdateState, losses: () => Promise<string[]> = async () => []) {
  const s = store(first);
  view = mount(TfUpdatesSection, { target, props: { store: s, layers: createLayers(), losses, open: async () => {} } });
  flushSync();
  return s;
}

const second = () => target.querySelector<HTMLButtonElement>(".tf-upd-b2")!;

test("the_question_opens_only_with_something_to_lose", async () => {
  draw(fakeUpdate("ready"));
  second().click();
  await settle();
  expect(calls).toEqual(["install"]);
  expect(document.querySelector(".tf-upd-lost")).toBeNull();
  unmount(view!);
  view = null;
  calls = [];

  draw(fakeUpdate("ready"), async () => ["2 drafts you have not sent", "The timer stops now, at 1:42:10"]);
  second().click();
  await settle();
  expect(calls).toEqual([]);
  const items = [...document.querySelectorAll(".tf-upd-lost li")].map((li) => li.textContent);
  expect(items).toEqual(["2 drafts you have not sent", "The timer stops now, at 1:42:10"]);
  const go = [...document.querySelectorAll("button")].find((button) => button.textContent === "Restart and update")!;
  go.click();
  await settle();
  expect(calls).toEqual(["install"]);
});
