import { expect, test } from "vitest";

import type { AdapterPreview } from "../../ipc/sources";
import { updateChanges } from "./adapter-preview";

function release(over: Partial<AdapterPreview> = {}): AdapterPreview {
  return {
    adapter_kind: "wasm-fixture",
    name: "Harbour surveys",
    adapter_version: "0.1.0",
    interface_version: "1.0.0",
    source_url: "https://github.test/harbour/surveys",
    tag: "v0.1.0",
    artifact_sha256: "5".repeat(64),
    confirm_sha256: "7".repeat(64),
    hosts: ["{base_url}", "api.example.com"],
    roles: [{ role: "ci", reads: ["run_log"] }],
    limits: { deadline_secs: 600, deadline_asked: false, memory_mib: 256, memory_asked: false, kept_kib: 1024, kept_asked: false },
    permissions: [],
    ...over,
  };
}

test("an update that narrows says what it no longer reaches or claims, and a deadline that moves", () => {
  const next = release({
    hosts: ["{base_url}", "{mirror}"],
    roles: [{ role: "wasm-fixture:survey-desk", reads: [] }],
    limits: { deadline_secs: 30, deadline_asked: true, memory_mib: 256, memory_asked: false, kept_kib: 1024, kept_asked: false },
  });
  expect(updateChanges(release(), next)).toEqual([
    "It may newly reach the host in its mirror setting.",
    "It no longer reaches api.example.com.",
    "It newly claims wasm-fixture:survey-desk.",
    "It no longer claims CI.",
    "Each call may run for 30s, was 10m.",
  ]);
});
