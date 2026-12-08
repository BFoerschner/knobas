/**
 * A page head's crumbs (spec #2719, #2726): the place the view stands in (an adapter page's name and its source, which
 * the adapter never names) and then the adapter's own places below the source, each linked to its address on the same
 * page and source. The last is the address itself and links nowhere, whoever named it.
 */
import type { PageCrumb, PageTab, ViewBlock } from "../../ipc/entity";
import type { Crumb } from "../TfCrumbs.svelte";

export function pageCrumbs(lead: readonly Crumb[], own: readonly PageCrumb[], hrefOfPath: (path: string) => string | null): Crumb[] {
  const parts: Crumb[] = [
    ...lead,
    ...own.map((crumb) => {
      const href = crumb.path === null ? null : hrefOfPath(crumb.path);
      return href === null ? { name: crumb.name } : { name: crumb.name, href };
    }),
  ];
  const last = parts.at(-1);
  if (last !== undefined) parts[parts.length - 1] = { name: last.name };
  return parts;
}

/**
 * Whether `tab` is the open one where its key holds `values` (#2729): the tab that sets the key to its value, or, for
 * the tab with none, where the key is unset.
 */
export function tabOpen(tab: PageTab, values: readonly string[]): boolean {
  return tab.value === null ? values.length === 0 : values.length === 1 && values[0] === tab.value;
}

/**
 * Whether `blocks[at]` is a page head whose *Steps* block, right after it, is drawn in it, above its tabs, as the run
 * page's bar is (#2792). The head draws that bar, and the steps block itself draws nothing where it stands.
 */
export function headHoldsSteps(blocks: readonly ViewBlock[], at: number): boolean {
  return blocks[at]?.type === "page_head" && blocks[at + 1]?.type === "steps";
}
