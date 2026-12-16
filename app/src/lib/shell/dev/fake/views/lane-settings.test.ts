/**
 * The fake's lane *Save* (#2872) refuses what the fixture refuses and keeps what it keeps: a speed limit left empty is
 * none, as a form's number may hold (clause 46), so the shell's *Save* of a cleared field lands.
 */
import { expect, test, vi } from "vitest";

import type { DirectField, FormField } from "../../../../ipc/entity";
import { directFields } from "../../../../tf/blocks/form";
import { fakeLaneDirect, fakeLaneSave, laneForm, laneSettings, laneSettingsPace, SAVE_LANE, widenLaneChoices, widenLaneForms } from "./lane-settings";

const save = (speed: string) => fakeLaneSave({ entity: "yard:lane-reefer", id: SAVE_LANE, fields: { speed } });

test("an empty speed limit is kept, and one that is no number is refused", () => {
  expect(save("")).toHaveProperty("apply");
  expect(save(" 30 ")).toHaveProperty("apply");
  expect(save("fast")).toEqual({ refused: 'the speed limit "fast" is no number' });
  expect(save("12 km")).toEqual({ refused: 'the speed limit "12 km" is no number' });
});

/**
 * `?fake-form=<n>` (#2878): each lane's form widened to n fields for the frame budget, its own and then a text field a
 * bay naming the crane that works it, as the fixture's `"form_fields"`. The cranes move on every two seconds and the tab
 * reads at that pace, so a read lands on every bay while the reader types. A save takes a bay and keeps nothing of it.
 */
test("a widened form holds forty fields whose bays move on every two seconds, read at that pace", () => {
  vi.useFakeTimers({ now: new Date("2026-12-01T12:00:00Z") });
  try {
    expect(laneSettingsPace()).toBe("1m");
    // By id, so a field the lane gains of its own leaves the test standing.
    const own = fieldsOf().length;
    widenLaneForms(40);
    expect(laneSettingsPace()).toBe("2s");
    const noon = fieldsOf();
    expect(noon).toHaveLength(40);
    expect(noon.slice(0, 6).map((field) => field.id)).toEqual(["key", "name", "note", "speed", "mode", "night"]);
    expect(noon[own]).toMatchObject({ id: "bay-1", label: "Bay 1", kind: { type: "text" } });
    expect(noon[39]).toMatchObject({ id: `bay-${40 - own}`, label: `Bay ${40 - own}` });
    vi.advanceTimersByTime(2_000);
    const later = fieldsOf();
    noon.slice(own).forEach((bay, n) => expect(later[n + own]!.kind).not.toEqual(bay.kind));
    const landed = fakeLaneSave({ entity: "yard:lane-reefer", id: SAVE_LANE, fields: { name: "Cold lane", "bay-3": "crane 9" } });
    expect(landed).toHaveProperty("apply");
    if (landed !== null && "apply" in landed) landed.apply();
    const saved = fieldsOf();
    const byId = (fields: FormField[], id: string) => fields.find((field) => field.id === id)!;
    expect(byId(saved, "name").kind).toEqual({ type: "text", value: "Cold lane" });
    expect(byId(saved, "bay-3").kind).toEqual(byId(later, "bay-3").kind);
  } finally {
    widenLaneForms(0);
    vi.useRealTimers();
  }
  expect(fakeLaneSave({ entity: "yard:lane-reefer", id: SAVE_LANE, fields: { "bay-3": "crane 9" } })).toEqual({ refused: 'a lane\'s settings have no field "bay-3"' });
});

test("widenLaneChoices expands mode options for QA and restores the three defaults when reset (#3018)", () => {
  try {
    widenLaneChoices(60);
    const mode = fieldsOf().find((field) => field.id === "mode")!;
    expect(mode.kind.type === "choice" ? mode.kind.options.length : 0).toBe(60);
    expect(fakeLaneSave({ entity: "yard:lane-reefer", id: SAVE_LANE, fields: { mode: "mode-42" } })).toHaveProperty("apply");
  } finally {
    widenLaneChoices(0);
  }
  const restored = fieldsOf().find((field) => field.id === "mode")!;
  expect(restored.kind.type === "choice" ? restored.kind.options.length : 0).toBe(3);
});

/**
 * A direct *Save* (#2875) checks its target hasn't moved, as the fixture does (spec #2870: knobas compares nothing for
 * it): one whose form was read before another save changed the lane is refused with the field that moved, and keeps
 * nothing, its gate code included. A secret's value as read is whether one is set: a form read before a code was kept
 * is refused too.
 */
