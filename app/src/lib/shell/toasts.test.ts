import { afterEach, beforeEach, expect, test, vi } from "vitest";

import { heldWrite, toasts } from "./toasts.svelte";

beforeEach(() => {
  vi.useFakeTimers();
  toasts.items = [];
});

afterEach(() => {
  vi.useRealTimers();
});

test("heldWrite repeated: both are sent, or both put back", () => {
  const send = vi.fn();
  heldWrite("Dismissed.", () => send(1), () => {});
  heldWrite("Dismissed.", () => send(2), () => {});
  expect(toasts.items).toHaveLength(1);
  vi.advanceTimersByTime(6500);
  expect(send.mock.calls).toEqual([[1], [2]]);
});

