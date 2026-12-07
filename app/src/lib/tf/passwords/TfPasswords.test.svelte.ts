import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import type { AttachmentAnswer, Held, PwEntry, PwRow, ReadAnswer, SecretRef, WriteAnswer } from "../../ipc/passwords";
import TfPasswords from "./TfPasswords.svelte";
import { forgetHeld } from "./held.svelte";
import { forgetComment, type PasswordPorts } from "./ports";
import { resetClip } from "./clip.svelte";
import { siteStore } from "../site/site.svelte";
import type { SiteSetting } from "../../ipc/site";

/** The password source's site, as Settings holds it (ux30): it opens inside and signs in with the source's credential. */
const SITE: SiteSetting = {
  source: "pw", open_inside: true, base: "https://pw.example:10001", own: "https://pw.example:10001", allowed: [], suggested: [],
  kept_since: null, offered: true, persists: true, sign_in_user: null, own_sign_in: { user: "mara.lindqvist", on: true }, confined: true,
};

const offers = { one_time_codes: true, expiry: true, usage_comments: true, audit_log: true, history: null, attachments: false, access_requests: false, marks_protected_fields: false, writes: [], otp_formats: [] };

function row(id: string, folder: string, title: string, flags = 0): PwRow {
  return [id, 0, folder, title, `${title.split(" ")[0]}_user`, null, "2026-08-30T10:22:00Z", flags, null, []];
}

function held(down: string | null = null): Held {
  return {
    sources: [{ id: "pw", name: "Team passwords", account: "mara.lindqvist", by_hand: true, synced_at: "2026-11-22T10:22:00Z", down_at: down, never_synced: false, offers, skipped_root: "pw:root", adapter_name: "Pleasant Password Server", web: { entry: true, folder: true } }],
    folders: [
      { id: "pw:pay", source: 0, parent: null, name: "Payments", comment_read: true, can_add: true },
      { id: "pw:agents", source: 0, parent: "pw:pay", name: "Agents", comment_read: false, can_add: true },
      { id: "pw:plat", source: 0, parent: null, name: "Platform", comment_read: false, can_add: true },
    ],
    entries: [
      row("pw:payout", "pw:pay", "payout db", 4 | 1),
      ...Array.from({ length: 8 }, (_, i) => row(`pw:a${i}`, "pw:agents", `agent ${i}`)),
      row("pw:graf", "pw:plat", "grafana"),
    ],
    recent: [],
  };
}

function record(id: string, over: Partial<PwEntry> = {}): PwEntry {
  return {
    id, source: "pw", title: id === "pw:payout" ? "payout db" : id, username: "payout_user", address: "https://pay.example", folder: id === "pw:payout" ? "pw:pay" : "pw:plat",
    notes: "Rotated quarterly.", fields: [{ name: "Port", value: "5432" }, { name: "Recovery PIN", value: null }],
    otp: id === "pw:payout" ? { format: "keepass", digits: 6, period: 30, algorithm: "SHA1" } : null,
    expires: null, changed: "2026-08-30T10:22:00Z", changed_by: "Priya Nair",
    comment: { read: id === "pw:payout", modify: false }, approval: { state: "none" }, attachments: { state: "none" }, can_read: true, can_modify: false,
    ...over,
  };
}

let target: HTMLElement;
let app: ReturnType<typeof mount> | null = null;

function ports(over: Partial<PasswordPorts> = {}, view: Held = held()): PasswordPorts & { calls: { copy: [string, SecretRef, string | null][] } } {
  const calls = { copy: [] as [string, SecretRef, string | null][] };
  return {
    calls,
    held: vi.fn(async () => view),
    entry: vi.fn(async (id: string) => record(id)),
    show: vi.fn(async (): Promise<ReadAnswer> => ({ kind: "shown", value: "Tq8#mV", read_at: "2026-11-22T10:23:07Z", until: new Date(Date.now() + 30_000).toISOString() })),
    copy: vi.fn(async (id: string, which: SecretRef, comment: string | null): Promise<ReadAnswer> => {
      calls.copy.push([id, which, comment]);
      return { kind: "copied", read_at: "2026-11-22T10:23:07Z", until: new Date(Date.now() + 30_000).toISOString() };
    }),
    hide: vi.fn(async () => {}),
    code: vi.fn(async () => ({ kind: "code" as const, code: "482913", digits: 6, period: 30, left_ms: 12_000 })),
    copyCode: vi.fn(async () => ({ kind: "code" as const, code: "482913", digits: 6, period: 30, left_ms: 12_000 })),
    copyPlain: vi.fn(async () => {}),
    openExternal: vi.fn(async () => {}),
    write: vi.fn(async (): Promise<WriteAnswer> => ({ kind: "written", entity_id: "pw:graf", path_unread: false })),
    copySecret: vi.fn(async () => {}),
    attachment: vi.fn(async (): Promise<AttachmentAnswer> => ({ kind: "read", name: "wg-hub.conf", size: 21, data: btoa("[Interface]\nPort = 1"), text: "[Interface]\nPort = 1" })),
    saveAttachment: vi.fn(async () => "/home/mara/Downloads/wg-hub.conf"),
    webLink: vi.fn(async (_source: string, item: string | null) => ({ url: `https://pw.example:10001/web?item=${item ?? ""}`, at: item === null ? ("home" as const) : ("entry" as const) })),
    openWeb: vi.fn(() => {}),
    ...over,
  };
}

