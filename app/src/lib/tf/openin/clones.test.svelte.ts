/**
 * The store of clones where *Stop* meets a clone that is ending (#3214): the answer to the press and the clone's own last
 * event come in either order.
 */
import { afterEach, beforeEach, expect, test } from "vitest";

import type { CloneAnswer, CloneEvent } from "../../ipc/entity";
import { toasts } from "../../shell/toasts.svelte";
import { createApps } from "./apps.svelte";
import { createClones, type Clones } from "./clones.svelte";

const REPO = "gitea:tidewater/payout-service";
const PATH = "/Users/mara/code/payout-service";
const DONE: CloneEvent = { entity_id: REPO, path: PATH, state: "done" };
const FAILED: CloneEvent = { entity_id: REPO, path: PATH, state: "failed", reason: "fatal: the remote end hung up", cause: "other", removed: true };
const STOPPED: CloneEvent = { entity_id: REPO, path: PATH, state: "stopped", removed: true };

let clones: Clones;
let emit: (event: CloneEvent) => void;
/** Answers the last press on *Stop*. */
let answerStop: (answer: CloneAnswer) => void;

async function settle() {
  await new Promise((resolve) => setTimeout(resolve, 0));
}

/** A clone at 52 % whose *Stop* has been pressed and not been answered. */
async function stopPressed(): Promise<void> {
  await clones.start({ entityId: REPO, name: "payout-service", repoUrl: "https://git.tidewater.example/tidewater/payout-service", root: "/Users/mara/code" });
  emit({ entity_id: REPO, path: PATH, state: "progress", phase: "Receiving objects", percent: 52 });
  void clones.stop(REPO);
  await settle();
}

beforeEach(() => {
  toasts.items = [];
  clones = createClones(
    {
      cloneRepo: (_entityId, stop) =>
        stop ? new Promise((resolve) => (answerStop = resolve)) : Promise.resolve({ status: "cloning", path: PATH }),
      // The store's own read of the checkout, still on its way: what the button draws until then is the mark's.
      entityCheckout: () => new Promise(() => {}),
      listen: (_event, handler) => {
        emit = (payload) => handler({ payload });
        return Promise.resolve(() => {});
      },
    },
    createApps({
      checkoutSettings: () => Promise.reject(new Error("not read here")),
      setCheckoutApplications: () => Promise.reject(new Error("not saved here")),
      openCheckout: () => Promise.reject(new Error("not opened here")),
    }),
  );
});

afterEach(() => clones.reset());

test("a clone that is done before its Stop is answered stays cloned", async () => {
  await stopPressed();
  emit(DONE);
  answerStop({ status: "not_cloning" });
  await settle();
  expect(clones.marks[REPO]).toEqual({ kind: "cloned", path: PATH });
  expect(toasts.items).toEqual([]);
});

test("a clone whose Stop is answered before it says it is done never goes back to Clone", async () => {
  await stopPressed();
  answerStop({ status: "not_cloning" });
  await settle();
  expect(clones.marks[REPO]).toEqual({ kind: "running", percent: 52, path: PATH });
  emit(DONE);
  expect(clones.marks[REPO]).toEqual({ kind: "cloned", path: PATH });
});

test("a clone that failed before its Stop is answered keeps its reason", async () => {
  await stopPressed();
  emit(FAILED);
  const reason = clones.marks[REPO];
  expect(reason?.kind).toBe("failed");
  answerStop({ status: "not_cloning" });
  await settle();
  expect(clones.marks[REPO]).toEqual(reason);
});

test("a clone whose Stop is answered before it says it failed never goes back to Clone", async () => {
  await stopPressed();
  answerStop({ status: "not_cloning" });
  await settle();
  expect(clones.marks[REPO]?.kind).toBe("running");
  emit(FAILED);
  expect(clones.marks[REPO]?.kind).toBe("failed");
});

// git failed by itself while the press was on its way: the backend removed the folder and answers `stopped`.
test("a clone that failed as it was stopped says why, whichever comes first", async () => {
  await stopPressed();
  emit(FAILED);
  answerStop({ status: "stopped", path: PATH, removed: true });
  await settle();
  expect(clones.marks[REPO]?.kind).toBe("failed");
  await stopPressed();
  answerStop({ status: "stopped", path: PATH, removed: true });
  await settle();
  expect(clones.marks[REPO]).toBeUndefined();
  emit(FAILED);
  expect(clones.marks[REPO]?.kind).toBe("failed");
});

test("a second press on Stop, answered while the first still removes the folder, leaves Cloning standing", async () => {
  await stopPressed();
  const answerFirst = answerStop;
  void clones.stop(REPO);
  answerStop({ status: "not_cloning" });
  await settle();
  expect(clones.marks[REPO]?.kind).toBe("running");
  emit(STOPPED);
  answerFirst({ status: "stopped", path: PATH, removed: true });
  await settle();
  expect(clones.marks[REPO]).toBeUndefined();
  expect(toasts.items).toHaveLength(1);
});

test("a clone that was stopped goes back to Clone, whichever comes first", async () => {
  await stopPressed();
  emit(STOPPED);
  expect(clones.marks[REPO]).toBeUndefined();
  answerStop({ status: "stopped", path: PATH, removed: true });
  await settle();
  expect(clones.marks[REPO]).toBeUndefined();
  expect(toasts.items.map((item) => item.text)).toEqual(["Stopped cloning payout-service. Nothing was left in /Users/mara/code."]);
  await stopPressed();
  answerStop({ status: "stopped", path: PATH, removed: true });
  await settle();
  expect(clones.marks[REPO]).toBeUndefined();
});
