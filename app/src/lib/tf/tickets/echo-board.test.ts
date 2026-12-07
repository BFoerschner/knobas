import { expect, test } from "vitest";

import type { MiniBoard, MiniBoardCard } from "../../ipc/entity";
import { withFieldEchoes, type FieldEchoed } from "./echo-board";

const card = (key: string, status: string): MiniBoardCard => ({
  entity_id: `jira:${key}`,
  source_id: "jira",
  key,
  title: key,
  status,
  priority: null,
  issue_type: "Story",
  assignee: null,
  updated_at: "2026-11-20T10:00:00Z",
  path: null,
  parent_title: null,
  mine: false,
  labels: [],
  comment_count: null,
  signals: [],
});

function board(): MiniBoard {
  return {
    columns: [
      { status: "To Do", cards: [card("PAY-1", "To Do"), card("PAY-2", "To Do")], total: 5 },
      { status: "In Progress", cards: [card("PAY-3", "In Progress")], total: 1 },
      { status: "In Review", cards: [], total: 0 },
    ],
    sources: [{ source_id: "jira", statuses: ["To Do", "In Progress", "In Review", "Done"] }],
    lanes: [],
    more_lanes: 0,
  };
}

const echoed = (by: Record<string, FieldEchoed>) => (id: string) => by[id] ?? null;

test("laned by assignee, a reassigned card leaves its lane for its new one, in the same status, and the counts follow", () => {
  const read: MiniBoard = {
    ...board(),
    lanes: [
      { key: "mara", count: 2, columns: [{ status: "To Do", ids: ["jira:PAY-1", "jira:PAY-2"], total: 2 }] },
      { key: "", count: 1, columns: [{ status: "In Progress", ids: ["jira:PAY-3"], total: 1 }] },
    ],
  };
  read.columns[0]!.cards = read.columns[0]!.cards.map((one) => ({ ...one, assignee: "mara" }));
  const drawn = withFieldEchoes(read, echoed({ "jira:PAY-2": { assignee: { account: "", name: "Unassigned" } } }), "assignee");
  expect(drawn.lanes.map((lane) => [lane.key, lane.count])).toEqual([["mara", 1], ["", 2]]);
  expect(drawn.lanes[1]!.columns.map((cell) => [cell.status, cell.ids])).toEqual([["To Do", ["jira:PAY-2"]], ["In Progress", ["jira:PAY-3"]]]);
  // A lane no read drew yet stands at the board's end.
  const to = withFieldEchoes(read, echoed({ "jira:PAY-1": { assignee: { account: "jonas", name: "Jonas Becker" } } }), "assignee");
  expect(to.lanes.at(-1)).toEqual({ key: "jonas", count: 1, columns: [{ status: "To Do", ids: ["jira:PAY-1"], total: 1 }] });
});
