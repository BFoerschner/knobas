// The front's words for a kind follow the adapters (#2931): what the launcher's home rows, the pins and the links panel
// draw after an install, an update, an uninstall and a restore, without a restart.
import { afterEach, beforeEach, describe, expect, it } from "vitest";

import { disableAnswerCache, enableAnswerCache } from "../../ipc/answer-cache";
import type { KindInfo } from "../../ipc/entity";
import type { SourceDescriptor } from "../../ipc/sources";
import { installFakeTauri, type Handler } from "../../shell/dev/fake-tauri";
import { createKindRegistry, kindRegistry } from "../../shell/kind-registry.svelte";
import { realSectionPorts, realSettingsPorts } from "./ports";

/** What `list_adapters` answers while one adapter calls its kind `process` `plural`, or none is there. */
function declaring(plural: string | null): SourceDescriptor[] {
  if (plural === null) return [];
  const kind: Partial<KindInfo> = { id: "process", label: "Process", plural, monogram: "PR" };
  return [{ adapter_kind: "orchestra", entity_kinds: [kind] } as unknown as SourceDescriptor];
}

const words = () => kindRegistry.info("process")?.plural ?? null;

describe("the kind registry of the window", () => {
  let now: string | null;
  /** What an install waits for before it answers. */
  let installing: Promise<void>;

  beforeEach(async () => {
    now = null;
    installing = Promise.resolve();
    const turns = (to: string | null): Handler => () => {
      now = to;
      return null;
    };
    installFakeTauri({
      list_adapters: () => declaring(now),
      install_adapter: async () => {
        await installing;
        now = "Processes";
        return null;
      },
      update_adapter: turns("Flows"),
      uninstall_adapter: turns(null),
      restore_backup: turns("Restored"),
    });
    await kindRegistry.load();
  });
  afterEach(disableAnswerCache);

  it("has an adapter's words once its install, update, uninstall or restore has answered", async () => {
    expect(words()).toBeNull();
    await realSettingsPorts.installAdapter("/release", "sha", []);
    await expect.poll(words).toBe("Processes");
    await realSettingsPorts.updateAdapter("orchestra", "sha", []);
    await expect.poll(words).toBe("Flows");
    await realSettingsPorts.uninstallAdapter("orchestra", []);
    await expect.poll(words).toBeNull();
    await realSectionPorts.restoreBackup("knobas.zip");
    await expect.poll(words).toBe("Restored");
  });

  it("has them though the answer cache kept a read made while the install ran", async () => {
    enableAnswerCache();
    let finish = () => {};
    installing = new Promise((resolve) => (finish = resolve));
    const install = realSettingsPorts.installAdapter("/release", "sha", []);
    expect(await realSettingsPorts.listAdapters()).toEqual([]);
    finish();
    await install;
    await expect.poll(words).toBe("Processes");
  });
});

describe("reload", () => {
  it("keeps the words it has until the new ones are read, and when the read fails", async () => {
    const reads: { resolve: (rows: SourceDescriptor[]) => void; reject: (error: Error) => void }[] = [];
    const registry = createKindRegistry({
      listAdapters: () => new Promise((resolve, reject) => reads.push({ resolve, reject })),
    });
    const plural = () => registry.info("process")?.plural;
    const first = registry.load();
    reads[0]!.resolve(declaring("Processes"));
    await first;

    const failing = registry.reload();
    reads[1]!.reject(new Error("no answer"));
    await failing;
    expect(plural()).toBe("Processes");

    const older = registry.reload();
    const newer = registry.reload();
    expect(plural()).toBe("Processes");
    reads[3]!.resolve(declaring("Flows"));
    await newer;
    // The older read's answer is from before the newer change.
    reads[2]!.resolve(declaring("Processes"));
    await older;
    expect(plural()).toBe("Flows");
  });
});
