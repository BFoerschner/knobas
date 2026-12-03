import { expect, test } from "vitest";

import type { AdapterPreview } from "../../ipc/sources";
import { limitsLine, pagesLine, PERMISSIONS_NOTE, permissionLine, permissionSwitchName, reach, rolesLine, updateChanges } from "./adapter-preview";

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

test("a release that asks for what is installed changes nothing", () => {
  expect(updateChanges(release(), release({ tag: "v0.2.0", artifact_sha256: "6".repeat(64), confirm_sha256: "8".repeat(64) }))).toEqual([]);
});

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

test("a claim whose reads change is the same role", () => {
  expect(updateChanges(release(), release({ roles: [{ role: "ci", reads: ["run_log", "run_tests"] }] }))).toEqual([]);
});

test("the limits say which the manifest asks for and which are the default", () => {
  expect(limitsLine(release().limits)).toBe(
    "10m of running time per call (the default), 256 MiB of memory (the default), 1 MiB kept per source between calls (the default)",
  );
  expect(
    limitsLine({ deadline_secs: 600, deadline_asked: false, memory_mib: 512, memory_asked: true, kept_kib: 64, kept_asked: true }),
  ).toBe(
    "10m of running time per call (the default), 512 MiB of memory (asked for), 64 KiB kept per source between calls (asked for)",
  );
});

test("an update that moves the kept memory's bound says so (#2665)", () => {
  const next = release({
    limits: { deadline_secs: 600, deadline_asked: false, memory_mib: 256, memory_asked: false, kept_kib: 8192, kept_asked: true },
  });
  expect(updateChanges(release(), next)).toEqual(["Each source may keep 8 MiB between calls, was 1 MiB."]);
});

test("an adapter with no host and no role says so", () => {
  expect(reach([])).toBe("It may reach no host.");
  expect(rolesLine([])).toBe("None");
});

const CREDENTIAL = { id: "credential", required: true, without: "Signing in behind SSO fails." };
const PASSWORDS = { id: "passwords", required: false, without: "No secret reads." };

test("a required permission is a plain statement in knobas' words, the author's sentence quoted beside it (#2659)", () => {
  expect(permissionLine(CREDENTIAL)).toBe(
    "It sees the password or token you give each of its sources, and the account beside it, so it can sign in by itself. Required. Without it: \u201cSigning in behind SSO fails.\u201d",
  );
  expect(permissionLine(PASSWORDS)).toBe("It reads passwords from the hosts above, and knobas cannot check what it does with them. Optional. Without it: \u201cNo secret reads.\u201d");
  expect(permissionLine({ id: "scratch", required: true, without: "x" })).toBe(
    "It holds the permission scratch. Required. Without it: \u201cx\u201d",
  );
  expect(PERMISSIONS_NOTE).toBe("The quoted sentences are the author's. knobas enforces only a denial: what the adapter does not hold, it cannot use.");
});

test("an update says a permission it newly asks for or no longer asks for (#2659)", () => {
  expect(updateChanges(release(), release({ permissions: [CREDENTIAL] }))).toEqual([
    "It newly asks to see the password or token you give each of its sources, and the account beside it, so it can sign in by itself.",
  ]);
  expect(updateChanges(release({ permissions: [CREDENTIAL, PASSWORDS] }), release({ permissions: [PASSWORDS] }))).toEqual([
    "It no longer asks to see the password or token you give each of its sources, and the account beside it, so it can sign in by itself.",
  ]);
  expect(updateChanges(release({ permissions: [PASSWORDS] }), release({ permissions: [{ ...PASSWORDS, without: "Other words." }] }))).toEqual([]);
  // Made required: the update holds it whatever was chosen, so it is said and the dialog opens.
  expect(updateChanges(release({ permissions: [PASSWORDS] }), release({ permissions: [{ ...PASSWORDS, required: true }] }))).toEqual([
    "It now needs to read passwords from the hosts it names, which was optional.",
  ]);
  expect(updateChanges(release({ permissions: [CREDENTIAL] }), release({ permissions: [{ ...CREDENTIAL, required: false }] }))).toEqual([]);
});

test("an optional permission says whether the adapter holds it once the reader chose, and its switch names what it lets the adapter do (#2660, #2661)", () => {
  expect(permissionLine(PASSWORDS, true)).toBe("It reads passwords from the hosts above, and knobas cannot check what it does with them. Optional, held. Without it: \u201cNo secret reads.\u201d");
  expect(permissionLine(PASSWORDS, false)).toBe("It reads passwords from the hosts above, and knobas cannot check what it does with them. Optional, not held. Without it: \u201cNo secret reads.\u201d");
  // A required one is held for as long as the adapter is installed: nothing to say about a choice.
  expect(permissionLine(CREDENTIAL, true)).toBe(permissionLine(CREDENTIAL));
  expect(permissionSwitchName("passwords")).toBe("Let it read passwords from the hosts it names");
  expect(permissionSwitchName("credential", "Harbour surveys")).toBe("Let Harbour surveys see the password or token you give each of its sources, and the account beside it, so it can sign in by itself");
});

const DESK = { role: "wasm-fixture:survey-desk", reads: [] };

test("the preview names the page a custom role adds to the nav, and none when there is none (#2725)", () => {
  expect(pagesLine([DESK, { role: "ci", reads: ["run_log"] }])).toBe("None");
  expect(pagesLine([{ ...DESK, page: { name: "Survey desk" } }, { role: "ci", reads: ["run_log"] }])).toBe(
    "It adds the page \u201cSurvey desk\u201d to the nav.",
  );
  expect(pagesLine([{ ...DESK, page: { name: "Desk" } }, { role: "wasm-fixture:quay", reads: [], page: { name: "Quay" } }])).toBe(
    "It adds the pages \u201cDesk\u201d and \u201cQuay\u201d to the nav.",
  );
});

test("an update that adds, renames or drops a page says so, so the dialog asks first (#2725)", () => {
  const without = release({ roles: [DESK] });
  const named = (name: string) => release({ roles: [{ ...DESK, page: { name } }] });
  expect(updateChanges(without, named("Survey desk"))).toEqual(["It newly adds the page \u201cSurvey desk\u201d."]);
  expect(updateChanges(named("Survey desk"), named("Harbour desk"))).toEqual([
    "Its page \u201cSurvey desk\u201d is now called \u201cHarbour desk\u201d.",
  ]);
  expect(updateChanges(named("Survey desk"), without)).toEqual(["It no longer adds the page \u201cSurvey desk\u201d."]);
  expect(updateChanges(named("Survey desk"), named("Survey desk"))).toEqual([]);
});
