/**
 * What Standup says when something is refused (#829, #3154, #3157): a toast
 * for a press in one of its dialogs, the line in the Protocol panel where no
 * dialog is open, and both for a save that fails under one. The bridge is injected; what the backend does with the calls
 * is `crates/knobas-app/tests/it/protocol.rs`'s.
 */
import { flushSync, mount, unmount, type ComponentProps } from "svelte";
import { afterEach, beforeEach, expect, test } from "vitest";

import type { Project } from "../../ipc/entity";
import type { SourceSummary } from "../../ipc/sources";
import { waitFor } from "../../shell/test-wait";
import { toasts } from "../../shell/toasts.svelte";
import { createLayers } from "../layers.svelte";
import { forgetEchoes } from "../queued.svelte";
import TfStandup from "./TfStandup.svelte";

type Ports = NonNullable<ComponentProps<typeof TfStandup>["ports"]>;

const BODY = "# Standup 2026-08-21\n\n## Attendees\n\n- Mara Lindqvist\n\n## Notes\n\n## Action items\n\n- [ ] Decide the manual-review SLA\n";

let target: HTMLDivElement;
let view: ReturnType<typeof mount> | null = null;

beforeEach(() => {
  target = document.createElement("div");
  document.body.append(target);
  toasts.items = [];
});

afterEach(() => {
  if (view) unmount(view);
  view = null;
  target.remove();
  forgetEchoes();
});

/** A command that rejects as `invoke` does. */
const refusing = (message: string) => () => Promise.reject({ code: "invalid", message, source_id: null });

function open(over: Ports) {
  const ports: Ports = {
    standupDigest: () => Promise.resolve({ yesterday_day: "2026-08-20", yesterday: [], today: [], blockers: [], infrastructure: [] }),
    standupProtocol: (day) =>
      Promise.resolve({ day, note_id: "note:p", page_title: day, publication: null, owed_tickets: [], changed_since: false, page_moved: false, again: null }),
    getNote: () =>
      Promise.resolve({ note: { id: "note:p", title: "Standup 2026-08-21", body_md: BODY, created_at: "", updated_at: "" }, refs: [], links: [] }),
    standupPublishTarget: () => Promise.resolve(null),
    entityBriefs: () => Promise.resolve([]),
    listProjects: () => Promise.resolve([{ source_id: "jira", key: "OPS", name: "Operations" }] as Project[]),
    listSources: () => Promise.resolve([]),
    listAdapters: () => Promise.resolve([]),
    refusedWrites: () => Promise.resolve([]),
    follower: { follow: () => () => {} },
    listen: () => Promise.resolve(() => {}),
    ...over,
  };
  view = mount(TfStandup, { target, props: { now: () => new Date(2026, 7, 21, 9, 30), layers: createLayers(), ports } });
}

const dialog = () => document.querySelector(".tf-dialog");
const button = (within: ParentNode, name: string) => [...within.querySelectorAll("button")].find((b) => b.textContent?.trim() === name);
const project = () => dialog()!.querySelector<HTMLSelectElement>("select[aria-label='Project the ticket goes in']")!;
const type = () => dialog()!.querySelector<HTMLInputElement>("input[aria-label='Ticket type']")!;

const said = () => toasts.items.map((toast) => [toast.tone, toast.text]);
/** The line at the top of the Protocol panel. */
const line = () => target.querySelector("section[aria-label='Protocol'] [role=alert]")?.textContent ?? null;

/** Press `name` in `within` once it is drawn and can be pressed. */
async function press(within: () => ParentNode | null, name: string) {
  const found = await waitFor(() => {
    const at = button(within()!, name);
    expect(at, name).toBeDefined();
    expect(at!.disabled, name).toBe(false);
    return at!;
  });
  found.click();
  flushSync();
}

/** *Create ticket…* on the action item, Operations and *Bug* picked, then *Create ticket*. */
async function file() {
  await press(() => target, "Create ticket…");
  await waitFor(() => expect(project().options).toHaveLength(2));
  project().value = "jira:OPS";
  project().dispatchEvent(new Event("change", { bubbles: true }));
  type().value = "Bug";
  type().dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
  button(dialog()!, "Create ticket")!.click();
}

test("an action item's ticket the queue refuses is said in one toast, and the dialog stays open with its project and type", async () => {
  open({ createActionItemTicket: refusing("jira offers no create_ticket") });
  await file();
  await waitFor(() => expect(said()).toEqual([["err", "Could not queue the ticket: jira offers no create_ticket"]]));
  expect(line()).toBeNull();
  // The press can be made again once the dialog has heard the refusal.
  await waitFor(() => expect(button(dialog()!, "Create ticket")!.disabled).toBe(false));
  expect(project().value).toBe("jira:OPS");
  expect(type().value).toBe("Bug");
});

