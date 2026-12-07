/**
 * The saved web sign-in (ADR-0050, decisions §13 (b), ux29): Settings' *Saved sign-in* row and its dialog, and the
 * site bar's *Fill sign-in* and what it says after a fill.
 */
import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, beforeEach, expect, test } from "vitest";

import type { SiteAsked, SiteSetting } from "../../ipc/site";
import { createSiteStore, type SiteStore } from "./site.svelte";
import TfSiteSection, { type SiteSectionPorts } from "./TfSiteSection.svelte";

let target: HTMLElement;
let view: ReturnType<typeof mount> | undefined;
let store: SiteStore;
let calls: string[];

const SETTING: SiteSetting = {
  source: "wiki",
  open_inside: true,
  base: "https://wiki.example",
  own: "https://wiki.example",
  allowed: [],
  suggested: [],
  kept_since: null,
  offered: true,
  persists: true,
  sign_in_user: null,
  own_sign_in: null,
  confined: false,
};

const done: SiteAsked = { done: true, asks: null };

const ports: SiteSectionPorts = {
  setOpenInside: () => Promise.resolve(SETTING),
  allow: () => Promise.resolve(SETTING),
  disallow: () => Promise.resolve(SETTING),
  forget: () => Promise.resolve(done),
  saveSignIn: (id, username, password) => {
    calls.push(`save ${id} ${username} ${password}`);
    return Promise.resolve({ ...SETTING, sign_in_user: username });
  },
  removeSignIn: (id) => {
    calls.push(`remove ${id}`);
    return Promise.resolve({ ...SETTING, sign_in_user: null, own_sign_in: store.settings.get(id)?.own_sign_in ?? null });
  },
  ownSignIn: (id, on) => {
    calls.push(`own ${id} ${on}`);
    return Promise.resolve({ ...SETTING, own_sign_in: { user: "mara", on } });
  },
};

beforeEach(() => {
  target = document.createElement("div");
  document.body.append(target);
  store = createSiteStore();
  store.hold([SETTING]);
  calls = [];
});

afterEach(() => {
  if (view) unmount(view);
  view = undefined;
  target.remove();
  document.body.replaceChildren();
});

const button = (label: string) => [...document.querySelectorAll("button")].find((el) => el.textContent?.trim() === label);

function section() {
  view = mount(TfSiteSection, { target, props: { source: "wiki", name: "Wiki", ports, store } });
  flushSync();
}

function type(input: HTMLInputElement, value: string) {
  input.value = value;
  input.dispatchEvent(new Event("input", { bubbles: true }));
}

test("Settings saves a sign-in from the dialog, then names it and never shows the password", async () => {
  section();
  const row = [...target.querySelectorAll(".tf-stg-row")].find((el) => el.textContent?.includes("Saved sign-in"));
  expect(row?.textContent).toContain("None");
  button("Save one…")!.click();
  flushSync();
  const user = document.querySelector<HTMLInputElement>("#tf-site-signin-user")!;
  const pass = document.querySelector<HTMLInputElement>("#tf-site-signin-pass")!;
  expect(pass.type).toBe("password");
  const save = button("Save sign-in")!;
  expect(save.disabled).toBe(true);
  type(user, " knobas ");
  type(pass, "s3cr3t");
  flushSync();
  expect(save.disabled).toBe(false);
  document.querySelector<HTMLFormElement>("#tf-site-signin")!.requestSubmit();
  await tick();
  await tick();
  flushSync();
  expect(calls).toEqual(["save wiki knobas s3cr3t"]);
  expect(document.querySelector("#tf-site-signin-pass")).toBeNull();
  expect(target.textContent).toContain("Saved for knobas, never shown");
  expect(document.body.innerHTML).not.toContain("s3cr3t");
});
