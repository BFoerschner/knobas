/**
 * The boot screen while a start counts what it does: an adapter's changed declarations read the stored items again
 * (#2980), and the pending migrations are applied (#3004). A setup nobody can count walks, and a step that is not known
 * to take a while draws no bar.
 */
import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import type { DbState } from "../ipc/app";
import Booting from "./Booting.svelte";

let target: HTMLElement;
let view: ReturnType<typeof mount> | null = null;

beforeEach(() => {
  target = document.createElement("div");
  document.body.appendChild(target);
});

afterEach(() => {
  if (view) unmount(view);
  view = null;
  target.remove();
  vi.useRealTimers();
});

const shown = $state<{ db: DbState }>({ db: { state: "starting", detail: null } });

function boot(db: DbState) {
  shown.db = db;
  view = mount(Booting, {
    target,
    props: {
      get db() {
        return shown.db;
      },
      version: "3.4.0",
      demo: false,
      onretry: () => {},
    },
  });
  flushSync();
}

/** The next state, as an event brings it. */
function then(db: DbState) {
  shown.db = db;
  flushSync();
}

function pass(ms: number) {
  vi.advanceTimersByTime(ms);
  flushSync();
}

const bar = () => target.querySelector<HTMLElement>("[role=progressbar]");
const words = () => text(target.querySelector(".tf-prog-n"));
const migrating = (done: number, total: number, name: string): DbState => ({ state: "migrating", progress: { done, total }, name });

const text = (el: Element | null | undefined) => el?.textContent?.replace(/\s+/g, " ").trim() ?? "";

test("a step that counts says why, how far it is, and fills its bar that far", () => {
  boot({
    state: "starting",
    detail: "An adapter was updated. Reading the items again, once.",
    progress: { done: 62_000, total: 148_000 },
  });

  expect(text(target)).toContain("An adapter was updated. Reading the items again, once.");
  expect(text(target)).toContain("62,000 of 148,000 items");
  const bar = target.querySelector<HTMLElement>("[role=progressbar]");
  expect(bar?.getAttribute("aria-valuenow")).toBe("62000");
  expect(bar?.getAttribute("aria-valuemax")).toBe("148000");
  expect(bar?.querySelector<HTMLElement>("i")?.style.width).toBe("41.9%");
});

test("a step that counts nothing draws no count and no bar", () => {
  boot({ state: "starting", detail: "storing the adapters' declarations" });

  expect(text(target)).toBe("Starting the local database storing the adapters' declarations");
  expect(target.querySelector("[role=progressbar]")).toBeNull();
});

test("a first start's setup walks from its first frame, and its track goes on into the migrations' count", () => {
  vi.useFakeTimers();
  boot({ state: "starting", detail: "first run: initialising PostgreSQL", long: true });
  expect(text(target)).toBe("Starting the local database first run: initialising PostgreSQL");
  expect(bar()?.classList.contains("tf-prog-any")).toBe(true);
  expect(bar()?.hasAttribute("aria-valuenow")).toBe(false);

  pass(1500);
  const standing = bar();
  then({ state: "migrating" });
  expect(bar(), "the same track, with no frame without it").toBe(standing);
  then(migrating(0, 115, "init"));
  expect(bar()).toBe(standing);
  expect(bar()?.getAttribute("aria-valuemax")).toBe("115");
  expect(text(target)).toBe("Starting the local database bringing the database up to date 0 of 115 changes");
  then(migrating(57, 115, "the pipeline a run belongs to"));
  expect(words()).toBe("57 of 115 changes");
});

test("migrations draw their bar once they have run 400 ms, and quick ones never do", () => {
  vi.useFakeTimers();
  boot({ state: "migrating" });
  pass(20);
  then(migrating(0, 7, "when an item expired"));
  pass(300);
  then(migrating(1, 7, "a business key is one value"));
  pass(90);
  expect(bar()).toBeNull();
  pass(20);
  expect(bar()?.querySelector<HTMLElement>("i")?.style.width).toBe("14.3%");

  then({ state: "starting", detail: "closing any timer left running" });
  expect(bar(), "the step after them counts nothing").toBeNull();
});

test("a migration that stands is named beside the count, until the next one runs", () => {
  vi.useFakeTimers();
  boot(migrating(2, 7, "the names a run changed"));
  pass(390);
  then(migrating(3, 7, "a business key is one word"));
  pass(390);
  expect(words(), "neither has stood 400 ms").toBe("3 of 7 changes");
  pass(20);
  expect(words()).toBe("3 of 7 changes · now: a business key is one word");
  then(migrating(4, 7, "a kind may be not searchable"));
  expect(words()).toBe("4 of 7 changes");
});

test("a single pending migration walks under its name: it is no share of anything", () => {
  vi.useFakeTimers();
  boot(migrating(0, 1, "what a run was held back for"));
  expect(bar()).toBeNull();
  pass(400);
  expect(bar()?.classList.contains("tf-prog-any")).toBe(true);
  expect(words()).toBe("now: what a run was held back for");
});

test("a start with nothing pending passes through migrating with nothing changed on the screen", () => {
  vi.useFakeTimers();
  boot({ state: "starting", detail: null });
  // Svelte's own anchors are comments: nothing the reader sees.
  const drawn = () => target.innerHTML.replace(/<!--.*?-->/g, "");
  const before = drawn();
  then({ state: "migrating" });
  expect(drawn()).toBe(before);
  pass(5000);
  expect(drawn(), "also where a slow disk or another start's lock holds it there").toBe(before);
});

test("a migration that fails leaves the failure's own words and no bar", () => {
  vi.useFakeTimers();
  boot(migrating(2, 7, "the names a run changed"));
  pass(400);
  expect(bar()).not.toBeNull();
  const message = 'while executing migration 115: relation "ship" already exists';
  then({ state: "failed", message });
  expect(bar()).toBeNull();
  expect(text(target)).toContain("knobas cannot start its database");
  expect(text(target.querySelector(".boot-fail"))).toBe(message);
});
