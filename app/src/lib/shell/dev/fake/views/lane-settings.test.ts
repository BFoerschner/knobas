/**
 * The fake's lane *Save* (#2872) refuses what the fixture refuses and keeps what it keeps: a speed limit left empty is
 * none, as a form's number may hold (clause 46), so the shell's *Save* of a cleared field lands.
 */
import { expect, test } from "vitest";

import { fakeLaneSave, SAVE_LANE } from "./lane-settings";

const save = (speed: string) => fakeLaneSave({ entity: "yard:lane-reefer", id: SAVE_LANE, fields: { speed } });

test("an empty speed limit is kept, and one that is no number is refused", () => {
  expect(save("")).toHaveProperty("apply");
  expect(save(" 30 ")).toHaveProperty("apply");
  expect(save("fast")).toEqual({ refused: 'the speed limit "fast" is no number' });
  expect(save("12 km")).toEqual({ refused: 'the speed limit "12 km" is no number' });
});
