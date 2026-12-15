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
   * `narrows`: whether the view drawn holds a list narrowed as the reader types. `search`: the view's search, whose
   * `ask` and `field` the table's foot draws.
   */
  constructor(
    readonly narrows: () => boolean,
    readonly search: () => FilterSearch | null,
  ) {}

  /** `Enter` in the box. */
  enter(): void {
    this.entered += 1;
  }
}
