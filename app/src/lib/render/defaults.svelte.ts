/**
 * The app's copy of the default renderer per file pattern (#2263): read from
 * the backend once the database answers (`TfShell`), replaced by what the
 * backend stored after every save, from the file viewer's switcher and from
 * Settings › Renderers alike. What it means is `defaults.ts`. It is a saved
 * list like the pipelines' (`pipelines.svelte.ts`).
 */
import { ipcErrorMessage } from "../ipc";
import { rendererDefaults as readDefaults, setRendererDefaults, type RendererDefault } from "../ipc/app";
import { push } from "../shell/toasts.svelte";
import { withDefault } from "./defaults";
import { createSaved, type SavedList, type SavedPort } from "./pipelines.svelte";
import type { Renderer } from "./registry";

export type DefaultsPort = SavedPort<RendererDefault, RendererDefault>;

export const ipcDefaults: DefaultsPort = { read: () => readDefaults(), save: (list) => setRendererDefaults(list) };

export type RendererDefaults = SavedList<RendererDefault, RendererDefault>;

export function createRendererDefaults(port: DefaultsPort = ipcDefaults): RendererDefaults {
  return createSaved(port);
}

/** The app's one copy. */
export const rendererDefaults = createRendererDefaults();

/**
 * *Make default* in a viewer's *Render as* (the Code page, a diff, Settings' *Try it on*, a loose file): `chosen` saved through
 * `save` as the default for `pattern`, over `list`, kept for adapter page `scope` where one is given (#2850: a loose
 * file's). Answers whether it was saved; a failure is said in a toast.
 */
export async function saveAsDefault(
  save: (list: RendererDefault[]) => Promise<unknown>,
  list: readonly RendererDefault[],
  pattern: string,
  chosen: Renderer,
  scope: string | null = null,
): Promise<boolean> {
  try {
    await save(withDefault(list, pattern, chosen.id, scope));
    return true;
  } catch (cause) {
    push({ text: `Could not make ${chosen.name} the default: ${ipcErrorMessage(cause)}`, tone: "err" });
    return false;
  }
}