async function settle(): Promise<void> {
  for (let i = 0; i < 6; i++) {
    await Promise.resolve();
    await new Promise((r) => setTimeout(r, 0));
    flushSync();
  }
}

async function open(p: PasswordPorts, rest: string[] = [], timedTicket: string | null = null): Promise<void> {
  app = mount(TfPasswords, { target, props: { ready: true, rest, ports: p, timedTicket } });
  await settle();
}

/** The button `label` in the entry's row named `field`. */
const inRow = (field: string, label: string) =>
  [...target.querySelectorAll<HTMLElement>(".tf-pw-entry .tf-pw-f")]
    .find((row) => row.querySelector(".tf-pw-fl")?.textContent?.trim() === field)!
    .querySelector<HTMLButtonElement>(`button[class*="tf-btn"]:is(${["Show", "Hide"].includes(label) ? ":first-of-type" : ":nth-of-type(2), :only-of-type"})`)!;
const button = (label: string) => [...target.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent?.trim().startsWith(label))!;

beforeEach(() => {
  target = document.createElement("div");
  document.body.appendChild(target);
  forgetHeld();
  forgetComment();
  resetClip();
  siteStore.hold([SITE]);
});

afterEach(() => {
  if (app) unmount(app);
  app = null;
  target.remove();
  siteStore.hold([]);
});

test("copying a password in a comment-required folder asks first, pre-filled with the timed ticket, and Enter sends it", async () => {
  const p = ports();
  await open(p, ["entry", "pw:payout"], "PAY-231");
  expect(target.querySelector(".tf-pw-f .tf-pw-fh")?.textContent).toContain("Asks for a usage comment first: Payments requires one.");
  inRow("Password", "Copy").click();
  await settle();
  expect(p.copy).not.toHaveBeenCalled();
  const input = target.querySelector<HTMLInputElement>(".tf-pw-ask input")!;
  expect(input.value).toBe("PAY-231");
  expect(target.querySelector(".tf-pw-ask p")?.textContent).toContain("Payments requires one for every read. The password manager keeps it in its log, under mara.lindqvist.");
  input.form!.requestSubmit();
  await settle();
  expect(p.calls.copy).toEqual([["pw:payout", { kind: "password" }, "PAY-231"]]);
  // The next prompt starts with the comment last sent.
  expect(target.querySelector(".tf-pw-f .tf-pw-fh")?.textContent).toContain("On the clipboard. It clears in");
  expect(target.querySelector(".tf-pw-f .tf-pw-fh")?.textContent).toContain("recorded it under mara.lindqvist, with your comment.");
});

/** A source that performs the three writes, and an entry the account may change. */
function writable(down: string | null = null): Held {
  const view = held(down);
  view.sources[0] = { ...view.sources[0]!, offers: { ...offers, writes: ["create_entry", "edit_entry", "set_password"] } };
  return view;
}

test("Change password… sends the new value once, with a comment where the entry asks one, and opens the entry again", async () => {
  const p = ports({ entry: vi.fn(async (id: string) => record(id, { can_modify: true, comment: { read: true, modify: true } })) }, writable());
  await open(p, ["entry", "pw:graf"], "PLAT-7");
  button("Change password…").click();
  await settle();
  const dialog = target.ownerDocument.querySelector<HTMLFormElement>(".tf-pw-form")!;
  const value = dialog.querySelector<HTMLInputElement>("#tf-pw-new")!;
  // It starts with a generated password.
  expect(value.value.length).toBeGreaterThanOrEqual(16);
  expect(dialog.querySelector<HTMLInputElement>("#tf-pw-comment")!.value).toBe("PLAT-7");
  expect(target.ownerDocument.body.textContent).toContain("It does not change it at pay.example");
  value.value = "n3w-Secret";
  value.dispatchEvent(new Event("input", { bubbles: true }));
  dialog.requestSubmit();
  await settle();
  expect(p.write).toHaveBeenCalledTimes(1);
  expect(p.write).toHaveBeenCalledWith({ write: "set_password", entity: "pw:graf", password: "n3w-Secret", comment: "PLAT-7", listed_in: "pw:plat" });
  expect(target.ownerDocument.querySelector(".tf-pw-form")).toBeNull();
});

test("a write the source does not answer keeps the dialog and what was typed, and says nothing was saved", async () => {
  const p = ports({ write: vi.fn(async (): Promise<WriteAnswer> => ({ kind: "unreachable", message: "unreachable" })) }, writable());
  await open(p, ["in", "pw:plat"]);
  window.dispatchEvent(new KeyboardEvent("keydown", { key: "n", bubbles: true }));
  await settle();
  const dialog = target.ownerDocument.querySelector<HTMLFormElement>(".tf-pw-form")!;
  expect(dialog.querySelector<HTMLSelectElement>("#tf-pw-folder")!.value).toBe("pw:plat");
  const title = dialog.querySelector<HTMLInputElement>("#tf-pw-title")!;
  title.value = "loki";
  title.dispatchEvent(new Event("input", { bubbles: true }));
  dialog.requestSubmit();
  await settle();
  expect(p.write).toHaveBeenCalledTimes(1);
  expect(target.ownerDocument.querySelector(".tf-pw-form #tf-pw-title")).not.toBeNull();
  expect(target.ownerDocument.querySelector<HTMLInputElement>("#tf-pw-title")!.value).toBe("loki");
  expect(target.ownerDocument.body.textContent).toContain("Team passwords does not answer, so nothing was saved.");
});
