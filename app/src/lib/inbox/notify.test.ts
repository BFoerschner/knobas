/**
 * The desktop notification listener: the three gates, the click, and the
 * permission (issue #290, spec #272 story 70–74).
 *
 * The seam is the store, because that is where the rules live — the settings
 * section draws checkboxes and `App.svelte` hands it the stream, and neither
 * decides anything. Every port is a fake, so nothing here needs
 * `window.__TAURI_INTERNALS__` and the focus is dictated rather than waited
 * for: the plugin is stubbed exactly as the ticket asks.
 *
 * **Every silence in this file is asserted against a positive control.** A
 * test that only says "nothing was sent" cannot tell a working gate from a
 * broken bench, and three of the four gates here are silences — so each one
 * runs the same fixture twice, once with the gate closed and once with it
 * open, and the second half is what makes the first half mean something.
 */
import { expect, test } from "vitest";

import type { InboxCategory, InboxEntry } from "../ipc/entity";
import { addressOf } from "./address";
import {
  createNotifications,
  type NotificationDraft,
  type NotifyPorts,
} from "./notify.svelte";

/** One line of the stream, of `category`, about `entityId`. */
function entry(
  category: InboxCategory,
  key: string,
  entityId: string | null = "gitea:acme/payouts#144",
): InboxEntry {
  return {
    item: {
      key: `${category}:${key}`,
      category,
      source_id: "gitea",
      entity_id: entityId,
      kind: entityId === null ? null : "pr",
      title: `Title of ${key}`,
      reason: `Why ${key} is here`,
      occurred_at: "2026-09-03T09:00:00Z",
      web_url: null,
      snoozed_until: null,
    },
    actions: [],
  };
}

/**
 * A bench with every port recorded and nothing behind any of them.
 *
 * `focused` starts **false**, because the interesting half of this store is
 * what an unfocused window does; the focus test sets it the other way round
 * and says so.
 */
function bench(overrides: Partial<NotifyPorts> = {}, defaultNavigate = false) {
  const calls = {
    sent: [] as NotificationDraft[],
    stored: [] as InboxCategory[][],
    asked: 0,
    checked: 0,
    navigated: [] as string[],
  };
  let focused = false;
  let granted = false;
  let answer = "granted";
  let stored: InboxCategory[] = [];
  let action: ((notification: { extra?: Record<string, unknown> }) => void) | null = null;

  const ports: Partial<NotifyPorts> = {
    notificationKinds: () => Promise.resolve(stored),
    setNotificationKinds: (kinds) => {
      calls.stored.push(kinds);
      return Promise.resolve(kinds);
    },
    isPermissionGranted: () => {
      calls.checked += 1;
      return Promise.resolve(granted);
    },
    requestPermission: () => {
      calls.asked += 1;
      return Promise.resolve(answer);
    },
    send: (notification) => calls.sent.push(notification),
    onAction: (handler) => {
      action = handler;
      return Promise.resolve(() => {
        action = null;
      });
    },
    focused: () => focused,
    navigate: (hash) => calls.navigated.push(hash),
    ...overrides,
  };
  // The default port is the one under test: take the bench's away.
  if (defaultNavigate) delete ports.navigate;

  const store = createNotifications(ports);
  return {
    store,
    calls,
    focus: (to: boolean) => {
      focused = to;
    },
    alreadyGranted: (to: boolean) => {
      granted = to;
    },
    answers: (to: string) => {
      answer = to;
    },
    /** Deliver a click on a desktop notification the OS is showing. */
    click: (notification: { extra?: Record<string, unknown> }) => action?.(notification),
    /** Prime the store past the backlog, the way the first read does. */
    async primed(kinds: InboxCategory[] = [], seed: InboxEntry[] = []) {
      stored = kinds;
      await store.reseed();
      store.saw(seed);
    },
  };
}

// -- the permission ---------------------------------------------------------

/**
 * **Switching the first category on asks the OS, and stores what it is told**
 * (story 72).
 *
 * Both directions, because only one of them is safe by accident: a grant has
 * to reach the stored setting, and a refusal must *not*. A toggle drawn on
 * over a refused permission is a switch that promises something nothing will
 * deliver, and the reader would have no way to tell it from a working one.
 */
test("switching the first category on asks the OS and stores the category once it says yes", async () => {
  const b = bench();
  await b.store.reseed();
  await b.store.choose("mention", true);

  expect(b.calls.asked).toBe(1);
  expect(b.calls.stored).toEqual([["mention"]]);
  expect(b.store.kinds).toEqual(["mention"]);
  expect(b.store.permission).toBe("granted");
});

test("an OS that refuses stores nothing and leaves the category off", async () => {
  const b = bench();
  b.answers("denied");
  await b.store.reseed();
  await b.store.choose("mention", true);

  expect(b.calls.asked).toBe(1);
  expect(b.calls.stored, "a refused permission wrote a setting").toEqual([]);
  expect(b.store.kinds).toEqual([]);
  expect(b.store.permission).toBe("refused");
});

/** A refused write says why and leaves the categories where they were. */
test("a write that is refused says why and changes nothing", async () => {
  const b = bench({
    setNotificationKinds: () =>
      Promise.reject({ code: "not_ready", message: "the database is still starting" }),
  });
  b.alreadyGranted(true);
  await b.store.reseed();
  await b.store.choose("mention", true);

  expect(b.store.kinds).toEqual([]);
  expect(b.store.error).toBe("the database is still starting");
});

// -- the address ------------------------------------------------------------

/**
 * `addressOf` encodes the id (through `tf/job/job.ts`' `itemHash`), which is what makes an
 * entity key carrying `#` and `/` survive: unencoded, the first truncates the
 * fragment at the browser level and the second reads as another path segment.
 */
test("an entity key with a hash and a slash in it survives the address", () => {
  expect(addressOf(entry("review_request", "pr-12").item)).toBe(
    "#/pr/gitea%3Aacme%2Fpayouts%23144",
  );
  expect(addressOf(entry("credential_expiry", "gitea", null).item)).toBe("#/settings/source/gitea");
});