test("a direct save over a lane that moved since its form was read is refused and keeps nothing", () => {
  vi.useFakeTimers({ now: new Date("2026-12-01T12:00:00Z") });
  try {
    const read = fieldsOf("feeder");
    const other = fakeLaneSave({ entity: "yard:lane-feeder", id: SAVE_LANE, fields: { speed: "35" } });
    if (other === null || !("apply" in other)) throw new Error(`the other save was refused: ${JSON.stringify(other)}`);
    other.apply();
    const fields: DirectField[] = directFields(read, new Map([["mode", "quiet"], ["gate", "Quay-Lantern"]]));
    expect(fakeLaneDirect({ id: SAVE_LANE, entity: "yard:lane-feeder", fields })).toEqual({
      kind: "refused",
      reason: 'Speed limit changed on the yard since the form was read: it is "35" now',
    });
    const now = fieldsOf("feeder");
    expect(now.find((field) => field.id === "mode")!.kind).toMatchObject({ value: "rush" });
    expect(now.find((field) => field.id === "gate")!.kind).toEqual({ type: "secret", set: false });
    expect(fakeLaneDirect({ id: SAVE_LANE, entity: "yard:lane-feeder", fields: directFields(now, new Map([["gate", "Quay-Lantern"]])) }), "read afresh, it lands").toEqual({ kind: "done", line: null });
    expect(fakeLaneDirect({ id: SAVE_LANE, entity: "yard:lane-feeder", fields: directFields(now, new Map([["gate", "Quay-Other"]])) }), "read while no code was set").toEqual({
      kind: "refused",
      reason: "Gate code changed on the yard since the form was read: it is set now",
    });
  } finally {
    vi.useRealTimers();
  }
});

/**
 * A label is written once (spec #2870's final review, L5): each field the form draws is named by the label it draws,
 * both in the refusal of a direct save over a lane where it moved and in the history's *Changed*, as the fixture's.
 */
test("a moved save and the history name each field by the label the form draws", () => {
  vi.useFakeTimers({ now: new Date("2026-12-01T12:00:00Z") });
  try {
    const read = fieldsOf("rail");
    const fresh = directFields(read, new Map());
    const settings = read.filter((field) => field.id !== "key");
    expect(settings.map((field) => field.id)).toEqual(["name", "note", "speed", "mode", "night", "gate"]);
    for (const field of settings) {
      const stale = fresh.map((one): DirectField => (one.id !== field.id ? one : one.kind === "secret" ? { ...one, set: !one.set } : { ...one, read: `${one.read} before` }));
      const reply = fakeLaneDirect({ id: SAVE_LANE, entity: "yard:lane-rail", fields: stale });
      expect(reply.kind === "refused" && reply.reason.startsWith(`${field.label} changed on the yard`), `${field.id}: ${JSON.stringify(reply)}`).toBe(true);
    }
    const edits = new Map([["name", "Rail north"], ["note", "Mind the crane"], ["speed", "20"], ["mode", "rush"], ["night", "false"], ["gate", "Quay-Lantern"]]);
    expect(fakeLaneDirect({ id: SAVE_LANE, entity: "yard:lane-rail", fields: directFields(read, edits) })).toEqual({ kind: "done", line: null });
    const tab = laneSettings("yard", "rail") as { panel: { rows: { cells: ({ text?: string } | null)[] }[] } };
    const changed = tab.panel.rows[0]!.cells[2]!.text ?? "";
    for (const field of settings) expect(changed.split("; ").some((part) => part.startsWith(`${field.label} `)), `${field.id}: ${changed}`).toBe(true);
  } finally {
    vi.useRealTimers();
  }
});

function fieldsOf(lane = "reefer"): FormField[] {
  const form = laneForm("yard", lane);
  if (form?.type !== "form") throw new Error("no form");
  return form.fields;
}

/**
 * A queued *Save* carries its changed values as read (#2935), and the fake answers as the fixture does: one made against
 * the lane as it is lands, one whose changed field moved is answered with the lane's values now, by label, and every
 * changed field's value now as the base *Apply anyway* sends again against.
 */
test("a queued save over a field that moved is answered with the lane's values now", () => {
  const queued = (read: string) => fakeLaneSave({ entity: "yard:lane-reefer", id: SAVE_LANE, fields: { speed: "30", mode: "rush", "knobas:read": read } });
  expect(queued('{"speed":"25","mode":"steady"}')).toHaveProperty("apply");
  expect(queued('{"speed":"20","mode":"steady"}')).toEqual({ moved: { base: '{"mode":"steady","speed":"25"}', current: "Speed limit: 25" } });
});
