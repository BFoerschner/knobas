/**
 * The adapter page's one write path (#2748, #2749, #2750, #2798): how a press on the page finds what it targets, asks,
 * queues and echoes. A source action is pressed in the head's toolbar or on a table's row; it goes through the write
 * queue as every write does. One that declares a dialog asks first in the adapter's sentence; with the source's *Ask
 * before every write* on (`asks.svelte.ts`), one that declares none asks too, in a sentence built from its name and its
 * target's title that names the source; otherwise it goes at once.
 *
 * It targets the item the action or its row names, and otherwise the address it was pressed on (#2749), which the write
 * carries. Its echo stands where it was pressed, *queued*, then *sent*: on the item, or, for an address, by the address
 * and the place it was pressed, the head or its row. It goes when a read asked after the write was sent lands, and once
 * it has been sent the page is read every 2 s for 20 s (`watch.svelte.ts`).
 *
 * The page component holds none of this: it hands {@link PageWrites} where it stands and draws {@link PageWrites.dialog}.
 * A single press is {@link PageWrites.act}; a write queued elsewhere for the page (a dialog's primary) is echoed by
 * {@link PageWrites.queued}.
 */
import { untrack } from "svelte";

import { ipcErrorMessage } from "../../ipc";
import type { PageAddress, ViewAction } from "../../ipc/entity";
import type { PageSource, QueuedWrite, WriteOpPayload } from "../../ipc/sources";
import { actionName, actionPayload, opensDialog } from "../../detail/view/actions";
import { toastQueued } from "../../shell/queued-toast";
import { push } from "../../shell/toasts.svelte";
import type { ActOn } from "../blocks/TfBlocks.svelte";
import { echoedEntities, echoesOn, echoWrite, settleEchoes, type Echo } from "../queued.svelte";
import { addressTarget, ON_ITEM, readShows, withAddress } from "./address";
import { askSentence, asksFirst } from "./asks.svelte";

/** The queue a page's writes go to, injectable so a test needs no bridge. */
export interface WritePorts {
  submitWrite: (payload: WriteOpPayload) => Promise<QueuedWrite>;
}

/** What a write pressed on the page targets: an item, or the address it was pressed on (#2749), which it carries. */
export interface WriteTarget {
  id: string;
  address: PageAddress | null;
}

/** A write whose dialog is open: the action, what it targets, and where it was pressed. */
export interface OpenWrite {
  action: ViewAction;
  target: WriteTarget;
  on: ActOn;
}

/** Where the page stands, read at each press: the page names none of its writes' logic, only this. */
export interface WriteHost {
  /** The surface the page's echoes are tagged with: one per page, whichever of its sources a write goes to. */
  surface: () => string;
  /** The source the page stands on; `undefined` while it names none that fills the page. */
  source: () => PageSource | undefined;
  /** The address in front, as the page reads it; `null` while it names no source that fills the page. */
  here: () => PageAddress | null;
  /** What a write pressed on no row is called by: the page head's title, else the page's name. */
  title: () => string;
  /** A write of the page was sent: the page is read every 2 s for 20 s (`PageWatch.follow`). */
  follow: () => void;
}

/** The kind of the echo of a write to `target` pressed at `on`: one per item, and per place for an address. */
const echoKind = (target: WriteTarget, on: ActOn) => (target.address === null ? ON_ITEM : on.place);

