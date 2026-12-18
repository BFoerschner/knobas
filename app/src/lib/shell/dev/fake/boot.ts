/**
 * `?fake-ipc`: The boot screen: `app_status` (held on one state by
 * `?fake-db=starting|storing|rereading|migrating|migrating-one|migrating-first|failed`; with no source under `?fake-empty=sources`, a fresh profile, ux31) and
 * `demo_load`. `?fake-secret-store=memory` answers as a process under
 * `KNOBAS_SECRET_STORE=memory` does: credentials for this session only (#1585).
 */
import type { DbState } from "../../../ipc/app";
import type { Handlers } from "../fake-tauri";

/** Everything in `AppStatus` that is not the lifecycle state. */
const DEMO_STATUS = {
  demo: true,
  source_count: 1,
  app_version: "0.1.0-fixture",
  secrets_in_memory: false,
};

/**
 * `?fake-db=starting|migrating|failed` holds the boot screen on one state. `starting` is a first start's setup,
 * `migrating` an update's third of seven migrations, `migrating-one` its only one, and `migrating-first` a first start's
 * (#3004). `storing` is the step that writes the
 * adapters' declarations, and `rereading` the same step reading the items again after an adapter's declarations
 * changed, 62,000 of 148,000 (#2980).
 *
 * Without it the fake answers `ready` immediately, which is right for QA of
 * every other screen and useless for QA of this one — the loading screen would
 * be gone before the shutter opened.
 */
function fakeDbState(params: URLSearchParams): DbState {
  switch (params.get("fake-db")) {
    case "starting":
      return { state: "starting", detail: "first run: downloading and initialising PostgreSQL", long: true };
    case "storing":
      return { state: "starting", detail: "storing the adapters' declarations" };
    case "rereading":
      return {
        state: "starting",
        detail: "An adapter was updated. Reading the items again, once.",
        progress: { done: 62_000, total: 148_000 },
      };
    case "migrating":
      return { state: "migrating", progress: { done: 2, total: 7 }, name: "the names a run changed" };
    case "migrating-one":
      return { state: "migrating", progress: { done: 0, total: 1 }, name: "what a run was held back for" };
    case "migrating-first":
      return { state: "migrating", progress: { done: 57, total: 115 }, name: "the pipeline a run belongs to" };
    case "failed":
      return { state: "failed", message: "port 50861 is in use by another process" };
    default:
      return { state: "ready" };
  }
}

/** This feature's commands. */
export function handlers(params: URLSearchParams): Handlers {
  // A fresh profile counts no source; the shell reads its own lists, so this is the one number to agree with them.
  const noSources = (params.get("fake-empty") ?? "").split(",").includes("sources");
  return {
    ping: () => "pong",
    app_status: () => ({
      db: fakeDbState(params),
      ...DEMO_STATUS,
      ...(noSources ? { source_count: 0 } : {}),
      ...(params.get("fake-secret-store") === "memory" ? { secrets_in_memory: true } : {}),
    }),
    frontend_ready: () => null,
    retry_database: () => null,
    demo_load: () => ({ source_id: "mock", upserted: 21, deleted: 0, swept: 0, cursor: "" }),
  };
}
