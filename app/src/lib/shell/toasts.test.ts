import { afterEach, beforeEach, expect, test, vi } from "vitest";

import { heldWrite, toasts, dismiss } from "./toasts.svelte";

beforeEach(() => {
  vi.useFakeTimers();
  toasts.items = [];
});

afterEach(() => {
  vi.useRealTimers();
});

test("heldWrite on Undo puts back and never sends", () => {
  const send = vi.fn();
  const undo = vi.fn();
  const id = heldWrite("Dismissed.", send, undo);
  toasts.items[0]!.action!.run();
  dismiss(id);
  // Whatever the hold, nothing left to run sends it.
  vi.runAllTimers();
  expect(undo).toHaveBeenCalledOnce();
  expect(send).not.toHaveBeenCalled();
});

test("heldWrite repeated: both are sent, or both put back", () => {
  const send = vi.fn();
  heldWrite("Dismissed.", () => send(1), () => {});
  heldWrite("Dismissed.", () => send(2), () => {});
  expect(toasts.items).toHaveLength(1);
  vi.advanceTimersByTime(6500);
  expect(send.mock.calls).toEqual([[1], [2]]);
});

