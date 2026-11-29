/**
 * A password source's Passwords section (ADR-0056): where a source marks no
 * field protected it says every value is mirrored and searched (Fable's
 * ruling while Björn was away, 2026-11-22); the code keys' table starts with
 * the server's own field and counts each format the sync found.
 */
import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, test } from "vitest";

import type { Offers } from "../../ipc/passwords";
import TfPasswordsSection from "./TfPasswordsSection.svelte";

/** Pleasant's declaration: its own field first, then the four KeePass plugins' (`knobas_source_pleasant::otp::formats`). */
const OFFERS: Offers = {
  one_time_codes: true, expiry: true, usage_comments: true, audit_log: true, history: null, attachments: true, access_requests: false,
  marks_protected_fields: false, writes: ["set_password"],
  otp_formats: [
    { id: "pleasant", keeper: "The server's own", field: "TOTPSecret", form: "The key in Base32, on the entry" },
    { id: "keepass", keeper: "KeePass 2.47+, built in", field: "TimeOtp-Secret-Base32", form: "The key in Base32" },
    { id: "tray_totp", keeper: "KeeTrayTOTP", field: "TOTP Seed, TOTP Settings", form: "Key and settings in two fields" },
    { id: "keeotp", keeper: "KeeOtp", field: "otp", form: "key=…&step=30&size=6" },
    { id: "otpauth", keeper: "KeePassXC style", field: "otp", form: "An otpauth:// link" },
  ],
};

/** A second filler (#2670): an external vault that keeps its keys in one place of its own, named in no word of Pleasant's. */
const VAULT: Offers = {
  one_time_codes: true, expiry: false, usage_comments: false, audit_log: true, history: null, attachments: false, access_requests: false,
  marks_protected_fields: false, writes: ["edit_entry", "set_password"],
  otp_formats: [{ id: "harbour_totp", keeper: "The vault's own", field: "totp", form: "The key in Base32, beside the entry" }],
};

let target: HTMLElement;
let app: ReturnType<typeof mount> | null = null;

beforeEach(() => {
  target = document.createElement("div");
  document.body.appendChild(target);
});

afterEach(() => {
  if (app) unmount(app);
  app = null;
  target.remove();
});

async function open(offers: Offers, formats: [string, number][] = [["pleasant", 2], ["tray_totp", 1]], name = "Team passwords"): Promise<void> {
  app = mount(TfPasswordsSection, {
    target,
    props: { sourceId: "pw", name, account: "mara", offers, synced: true, facts: async () => ({ entries: 20, folders: 31, formats }) },
  });
  for (let i = 0; i < 4; i++) await Promise.resolve();
  flushSync();
}

test("a source that marks no field protected says every value rests in the mirror and is searched", async () => {
  await open(OFFERS);
  expect(target.querySelector("h2")?.textContent).toBe("Secrets");
  expect(target.querySelector(".tf-stg-p")?.textContent?.replace(/\s+/g, " ")).toContain("What Team passwords offers the Secrets page.");
  expect(target.querySelector(".tf-pw-fieldsnote")?.textContent?.replace(/\s+/g, " ")).toContain("so knobas cannot tell a PIN from a port number");
  unmount(app!);
  app = null;
  await open({ ...OFFERS, marks_protected_fields: true });
  expect(target.querySelector(".tf-pw-fieldsnote")).toBeNull();
});

test("the code keys' table starts with the server's own field and counts what the sync found", async () => {
  await open(OFFERS);
  const rows = [...target.querySelectorAll(".tf-pw-formats tbody tr")].map((tr) => [...tr.querySelectorAll("td")].map((td) => td.textContent?.trim()));
  expect(rows[0]?.slice(0, 2)).toEqual(["The server's own", "TOTPSecret"]);
  expect(target.querySelectorAll(".tf-pw-formats tr.tf-pw-found")).toHaveLength(2);
});

const tableRows = () => [...target.querySelectorAll(".tf-pw-formats tbody tr")].map((tr) => [...tr.querySelectorAll("td")].map((td) => td.textContent?.trim()));

test("Pleasant's table lists the five places its adapter declares, in its order", async () => {
  await open(OFFERS);
  expect(tableRows().map((r) => r[0])).toEqual(["The server's own", "KeePass 2.47+, built in", "KeeTrayTOTP", "KeeOtp", "KeePassXC style"]);
  expect(tableRows()[2]).toEqual(["KeeTrayTOTP", "TOTP Seed, TOTP Settings", "Key and settings in two fields", "1 entry"]);
});

test("a second filler's table lists the place it declares and counts its codes, with no word of Pleasant's or KeePass's", async () => {
  await open(VAULT, [["harbour_totp", 1]], "Harbour vault");
  expect(tableRows()).toEqual([["The vault's own", "totp", "The key in Base32, beside the entry", "1 entry"]]);
  const said = target.textContent?.replace(/\s+/g, " ") ?? "";
  expect(said).not.toMatch(/KeePass|TOTPSecret|plugin/);
  expect(said).toContain("1 entry has a code.");
});
