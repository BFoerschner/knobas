/**
 * The reverse direction's trigger (#44, stories 17 and 19): a sync run ending
 * runs the follow-merges pass.
 */
import { beforeEach, expect, test, vi } from "vitest";

const handlers: ((event: { payload: { running: boolean } }) => void)[] = [];

vi.mock("@tauri-apps/api/event", () => ({
  listen: (_event: string, handler: (event: { payload: { running: boolean } }) => void) => {
    handlers.push(handler);
    return Promise.resolve(() => {});
  },
}));

const followMerges = vi.fn<() => Promise<number>>();
vi.mock("../ipc/entity", () => ({
  followMerges: () => followMerges(),
}));

import { startFollowingMerges } from "./follow-merges";

/** Let the pass's own microtasks run. */
async function settled(): Promise<void> {
  await Promise.resolve();
  await Promise.resolve();
  await Promise.resolve();
}

function syncEnded(): void {
  for (const handler of [...handlers]) handler({ payload: { running: false } });
}

beforeEach(() => {
  handlers.length = 0;
  followMerges.mockReset();
});

test("run endings during a pass coalesce into exactly one more pass", async () => {
  let release: (moved: number) => void = () => {};
  followMerges
    .mockImplementationOnce(() => new Promise<number>((resolve) => (release = resolve)))
    .mockResolvedValue(0);
  const stop = startFollowingMerges();
  await settled();

  syncEnded();
  await settled();
  expect(followMerges).toHaveBeenCalledTimes(1);

  // Three more endings while the first pass is still out.
  syncEnded();
  syncEnded();
  syncEnded();
  await settled();
  expect(followMerges).toHaveBeenCalledTimes(1);

  release(0);
  await settled();
  expect(followMerges).toHaveBeenCalledTimes(2);
  stop();
});

