/**
 * A queued *Save* carries each changed field's value as read (#2935): under `knobas:read`, one JSON object by field id,
 * beside the new values, and its label under `knobas:labels` (#2967); and what reads them back, the write queue's panel
 * and the fake, reads them one way.
 */
import { expect, test } from "vitest";

import { labelsOf, queuedValues, valuesAsRead, type FormBlock } from "./form";

const form: FormBlock = {
  type: "form",
  item: "yard:lane-reefer",
  fields: [
    { id: "speed", label: "Speed limit", kind: { type: "number", value: "25" } },
    { id: "mode", label: "Mode", kind: { type: "choice", value: "steady", options: [{ value: "steady", label: "Steady" }, { value: "rush", label: "Rush hours" }] } },
    { id: "night", label: "Night shifts", kind: { type: "on_off", value: false } },
    { id: "gate", label: "Gate code", kind: { type: "secret", set: true } },
  ],
  save: { id: "save_lane_settings" },
};

test("a queued save carries the changed values, and each one's value as read and label, in the form's order, and nothing where none changed", () => {
  const edits = new Map([
    ["night", "true"],
    ["speed", "30"],
  ]);
  expect(queuedValues(form.fields, edits)).toEqual({
    speed: "30",
    night: "true",
    "knobas:read": '{"speed":"25","night":"false"}',
    "knobas:labels": '{"speed":"Speed limit","night":"Night shifts"}',
  });
  expect(queuedValues(form.fields, new Map([["speed", "25"]])), "edited back to the value read").toEqual({});
  expect(queuedValues(form.fields, new Map([["gate", "7421"]])), "a secret is never queued").toEqual({});
});

test("a save's values as read are read back, and nothing from a field that holds no object", () => {
  expect(valuesAsRead({ speed: "30", "knobas:read": '{"speed":"25"}' })).toEqual({ speed: "25" });
  expect(valuesAsRead({ speed: "30" }), "no key").toBeNull();
  expect(valuesAsRead(undefined)).toBeNull();
  expect(valuesAsRead({ "knobas:read": "speed" }), "no JSON").toBeNull();
  expect(valuesAsRead({ "knobas:read": '["25"]' }), "an array").toBeNull();
  expect(valuesAsRead({ "knobas:read": "null" })).toBeNull();
  expect(valuesAsRead({ "knobas:read": '{"speed":25}' }), "a value that is no text").toBeNull();
});

test("a save's labels are read back as its values as read are, and a write queued before it carried them has none", () => {
  expect(labelsOf({ speed: "30", "knobas:labels": '{"speed":"Speed limit"}' })).toEqual({ speed: "Speed limit" });
  expect(labelsOf({ speed: "30", "knobas:read": '{"speed":"25"}' }), "no key").toBeNull();
  expect(labelsOf({ "knobas:labels": '["Speed limit"]' }), "an array").toBeNull();
});
