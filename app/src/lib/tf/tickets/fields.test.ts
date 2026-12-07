import { afterEach, expect, test, vi } from "vitest";

import type { FieldOptions, TicketField, TicketFields } from "../../ipc/entity";
import { askOptions, forgetFields, type FieldsPort } from "./fields.svelte";

afterEach(() => forgetFields());

const ASSIGNEE: TicketField = {
  id: "assignee",
  label: "Assignee",
  kind: { type: "search", scope: "PAY", person: true },
  value: "mara",
  shown: "Mara Lindqvist",
  required: false,
};
const LABELS: TicketField = {
  id: "labels",
  label: "Labels",
  kind: { type: "labels", scope: null, create: true },
  value: [],
  required: false,
};
const FIELDS: TicketFields = { fields: [ASSIGNEE, LABELS] };

const PEOPLE: FieldOptions = {
  options: [
    { value: "mara", label: "Mara Lindqvist", hint: "mara" },
    { value: "ben", label: "Ben Okafor", hint: "ben" },
  ],
  complete: true,
};

/** A port recording what it was asked, answering from `fields` and `people`. */
function port(fields: TicketFields | null = FIELDS, people: (typed: string) => FieldOptions | null = () => PEOPLE) {
  const asked: string[] = [];
  const recorded: FieldsPort = {
    ticketFields: vi.fn(async (entityId: string, behind: boolean) => {
      asked.push(`fields ${entityId}${behind ? " behind" : ""}`);
      return fields;
    }),
    fieldOptions: vi.fn(async (entityId: string, field: string, typed: string) => {
      asked.push(`options ${entityId} ${field} ${typed}`);
      return people(typed);
    }),
  };
  return { port: recorded, asked };
}

test("a typed search adds what the list lacked at its end, and moves nothing drawn", async () => {
  const { port: p } = port(FIELDS, (typed) =>
    typed === ""
      ? { options: PEOPLE.options, complete: false }
      : { options: [{ value: "aleks", label: "Aleksander Nowak", hint: "anowak" }, PEOPLE.options[0]!], complete: true },
  );
  const first = await askOptions("jira:PAY-231", ASSIGNEE, "", p);
  expect(first.complete).toBe(false);
  const after = await askOptions("jira:PAY-231", ASSIGNEE, "ak", p);
  expect(after.options.map((o) => o.value)).toEqual(["mara", "ben", "aleks"]);
  expect(after.complete, "a typed answer says nothing of the whole list").toBe(false);
});
