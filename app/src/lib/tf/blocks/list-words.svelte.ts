/**
 * **The words a list is narrowed by as the reader types** (#2974), shared by an adapter page's filters and its table
 * that names no `id`. The filters' box writes them letter by letter; the table ranks the rows it holds by them, with
 * no read. The address keeps them too, under the search's own key, after the pause or on `Enter`, so Back, a reload
 * and a copied address bring them back; a change of that key alone reads nothing (`onlySearched` in
 * `../adapter-page/address.ts`).
 */
import type { FilterSearch } from "../../ipc/entity";

export class ListWords {
  /** The words in the filters' box, as typed. */
  typed = $state("");
  /** `Enter` pressed in the box, counted: the table opens the one match or picks the first, once its ranking answered. */
  entered = $state(0);

  /**
   * `search`: the view's search whose words narrow its list as the reader types, whose `ask` and `field` the table's
   * foot draws; `null` where the view drawn holds no such list.
   */
  constructor(readonly search: () => FilterSearch | null) {}

  /** Whether the view drawn holds a list narrowed as the reader types. */
  narrows(): boolean {
    return this.search() !== null;
  }

  /** `Enter` in the box. */
  enter(): void {
    this.entered += 1;
  }
}
