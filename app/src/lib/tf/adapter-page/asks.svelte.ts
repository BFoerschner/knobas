/**
 * **Ask before every write, per source** (spec #2719, #2750): whether every write from an adapter page to a source
 * asks first, also one whose action declares no dialog. Production asks and development does not: the reader's switch
 * per source, off by default, on the source's page in Settings, kept as a setting row keyed by the source
 * (`page_asks_first`), which a backup carries. One store for the window, so the page and Settings say the same.
 *
 * It applies to an adapter page's actions alone; the built-in surfaces ask as they did. An action that declares a
 * dialog asks in the adapter's sentence either way, once ({@link askSentence} is for one that declares none).
 */
import { SvelteMap } from "svelte/reactivity";

import { pageAsksFirst, setPageAsksFirst } from "../../ipc/sources";

export interface AskPorts {
  pageAsksFirst: (sourceId: string) => Promise<boolean>;
  setPageAsksFirst: (sourceId: string, on: boolean) => Promise<boolean>;
}

const BRIDGE: AskPorts = { pageAsksFirst, setPageAsksFirst };

/** Each source's switch as read or written. A source not read yet has no entry. */
const switched = new SvelteMap<string, boolean>();
/** The reads under way, by source, so a source is asked once. */
const asking = new Map<string, Promise<unknown>>();

/** Whether `sourceId`'s page writes ask first; asked of the backend the first time, `undefined` until it answers. */
export function asksFirst(sourceId: string, ports: AskPorts = BRIDGE): boolean | undefined {
  if (!switched.has(sourceId) && !asking.has(sourceId)) {
    asking.set(
      sourceId,
      ports.pageAsksFirst(sourceId).then(
        (on) => {
          if (!switched.has(sourceId)) switched.set(sourceId, on);
        },
        // Not answered: asked again the next time it is wanted, rather than asking before every write for good.
        () => void asking.delete(sourceId),
      ),
    );
  }
  return switched.get(sourceId);
}

/** Turn `sourceId`'s switch `on` or off: drawn at once, then what the backend stored. */
export async function chooseAsks(sourceId: string, on: boolean, ports: AskPorts = BRIDGE): Promise<void> {
  switched.set(sourceId, on);
  try {
    switched.set(sourceId, await ports.setPageAsksFirst(sourceId, on));
  } catch {
    // Kept for the window: the next start reads what the backend holds.
  }
}

/**
 * The sentence the shell asks in for a write whose action declares no dialog, with the switch on: built from the
 * action's name and its target's title, naming the source it goes to: *Pause on reefer-89806319 goes to Harbour
 * yard.* The dialog's title already asks, so the body says what follows without asking again (Controls, *Dialogs*).
 */
export function askSentence(name: string, title: string, source: string): string {
  const what = title === "" ? name : `${name} on ${title}`;
  return `${what} goes to ${source}.`;
}

/** Tests only: forget every switch. */
export function forgetAsks(): void {
  switched.clear();
  asking.clear();
}
