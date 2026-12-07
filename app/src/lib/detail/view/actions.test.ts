/**
 * What a view's action becomes on the write queue (#667): the payload each
 * declared op is queued as, and the gate that draws an action at all; and
 * for a run (#669), which values the dialog sends.
 */
import { expect, test } from "vitest";

import type { ActionField, Setting, ViewAction } from "../../ipc/entity";
import { actionPayload, changedParameters } from "./actions";

function action(write_op: string, label: string, more: Partial<ViewAction> = {}): ViewAction {
  return {
    write_op,
    label,
    fields: [],
    confirm: null,
    primary: false,
    danger: false,
    disabled: null,
    with_settings: false,
    values: {},
    entity: null,
    line_comments: "none",
    ...more,
  };
}

function field(name: string, kind: ActionField["kind"], more: Partial<ActionField> = {}): ActionField {
  return { name, label: name, kind, value: null, required: false, placeholder: null, ...more };
}

const MERGE = action("merge_pull_request", "Merge…", {
  fields: [
    field(
      "style",
      {
        type: "choice",
        options: [
          { value: "merge", label: "Merge commit" },
          { value: "rebase", label: "Rebase" },
          { value: "squash", label: "Squash" },
        ],
      },
      { required: true },
    ),
  ],
  confirm: "Merge feature/x into main?",
  primary: true,
});

function setting(name: string, value: string, more: Partial<Setting> = {}): Setting {
  return { name, value, inherited: false, secret: false, editable: true, description: null, ...more };
}

test("a merge is queued as MergePullRequest with the style picked", () => {
  for (const style of ["merge", "rebase", "squash"] as const) {
    expect(actionPayload(MERGE, "gitea:o/r#7", { style })).toEqual({
      MergePullRequest: { entity: "gitea:o/r#7", style, delete_branch: false },
    });
  }
});

test("a secret is sent only when the reader typed a value; a value the source would not let change never", () => {
  const values = [
    setting("env.SEPA_SANDBOX_KEY", "", { secret: true }),
    setting("vcs.mirror", "https://git.example/p.git", { editable: false }),
  ];
  expect(changedParameters(values, { "env.SEPA_SANDBOX_KEY": "" })).toEqual([]);
  expect(changedParameters(values, { "env.SEPA_SANDBOX_KEY": "typed", "vcs.mirror": "https://other.example/p.git" })).toEqual([
    { name: "env.SEPA_SANDBOX_KEY", value: "typed" },
  ]);
});
