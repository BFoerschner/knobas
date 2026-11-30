/**
 * A page head's crumbs (spec #2719, #2726): the place the view stands in (an adapter page's name and its source, which
 * the adapter never names) and then the adapter's own places below the source, each linked to its address on the same
 * page and source. The last is the address itself and links nowhere, whoever named it.
 */
import type { PageCrumb } from "../../ipc/entity";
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
