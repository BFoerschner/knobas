/**
 * **The view of a *values by step* block the reader picked, per page** (spec #2857, #2863): its grid, *At a step* or
 * *Changes*, kept as a setting row keyed by the page's role (`page_values_view`), which a backup carries. One store for
 * the window, so a pick covers every source and item of the page at once.
 */
import { pageValuesView, setPageValuesView, type ValuesView } from "../../ipc/sources";
import { createSourceSetting, type SourceSetting } from "./source-setting.svelte";

export interface ValuesViewPorts {
  pageValuesView: (page: string) => Promise<ValuesView | null>;
  setPageValuesView: (page: string, view: ValuesView) => Promise<ValuesView | null>;
}

const BRIDGE: ValuesViewPorts = { pageValuesView, setPageValuesView };

/** Each page's picked view as read or written: `null` for none picked. */
const picked: SourceSetting<ValuesView | null> = createSourceSetting();

/**
 * The view picked on the page of role `page`, `null` for none; asked of the backend the first time, `undefined` until it
 * answers. After a read that failed it says none, so the block draws the view that fits it rather than nothing; the next
 * read that answers puts the kept one in its place.
 */
export function pickedView(page: string, ports: ValuesViewPorts = BRIDGE): ValuesView | null | undefined {
  const view = picked.get(page, ports.pageValuesView);
  return view === undefined && picked.unanswered(page) ? null : view;
}

/** Pick `view` for the page of role `page`: drawn at once, then what the backend stored; a failed save rejects. */
export function pickView(page: string, view: ValuesView, ports: ValuesViewPorts = BRIDGE): Promise<ValuesView | null> {
  return picked.choose(page, view, (role) => ports.setPageValuesView(role, view));
}

/** Tests only: forget every pick. */
export function forgetValuesViews(): void {
  picked.forget();
}
