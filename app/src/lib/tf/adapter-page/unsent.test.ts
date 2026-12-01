/**
 * A page's writes that knobas cannot send yet (#2726, #2748): a write with an item to target goes through the write
 * queue (an action that names its item, a table row's action on the row's item); one that would target the page's
 * address waits for #2749 and is drawn disabled saying why. A reason the adapter gave stands.
 */
import { expect, test } from "vitest";

import type { SourceView, TableRow, ViewAction } from "../../ipc/entity";
import { NOT_SENT, unsent } from "./unsent";

const act = (label: string, disabled: string | null = null, entity: string | null = null): ViewAction => ({
  write_op: "source_action",
  label,
  fields: [],
  confirm: null,
  primary: false,
  danger: false,
  entity,
  values: {},
  disabled,
  with_settings: false,
  line_comments: "none",
});

const row = (key: string, actions: ViewAction[], entity?: string): TableRow => ({ key, cells: [], path: null, actions, ...(entity === undefined ? {} : { entity }) });

test("a write with no item to target is drawn disabled, one with an item is left as drawn, and the adapter's reason stands", () => {
  const view: SourceView = {
    actions: [act("Toolbar")],
    sections: [
      {
        id: "page",
        title: "Yard",
        count: null,
        deferred: false,
        blocks: [
          {
            type: "page_head",
            crumbs: [],
            title: "Yard",
            chip: null,
            tone: null,
            sub: null,
            facts: [],
            actions: [act("Recover"), act("Abort", "Not while it runs."), act("Pause", null, "yard:reefer-1")],
          },
          { type: "actions", actions: [act("Start channel")] },
          {
            type: "table",
            columns: [],
            rows: [row("a", [act("Pause")], "yard:a"), row("b", [act("Close", null, "yard:c")]), row("c", [act("Open")])],
            empty: "",
            no_match: null,
          },
          { type: "text", text: "x", markdown: false },
        ],
      },
    ],
  };
  const held = unsent(view);
  const reasons = (actions: readonly ViewAction[]) => actions.map((one) => [one.label, one.disabled]);
  expect(reasons(held.actions)).toEqual([["Toolbar", NOT_SENT]]);
  const [head, actions, table, text] = held.sections[0]!.blocks;
  expect(head?.type === "page_head" && reasons(head.actions)).toEqual([
    ["Recover", NOT_SENT],
    ["Abort", "Not while it runs."],
    ["Pause", null],
  ]);
  expect(actions?.type === "actions" && reasons(actions.actions)).toEqual([["Start channel", NOT_SENT]]);
  expect(table?.type === "table" && table.rows.map((one) => reasons(one.actions ?? []))).toEqual([[["Pause", null]], [["Close", null]], [["Open", NOT_SENT]]]);
  expect(text).toEqual({ type: "text", text: "x", markdown: false });
});
