/**
 * An adapter page (spec #2719, #2726): every address under an installed page's section, `#/<page>[/<source>[/<path>]]`
 * (`address.ts`). One page instance per adapter page, whatever its address: the entry's place memory and keep-alive
 * hold it as they hold a built-in section, and a new address is the same page drawn again with new props. The page
 * draws its own crumbs, which lead with the page's name and its source's. The view state follows the address's `?`
 * (`query`, #2729).
 */
import { definePage } from "../page-entry";
import type { TfRoute } from "../route";
import { installedPage } from "./pages.svelte";
import TfAdapterPage from "./TfAdapterPage.svelte";

type PageRoute = Extract<TfRoute, { view: "full" }>;

export const page = definePage({
  matches: (route): route is PageRoute => route.view === "full" && installedPage(route.section) !== undefined,
  component: TfAdapterPage,
  address: (route) => route.section,
  props: ({ route, ready, back, visible }) => ({ section: route.section, rest: route.rest, query: route.query ?? "", ready, visible, back }),
});
