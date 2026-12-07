import { describe, expect, test } from "vitest";

import type { ParameterSpec, PipelineSettings, Setting } from "../../ipc/entity";
import {
  fieldsOf,
  overridesOf,
  runPayload,
  valuesFrom,
  type ExtraRow,
  type RunField,
} from "./run-dialog";

const own = (name: string, value: string, over: Partial<Setting> = {}): Setting => ({
  name,
  value,
  inherited: false,
  secret: false,
  editable: true,
  description: null,
  ...over,
});

/** prototype-6's `paramDefs` for Payout_IntegrationTests, as the settings read answers them. */
const SETTINGS: PipelineSettings = {
  repositories: [{ name: "payout-service", url: null, default_branch: "refs/heads/main", entity_id: null }],
  triggers: [],
  parameters: [own("env", "staging"), own("test.filter", ""), own("log.level", "info"), own("deploy.key", "", { secret: true })],
  parameter_write_op: "set_parameter",
  parameter_specs: [
    { name: "env", label: null, hint: null, kind: { type: "select", options: [{ value: "staging", label: null }, { value: "prod-dryrun", label: null }] } },
    { name: "test.filter", label: null, hint: "empty runs every test", kind: { type: "text" } },
    {
      name: "log.level",
      label: null,
      hint: null,
      kind: {
        type: "select",
        options: [
          { value: "info", label: null },
          { value: "debug", label: "Debug" },
        ],
      },
    },
    { name: "deploy.key", label: null, hint: null, kind: { type: "text" } },
  ] satisfies ParameterSpec[],
  chain: [],
  steps: [],
};

const FIELDS: RunField[] = fieldsOf(SETTINGS);
const DEFAULTS = valuesFrom(FIELDS, []);

describe("what runs", () => {
  test("only what differs from its default is sent, in the fields' order, then the added rows with a name", () => {
    const values = { ...DEFAULTS, "log.level": "debug", "test.filter": "sepa::retry" };
    const extra: ExtraRow[] = [
      { name: "env.EXTRA", value: "1" },
      { name: "  ", value: "dropped" },
    ];
    expect(overridesOf(FIELDS, values, extra)).toEqual([
      { name: "test.filter", value: "sepa::retry" },
      { name: "log.level", value: "debug" },
      { name: "env.EXTRA", value: "1" },
    ]);
  });

  test("a secret is sent only when one was typed", () => {
    expect(overridesOf(FIELDS, DEFAULTS, [])).toEqual([]);
    expect(overridesOf(FIELDS, { ...DEFAULTS, "deploy.key": "k" }, [])).toEqual([{ name: "deploy.key", value: "k" }]);
  });

  test("the default branch, by name or left empty, runs as no branch", () => {
    const options = { clean_checkout: true, first_in_queue: false };
    expect(runPayload("tc:buildType:X", "main", "main", [], options)).toEqual({
      RunBuild: { entity: "tc:buildType:X", branch: null, parameters: [], clean_checkout: true, first_in_queue: false },
    });
    expect(runPayload("tc:buildType:X", "  ", "main", [], options)).toMatchObject({ RunBuild: { branch: null } });
    expect(runPayload("tc:buildType:X", " feature/x ", "main", [], options)).toMatchObject({ RunBuild: { branch: "feature/x" } });
    expect(runPayload("tc:buildType:X", "main", null, [], options)).toMatchObject({ RunBuild: { branch: "main" } });
  });
});

describe("start from", () => {
  test("a secret the run hid stays as its default, never the empty value drawn", () => {
    expect(valuesFrom(FIELDS, [{ name: "deploy.key", value: "", secret: true }])["deploy.key"]).toBe("");
    expect(overridesOf(FIELDS, valuesFrom(FIELDS, [{ name: "deploy.key", value: "", secret: true }]), [])).toEqual([]);
  });
});
