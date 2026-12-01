/**
 * A view drawn from the mirror offers no write until the source answers (#2738): a write the adapter draws enabled says
 * it waits, wherever the view offers it, a table's rows included (#2748), and a reason the adapter gave stands.
 */
import { expect, test } from "vitest";

import type { SourceView, ViewAction } from "../../ipc/entity";
import { FROM_SYNC, fromSync } from "./from-sync";

const act = (label: string, disabled: string | null = null): ViewAction => ({
  write_op: "source_action",
  label,
  fields: [],
  confirm: null,
  primary: false,
  danger: false,
  entity: null,
  values: {},
  disabled,
  with_settings: false,
  line_comments: "none",
});

test("every write a view drawn from the mirror offers waits for the source, and the adapter's own reason stands", () => {
  const view: SourceView = {
    actions: [act("Toolbar")],
    sections: [
      {
        id: "page",
        title: "Yard",
        count: null,
        deferred: false,
        blocks: [
          { type: "page_head", crumbs: [], title: "Yard", chip: null, tone: null, sub: null, facts: [], actions: [act("Recover"), act("Abort", "Not while it runs.")] },
          { type: "actions", actions: [act("Start channel")] },
          {
            type: "table",
            columns: [],
            rows: [
              { key: "a", cells: [], path: null, actions: [act("Pause"), act("Retry…", "Only a failed one.")] },
              { key: "b", cells: [], path: null },
            ],
            empty: "",
            no_match: null,
          },
          { type: "text", text: "x", markdown: false },
        ],
      },
    ],
  };
  const reasons = (actions: ViewAction[]) => actions.map((one) => [one.label, one.disabled]);
  const drawn = fromSync(view);
  expect(reasons(drawn.actions)).toEqual([["Toolbar", FROM_SYNC]]);
  const [head, actions, table, text] = drawn.sections[0]!.blocks;
  expect(head?.type === "page_head" && reasons(head.actions)).toEqual([
    ["Recover", FROM_SYNC],
    ["Abort", "Not while it runs."],
  ]);
  expect(actions?.type === "actions" && reasons(actions.actions)).toEqual([["Start channel", FROM_SYNC]]);
  expect(table?.type === "table" && reasons(table.rows[0]!.actions!)).toEqual([
    ["Pause", FROM_SYNC],
    ["Retry…", "Only a failed one."],
  ]);
  expect(table?.type === "table" && table.rows[1]).toEqual({ key: "b", cells: [], path: null });
  expect(text).toEqual({ type: "text", text: "x", markdown: false });
});

test("a table drawn from the mirror says no row matches without claiming the source searched: its no-match line waits for the source (#2770)", () => {
  const table = { type: "table" as const, columns: [], rows: [], empty: "No transfers.", no_match: "Searched every transfer of the last 30 minutes: none matches." };
  const view: SourceView = { actions: [], sections: [{ id: "page", title: "Yard", count: null, deferred: false, blocks: [table] }] };
  const [drawn] = fromSync(view).sections[0]!.blocks;
  expect(drawn?.type === "table" && [drawn.no_match, drawn.empty]).toEqual([null, "No transfers."]);
  expect(table.no_match, "the answer itself is untouched").toBe("Searched every transfer of the last 30 minutes: none matches.");
});

test("a write a note offers, and one inside an arrangement, waits for the source too (#2731)", () => {
  const view: SourceView = {
    actions: [],
    sections: [
      {
        id: "page",
        title: "Lanes",
        count: null,
        deferred: false,
        blocks: [
          {
            type: "side_panel",
            width: null,
            panel: { type: "note", text: "The gate is open.", tone: "info", actions: [act("Close the gate…")] },
            main: {
              type: "stack",
              blocks: [{ type: "columns", columns: [{ width: null, block: { type: "actions", actions: [act("Start lane"), act("Stop lane", "Not while it runs.")] } }] }],
            },
          },
        ],
      },
    ],
  };
  // Every action the drawn view holds, wherever it stands, in the order written.
  const offered: string[] = [];
  JSON.parse(JSON.stringify(fromSync(view)), (_, value: unknown) => {
    const one = value as Partial<ViewAction> | null;
    if (typeof one?.write_op === "string") offered.push(`${one.label}: ${JSON.stringify(one.disabled)}`);
    return value;
  });
  expect(offered).toEqual([
    `Close the gate…: "${FROM_SYNC}"`,
    `Start lane: "${FROM_SYNC}"`,
    'Stop lane: "Not while it runs."',
  ]);
});
