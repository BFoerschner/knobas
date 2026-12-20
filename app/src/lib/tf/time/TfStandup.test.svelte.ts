/**
 * *Create ticket* on an action item (#829, #3154): the dialog over the
 * standup's own command. The bridge is injected; what the backend files is
 * `crates/knobas-app/tests/it/protocol.rs`'s.
 */
import { flushSync, mount, unmount, type ComponentProps } from "svelte";
import { afterEach, beforeEach, expect, test } from "vitest";

import type { Project } from "../../ipc/entity";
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

function open(createActionItemTicket: Ports["createActionItemTicket"] & {}) {
  const ports: Ports = {
    standupDigest: () => Promise.resolve({ yesterday_day: "2026-08-20", yesterday: [], today: [], blockers: [], infrastructure: [] }),
    standupProtocol: (day) =>
      Promise.resolve({ day, note_id: "note:p", page_title: day, publication: null, owed_tickets: [], changed_since: false, page_moved: false, again: null }),
    getNote: () =>
      Promise.resolve({ note: { id: "note:p", title: "Standup 2026-08-21", body_md: BODY, created_at: "", updated_at: "" }, refs: [], links: [] }),
    standupPublishTarget: () => Promise.resolve(null),
    createActionItemTicket,
    entityBriefs: () => Promise.resolve([]),
    listProjects: () => Promise.resolve([{ source_id: "jira", key: "OPS", name: "Operations" }] as Project[]),
    listSources: () => Promise.resolve([]),
    listAdapters: () => Promise.resolve([]),
    refusedWrites: () => Promise.resolve([]),
    follower: { follow: () => () => {} },
    listen: () => Promise.resolve(() => {}),
  };
  view = mount(TfStandup, { target, props: { now: () => new Date(2026, 7, 21, 9, 30), layers: createLayers(), ports } });
}

const dialog = () => document.querySelector(".tf-dialog");
const button = (within: ParentNode, name: string) => [...within.querySelectorAll("button")].find((b) => b.textContent?.trim() === name);
const project = () => dialog()!.querySelector<HTMLSelectElement>("select[aria-label='Project the ticket goes in']")!;
const type = () => dialog()!.querySelector<HTMLInputElement>("input[aria-label='Ticket type']")!;

/** *Create ticket…* on the action item, Operations and *Bug* picked, then *Create ticket*. */
async function file() {
  (await waitFor(() => {
    const found = button(target, "Create ticket…");
    expect(found).toBeDefined();
    return found!;
  })).click();
  await waitFor(() => expect(project().options).toHaveLength(2));
  project().value = "jira:OPS";
  project().dispatchEvent(new Event("change", { bubbles: true }));
  type().value = "Bug";
  type().dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
  button(dialog()!, "Create ticket")!.click();
}

test("an action item's ticket the queue refuses leaves the dialog open with its project and type", async () => {
  open(() => Promise.reject({ code: "invalid", message: "jira offers no create_ticket", source_id: null }));
  await file();
  await waitFor(() => expect(target.querySelector("[role=alert]")?.textContent).toBe("jira offers no create_ticket"));
  // The press can be made again once the dialog has heard the refusal.
  await waitFor(() => expect(button(dialog()!, "Create ticket")!.disabled).toBe(false));
  expect(project().value).toBe("jira:OPS");
  expect(type().value).toBe("Bug");
});

test("an action item's queued ticket closes the dialog", async () => {
  open((_note, _project, _type, title) =>
    Promise.resolve({ write_id: 9, title, state: "pending", may_have_landed: false, detail: null, ticket_entity_id: null, linked: false }),
  );
  await file();
  await waitFor(() => expect(dialog()).toBeNull());
  expect(toasts.items.map((toast) => toast.text)).toEqual(["Ticket queued: Decide the manual-review SLA"]);
});
