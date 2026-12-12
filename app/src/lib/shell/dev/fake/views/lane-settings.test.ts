/**
 * The fake's lane *Save* (#2872) refuses what the fixture refuses and keeps what it keeps: a speed limit left empty is
 * none, as a form's number may hold (clause 46), so the shell's *Save* of a cleared field lands.
 */
import { expect, test, vi } from "vitest";

import type { FormField } from "../../../../ipc/entity";
import { fakeLaneSave, laneForm, laneSettingsPace, SAVE_LANE, widenLaneForms } from "./lane-settings";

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

function fieldsOf(): FormField[] {
  const form = laneForm("yard", "reefer");
  if (form?.type !== "form") throw new Error("no form");
  return form.fields;
}
