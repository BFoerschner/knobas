/**
 * A page's writes are drawn disabled until knobas sends them (#2726): a write the adapter draws enabled says why it
 * cannot be taken yet, wherever the view offers it, and a reason the adapter gave stands.
 */
import { expect, test } from "vitest";

import type { SourceView, ViewAction } from "../../ipc/entity";
import { FROM_SYNC, fromSync, NOT_SENT, unsent } from "./unsent";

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

test("every write a page's view offers is drawn disabled, and the adapter's own reason stands", () => {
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
          { type: "text", text: "x", markdown: false },
        ],
      },
    ],
  };
  const reasons = (actions: ViewAction[]) => actions.map((one) => [one.label, one.disabled]);
  const held = unsent(view);
  expect(reasons(held.actions)).toEqual([["Toolbar", NOT_SENT]]);
  const [head, actions, text] = held.sections[0]!.blocks;
  expect(head?.type === "page_head" && reasons(head.actions)).toEqual([
    ["Recover", NOT_SENT],
    ["Abort", "Not while it runs."],
  ]);
  expect(actions?.type === "actions" && reasons(actions.actions)).toEqual([["Start channel", NOT_SENT]]);
  expect(text).toEqual({ type: "text", text: "x", markdown: false });

  // Drawn from the mirror (#2738): every write waits for the source's answer, before it waits to be sent.
  const drawn = unsent(fromSync(view));
  const [drawnHead, drawnActions] = drawn.sections[0]!.blocks;
  expect(reasons(drawn.actions)).toEqual([["Toolbar", FROM_SYNC]]);
  expect(drawnHead?.type === "page_head" && reasons(drawnHead.actions)).toEqual([
    ["Recover", FROM_SYNC],
    ["Abort", "Not while it runs."],
  ]);
  expect(drawnActions?.type === "actions" && reasons(drawnActions.actions)).toEqual([["Start channel", FROM_SYNC]]);
});
