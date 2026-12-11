/**
 * **The view of a *values by step* block the reader picked, per page** (spec #2857, #2863): its grid, *At a step* or
 * *Changes*, kept as a setting row keyed by the page's role (`page_values_view`), which a backup carries. One store for
 * the window, so a pick covers every source and item of the page at once.
 *
 * And **where the reader stood in a block**, per address and for as long as the window lives: the step picked, the name
 * filter and the open history, which a message opened from the block would otherwise cost them on the way back.
 */
import type { ValuesPlace } from "../blocks/values-views";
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

/** Where the reader stood in the block of each address, the one left longest ago first. Not reactive: a block reads its own as it is made. */
const places = new Map<string, ValuesPlace>();
/** The most addresses a place is kept for. */
const PLACES = 100;

/** Where the reader stood in the block of address `at`, `undefined` where they touched nothing. */
export const placeAt = (at: string): ValuesPlace | undefined => places.get(at);

/** The reader stands at `place` in the block of address `at`; as the block opens by itself, nothing is kept. */
export function keepPlace(at: string, place: ValuesPlace): void {
  places.delete(at);
  if (place.picked === null && place.filter === "" && place.history === null) return;
  places.set(at, place);
  if (places.size > PLACES) places.delete(places.keys().next().value!);
}

/** Tests only: forget every pick and place. */
export function forgetValuesViews(): void {
  picked.forget();
  places.clear();
}