export class PageWrites {
  /** The write whose dialog is open, which the page draws; `null` for none. */
  dialog = $state<OpenWrite | null>(null);
  /** The source's *Ask before every write* (#2750): `undefined` until read, which asks, the safe side. */
  #asks: boolean | undefined = $derived.by(() => {
    const source = this.host.source();
    return source === undefined ? undefined : asksFirst(source.id);
  });

  private readonly ports: WritePorts;
  private readonly host: WriteHost;

  constructor(ports: WritePorts, host: WriteHost) {
    this.ports = ports;
    this.host = host;
    // Read as the page draws, not at the first press, which would ask while the answer is out. Made in the page's
    // script, so the effect is the page's.
    $effect(() => void this.#asks);
  }

  /**
   * What a write pressed at `on` targets: the item the action names, else the item it was pressed on, else the address
   * in front (#2749); `null` while the page stands on no source.
   */
  targetOf(action: ViewAction, on: ActOn): WriteTarget | null {
    const item = action.entity ?? on.entity;
    if (item !== null) return { id: item, address: null };
    const here = this.host.here();
    const source = this.host.source();
    return here === null || source === undefined ? null : { id: addressTarget(source.id, here), address: here };
  }

  /**
   * A press of an action the source draws enabled: its dialog where it declares one; else, with the source's *Ask
   * before every write* on, the shell's sentence as its dialog; else the write at once.
   */
  act(action: ViewAction, on: ActOn): void {
    const target = this.targetOf(action, on);
    const source = this.host.source();
    if (target === null || source === undefined) return;
    if (opensDialog(action)) this.dialog = { action, target, on };
    else if (this.#asks !== false) this.dialog = { action: { ...action, confirm: askSentence(actionName(action.label), this.titleOf(on), source.display_name || source.id) }, target, on };
    else void this.#send(action, target, on);
  }

  /** What a write pressed at `on` is called by: the row's key, else the page head's title, else the page's name. */
  titleOf(on: ActOn): string {
    return on.title || this.host.title();
  }

  /** What the toast says was queued: *pause on reefer-89806319*. */
  words(action: ViewAction, on: ActOn): string {
    const name = actionName(action.label).toLowerCase();
    const title = this.titleOf(on);
    return title === "" ? name : `${name} on ${title}`;
  }

  /** Queue the write of an action that asks nothing, as its dialog would on its primary. */
  async #send(action: ViewAction, target: WriteTarget, on: ActOn): Promise<void> {
    const payload = withAddress(actionPayload(action, target.id, {}), target.address);
    if (payload === null) {
      push({ text: `Could not queue ${actionName(action.label).toLowerCase()}: the answers do not make a write.`, tone: "err" });
      return;
    }
    const to = this.host.source();
    try {
      const write = await this.ports.submitWrite(payload);
      toastQueued(this.words(action, on), to, { write });
      this.queued({ action, target, on }, write);
    } catch (cause) {
      push({ text: `Could not queue the write: ${ipcErrorMessage(cause)}`, tone: "err" });
    }
  }

  /**
   * A write queued for `open`: its echo, followed through the queue (held or refused takes it back with a toast), and
   * once it has been sent the page is read every 2 s for 20 s, so the state it set shows without waiting for the pace.
   */
  queued(open: OpenWrite, write: QueuedWrite): void {
    const name = actionName(open.action.label);
    const follow = () => this.host.follow();
    echoWrite(open.target.id, echoKind(open.target, open.on), name, { write, surface: this.host.surface(), source: this.host.source()?.id ?? null, following: { name }, onsent: follow });
    if (write.state === "sent") follow();
  }

  /**
   * The words of the echo standing at `on`: the newest of this page's on the item the place is, or its actions name, or,
   * for an action that names none, on the address in front where it was pressed.
   */
  echoAt(actions: readonly ViewAction[], on: ActOn): string | null {
    const targets = new Map<string, WriteTarget>();
    for (const action of actions.length === 0 ? [null] : actions) {
      const target = action === null ? (on.entity === null ? null : { id: on.entity, address: null }) : this.targetOf(action, on);
      if (target !== null) targets.set(`${target.id}\u0000${echoKind(target, on)}`, target);
    }
    const surface = this.host.surface();
    for (const target of targets.values()) {
      const mine = echoesOn(target.id, echoKind(target, on))
        .filter((one: Echo) => one.surface === surface)
        .at(-1);
      if (mine !== undefined) return `${mine.text} ${mine.state}`;
    }
    return null;
  }

  /**
   * The writes of this page's echoes already sent that a read of `address` on source `id` shows: every one on an item,
   * and one on an address only where it is this address, since a read of another place shows nothing of it. Asked as
   * the read is asked; hand the answer to {@link settle} once it has landed.
   */
  sentBefore(id: string, address: PageAddress): Set<number> {
    const here = addressTarget(id, address);
    const surface = untrack(() => this.host.surface());
    const sent = new Set<number>();
    for (const entity of untrack(echoedEntities)) {
      for (const one of untrack(() => echoesOn(entity))) {
        if (readShows(one.kind, entity, here) && one.surface === surface && one.state === "sent" && one.write !== null) sent.add(one.write);
      }
    }
    return sent;
  }

  /** A read asked after `sent` went landed: their echoes go, the read shows the state itself. */
  settle(sent: ReadonlySet<number>): void {
    if (sent.size === 0) return;
    for (const entity of echoedEntities()) settleEchoes(entity, (one) => one.write !== null && sent.has(one.write));
  }
}
