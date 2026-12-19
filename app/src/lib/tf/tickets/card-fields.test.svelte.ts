/** A card's field edits and what the credential refuses of them (#2712: asked again after a credential is saved). */
import { expect, test, vi } from "vitest";

import type { MiniBoardCard, RefusedWrite, WriteAsk } from "../../ipc/entity";
import { credentialSaved } from "../../shell/credential-saved.svelte";
import { createCardFields } from "./card-fields.svelte";
import { waitFor } from "../../shell/test-wait";

const CARD = { entity_id: "jira:PAY-1", source_id: "jira" } as MiniBoardCard;

test("a saved credential asks a card's edit refusals again on its next menu (#2712)", async () => {
  let reason: string | null = "This Jira user cannot edit PAY-1";
  const refused = vi.fn(async (asks: WriteAsk[]) => (reason === null ? [] : asks.map((ask) => ({ ...ask, reason: reason! }))));
  const fields = createCardFields({
    cardOf: () => CARD,
    sourceName: () => "Tidewater Jira",
    edits: () => true,
    openPicker: () => {},
    refused,
    fields: { ticketFields: async () => ({ fields: [] }), fieldOptions: async () => null },
  });
  fields.ask(CARD.entity_id);
  await waitFor(() => expect(fields.why(CARD, "assignee")).toBe(reason));
  fields.ask(CARD.entity_id);
  expect(refused, "once while the credential stands").toHaveBeenCalledTimes(1);

  reason = null;
  credentialSaved();
  fields.ask(CARD.entity_id);
  expect(refused).toHaveBeenCalledTimes(2);
  await waitFor(() => expect(fields.why(CARD, "assignee")).toBeNull());
});

test("edit refusals asked before a credential was saved and answered after the new ones land nothing (#2712)", async () => {
  const pending: ((answer: RefusedWrite[]) => void)[] = [];
  const asks: WriteAsk[][] = [];
  const read = vi.fn((sent: WriteAsk[]) => {
    asks.push(sent);
    return new Promise<RefusedWrite[]>((done) => pending.push(done));
  });
  const fields = createCardFields({
    cardOf: () => CARD,
    sourceName: () => "Tidewater Jira",
    edits: () => true,
    openPicker: () => {},
    refused: read,
    fields: { ticketFields: async () => ({ fields: [] }), fieldOptions: async () => null },
  });
  fields.ask(CARD.entity_id);
  credentialSaved();
  fields.ask(CARD.entity_id);
  expect(read).toHaveBeenCalledTimes(2);
  pending[1]!([]);
  await waitFor(() => expect(fields.why(CARD, "assignee")).toBeNull());
  pending[0]!(asks[0]!.map((ask) => ({ ...ask, reason: "No account" })));
  await Promise.resolve();
  await Promise.resolve();
  expect(fields.why(CARD, "assignee"), "the old credential's late answer").toBeNull();
});
