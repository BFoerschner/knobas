/**
 * The M1 IPC surface: one module per Rust command module
 * (`crates/knobas-app/src/commands/`), re-exported here so callers import from
 * one place.
 *
 * The `invoke` functions are written by hand. The types are generated from
 * the Rust by `ts-rs` into `./generated/` (contract §2.6 as amended by #1325),
 * so what is declared is exactly the serde output of the Rust types:
 * `DateTime<Utc>` → `string` (RFC 3339), `Option<T>` → `T | null`,
 * `i64`/`u64`/`f32` → `number`,
 * `serde_json::Value` → `unknown`, `#[serde(flatten)]` → inlined fields,
 * snake_case enums → string unions, tagged enums → discriminated unions.
 *
 * Argument names are camelCase because Tauri renames command arguments that
 * way; `sourceId` here is `source_id` in Rust. *Struct fields* are not
 * renamed — they arrive in their Rust snake_case spelling.
 *
 * This file is orchestrator-owned and append-only.
 */
export * from "./app";
export * from "./backup";
export * from "./entity";
export * from "./search";
export * from "./sources";
export * from "./time";
export * from "./assets";
export * from "./api";
export * from "./oneoff";

// `IpcError.code`'s type: `knobas_app::IpcErrorCode`, generated, and exported by
// the sources barrel because `ConnectionReport.code` reaches it (#1372).
import type { IpcErrorCode } from "./sources";

/**
 * Tauri event names — the mirror of `knobas_app::events`, pinned by a Rust
 * test that reads this file.
 */
export const EVENTS = {
  /** `DbState` during bring-up; replayed by `frontendReady()`. */
  dbState: "db:state",
  /** `SourceSyncStatus` on every sync-run transition. */
  syncState: "sync:state",
  /** `CredentialHealth`, on a health change only. */
  sourceHealth: "source:health",
  /** `ActivityRow`, coalesced to at most one per second. */
  activityNew: "activity:new",
  /** `ContextRow` — a context was created or promoted (#47). */
  contextsChanged: "contexts:changed",
  /** `NotificationClicked` — a desktop notification's body was clicked (#339). */
  notificationClicked: "notification:clicked",
  /**
   * The note's entity id — the capture window asked for its note to be opened
   * in the main window (#503). Sent to the `main` window by label, because the
   * capture window is closing and has no use for it.
   */
  captureOpenNote: "capture:open-note",
  /**
   * `CloneEvent` — a clone's progress, at most one per second besides one per
   * change of step, and how it ended (#823).
   */
  cloneProgress: "clone:progress",
  /**
   * `RefreshEnded` — a refresh of one item ended: the item, the write it
   * followed if any, and whether it was refreshed, gone or failed (#2095).
   */
  itemRefreshed: "item:refreshed",
  /**
   * `ViewFresh` — a source view the app answered from memory was read again
   * behind its answer, and the answer moved (#2242): the entity and section.
   * A page showing that view reads it again.
   */
  viewFresh: "view:fresh",
  /**
   * `Fetched` — a branch's tip, fetched into its checkout behind a local read
   * that found it missing, landed (ADR-0041): a page showing that tree reads
   * it again at the checkout.
   */
  checkoutFetched: "checkout:fetched",
  /** `CloneAllState` — where *Clone all* is: each clone's start and end, and the run's. */
  cloneAll: "clone:all",
  /**
   * `FolderRenderMoved` — a folder renderer's run on a folder moved or ended
   * (ADR-0044): the page showing that folder asks again.
   */
  folderRender: "folder-render:moved",
  /** A command's run started or ended (ADR-0060): `OneOffRunRow`. */
  oneoffMoved: "oneoff:moved",
  /**
   * `FilesProgress` — the files pass's progress, at each repository's end (the everything-search decisions, D7):
   * Settings › Search reads its status again, and the launcher says under its results what is still to read (#3004).
   */
  codeFiles: "code:files",
  /**
   * `ClipState` — what the clipboard holds for knobas now: a secret it put there, whose and until when, or nothing
   * (ADR-0056). The status bar draws it.
   */
  clipboardState: "clipboard:state",

  /** `SiteStatus` — a live site's state changed (ADR-0050). */
  siteStatus: "site:status",
  /** `SiteKey` — a key knobas took from a site, by name. */
  siteKey: "site:key",
  /** `SiteRouted` — a navigation a site may not show went to the browser, another site, or nowhere. */
  siteRouted: "site:routed",
  /** `SiteDownload` — a site's download started, saved or failed. */
  siteDownload: "site:download",
  /** `SiteClosed` — a site's view closed, and why. */
  siteClosed: "site:closed",
  /** `SiteStatus[]` — knobas was asked to quit and these sites hold changes. */
  siteQuit: "site:quit",
  /** `UpdateState` — what the updater knows changed: a check, a download's progress, an install's step (ADR-0052). */
  updateState: "update:state",
  /** `LinkHandoffTarget` — an external URL handed off via `knobas://` or the Firefox Native Messaging host (ADR-0061). */
  linkHandoffOpen: "link-handoff:open",
  /**
   * `LookingAgain` — a repository's bounded schedule after a branch moved (ADR-0064 rule 2, #2585) started, one of its
   * sides stopped, or it ended. The repository's Builds tab says *Looking for new builds…* while `builds` is true.
   */
  lookingAgain: "looking:again",
  /**
   * `WriteUnread` — what a landed write moved that knobas could not read back (ADR-0064 rule 3, #2596), told once per
   * landed write. The shell says it in one toast (`shell/unread-toast.ts`), which goes once it arrives.
   */
  writeUnread: "write:unread",
} as const;

/** What every command rejects with — `knobas_app::IpcError`. */
export interface IpcError {
  code: IpcErrorCode;
  message: string;
  /** The source this failure belongs to, when it belongs to one. */
  source_id: string | null;
}

/**
 * Whether a rejection is a knobas command error. `invoke` rejects with
 * whatever the Rust `Err` serialized to, and `catch` binds it as `unknown`.
 */
export function isIpcError(error: unknown): error is IpcError {
  if (typeof error !== "object" || error === null) {
    return false;
  }
  const candidate = error as Partial<IpcError>;
  return typeof candidate.code === "string" && typeof candidate.message === "string";
}

/** Whatever arrived, as something displayable. */
export function ipcErrorMessage(error: unknown): string {
  if (isIpcError(error)) {
    return error.message;
  }
  if (typeof error === "string") {
    return error;
  }
  if (error instanceof Error) {
    return error.message;
  }
  // `JSON.stringify` returns `undefined` — not the string `"undefined"` — for
  // an undefined, a function or a symbol, which would break the return type
  // this function promises.
  return JSON.stringify(error) ?? String(error);
}
