/**
 * One opening of the key panel (#2429, moved here by #2458), driven by the
 * presses a box hands it, over a key store on a fake backend that keeps what it
 * is told. The assertions are what the panel draws from, what was written and
 * what was said; `Launcher.keys` covers the same panel through the component.
 */
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import type { ActionKey, ListKey } from "../ipc";
import { reset as resetToasts, toasts } from "../shell/toasts.svelte";
import { KeyPanelMode, type KeyTarget } from "./key-panel.svelte";
import { createKeys } from "./keys.svelte";
import { waitFor } from "../shell/test-wait";

const ON_PR: KeyTarget = { kind: "action", on: "pr", actionId: "approve", label: "Approve" };
const ON_LIST: KeyTarget = { kind: "list", id: "sepa", label: "sepa payouts" };

function press(key: string, init: KeyboardEventInit = {}) {
  return new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true, ...init });
}
const chordO = () => press("O", { code: "KeyO", metaKey: true, shiftKey: true });

/** A panel on `target`, over a store that has read `lists` and `actions`. */
async function panelOn(target: KeyTarget, held: { lists?: ListKey[]; actions?: ActionKey[] } = {}) {
  const ports = {
    keys: vi.fn(async () => ({ lists: held.lists ?? [], actions: held.actions ?? [] })),
    bindListKey: vi.fn(async (_list: string, _chord: string | null) => {}),
    bindActionKey: vi.fn(async (_kind: string, _action: string, _chord: string | null) => {}),
  };
  const keys = createKeys(ports);
  await keys.load();
  const host = { keys, focus: vi.fn(), leave: vi.fn() };
  return { panel: new KeyPanelMode(target, host), host, ports };
}

beforeEach(() => resetToasts());
afterEach(() => resetToasts());

test("a pressed chord is drawn, and Enter keeps it: written once, said, and the panel left", async () => {
  const { panel, host, ports } = await panelOn(ON_PR);
  panel.press(chordO());
  expect(panel.chord).toBe("⌘⇧O");
  expect(ports.bindActionKey).not.toHaveBeenCalled();

  panel.press(press("Enter"));
  await waitFor(() => expect(toasts.items).toHaveLength(1));
  expect(ports.bindActionKey).toHaveBeenCalledExactlyOnceWith("pr", "approve", "⌘⇧O");
  expect(toasts.items[0]?.text).toBe("⌘⇧O runs Approve on any pull request");
  expect(host.leave).toHaveBeenCalledOnce();
});

test("an action can't take a list's chord, nor a list an action's, on any kind", async () => {
  const list: ListKey = { list_id: "other", chord: "⌘⇧O", label: "other list", text: "#t x" };
  const onAction = await panelOn(ON_PR, { lists: [list] });
  onAction.panel.press(chordO());
  expect(onAction.panel.refused).toBe("⌘⇧O opens other list");
  expect(onAction.panel.chord).toBeNull();

  const onList = await panelOn(ON_LIST, { actions: [{ kind: "repo", action_id: "clone", chord: "⌘⇧O" }] });
  onList.panel.press(chordO());
  expect(onList.panel.refused).toBe("⌘⇧O runs an action on a repository");
});

test("the backend's refusal is said; the panel has already left", async () => {
  const { panel, host, ports } = await panelOn(ON_PR);
  ports.bindActionKey.mockRejectedValueOnce(new Error("no"));
  panel.press(chordO());
  await panel.keep();
  expect(host.leave).toHaveBeenCalledOnce();
  expect(toasts.items[0]?.tone).toBe("err");
});