test("projects that can't be read are said in a toast, over the dialog that asks for one", async () => {
  open({ listProjects: refusing("the database is not up yet") });
  await press(() => target, "Create ticket…");
  await waitFor(() => expect(said()).toEqual([["err", "Could not read the projects: the database is not up yet"]]));
  expect(dialog()).not.toBeNull();
  expect(line()).toBeNull();
});

test("an action item's queued ticket closes the dialog", async () => {
  open({
    createActionItemTicket: (_note, _project, _type, title) =>
      Promise.resolve({ write_id: 9, title, state: "pending", may_have_landed: false, detail: null, ticket_entity_id: null, linked: false }),
  });
  await file();
  await waitFor(() => expect(dialog()).toBeNull());
  expect(target.querySelector(".tf-su-ai")?.textContent).toContain("Queued");
});

/** *Where do standup protocols go?* open, with the one page the search finds. */
const ASKS: Ports = {
  listSources: () => Promise.resolve([{ id: "wiki", display_name: "Confluence", adapter_kind: "confluence", enabled: true }] as SourceSummary[]),
  listAdapters: (() => Promise.resolve([{ adapter_kind: "confluence", write_ops: ["create_page"] }])) as unknown as Ports["listAdapters"] & {},
  search: (() =>
    Promise.resolve({ groups: [{ hits: [{ entity_id: "wiki:900", kind: "page", source_id: "wiki", title: "Standups", path: null }] }] })) as unknown as Ports["search"] & {},
};
const picked = () => dialog()?.querySelector("button.picked")?.textContent?.trim();

/** *Publish to Confluence…* with no stored target, *Standups* chosen in the dialog, then *Publish*. */
async function publishInDialog() {
  await press(() => target, "Publish to Confluence…");
  await waitFor(() => expect(dialog()).not.toBeNull());
  const parent = dialog()!.querySelector<HTMLInputElement>("input[aria-label='Parent page']")!;
  parent.value = "Stand";
  parent.dispatchEvent(new Event("input", { bubbles: true }));
  await press(dialog, "Standups");
  await press(dialog, "Publish");
}

test("a publish refused in its dialog is said in a toast, and the dialog stays open with the page chosen", async () => {
  const asked: unknown[] = [];
  open({
    ...ASKS,
    saveNote: (() => Promise.resolve({})) as unknown as Ports["saveNote"] & {},
    publishStandupProtocol: (_day, chosen) => (asked.push(chosen), refusing("Confluence offers no create_page")()),
  });
  await publishInDialog();
  await waitFor(() => expect(said()).toEqual([["err", "Could not publish the protocol: Confluence offers no create_page"]]));
  expect(asked).toEqual([{ source_id: "wiki", parent: "wiki:900" }]);
  expect(line()).toBeNull();
  await waitFor(() => expect(button(dialog()!, "Publish")!.disabled).toBe(false));
  expect(picked()).toBe("Standups");
});

test("a save that fails under the dialog's Publish is said in a toast too, keeps its line on the page, and publishes nothing", async () => {
  let published = 0;
  open({ ...ASKS, saveNote: refusing("the disk is full"), publishStandupProtocol: () => ((published += 1), refusing("never asked")()) });
  await publishInDialog();
  await waitFor(() => expect(said()).toEqual([["err", "Could not publish the protocol: the disk is full"]]));
  expect(line()).toBe("the disk is full");
  expect(dialog()).not.toBeNull();
  expect(published).toBe(0);
});

test("with no dialog open a refusal is the line in the Protocol panel, and no toast", async () => {
  open({
    standupPublishTarget: () => Promise.resolve({ source_id: "wiki", parent: "wiki:900" }),
    saveNote: (() => Promise.resolve({})) as unknown as Ports["saveNote"] & {},
    publishStandupProtocol: refusing("Confluence offers no create_page"),
  });
  await press(() => target, "Publish to Confluence");
  await waitFor(() => expect(line()).toBe("Confluence offers no create_page"));
  expect(said()).toEqual([]);
});

test("a protocol that can't be read says so in its panel, and no toast", async () => {
  open({ standupProtocol: refusing("the database is not up yet") });
  await waitFor(() => expect(line()).toBe("the database is not up yet"));
  expect(said()).toEqual([]);
});
