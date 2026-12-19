import type { FilesInRepo } from "../ipc";
/**
 * The launcher's state machine: debounce, sequencing, selection.
 *
 * Everything here is a rule that a component cannot be trusted to reproduce by
 * hand, and every one of them is a bug somebody has shipped before:
 *
 * - **90 ms debounce**, so a five-letter word is two queries and not five: the first key after the box settled is
 *   asked at once, and the keys typed within 90 ms of a query, or while it is out, wait until they pause.
 * - **A monotonic request id**, so a slow query that lands *after* a faster,
 *   newer one is dropped rather than applied. Without it the rows under the
 *   cursor change to an older answer and the box reads as "jumping" — the
 *   nastiest kind of bug, because it only appears when the corpus is big
 *   enough for two queries to overtake each other.
 * - **The selection resets to the first row on every new answer**, because the
 *   row that was under the cursor is not in the new list.
 * - **The list keeps what it drew until the answer to the box's text lands** (2026-11-16,
 *   `docs/decisions/2026-11-16-two-letters-by-names-and-keys-wait-for-their-answer.md`): the board after the first
 *   key, the answer before while a word grows. Never a wait line in the place of rows, and no line at all for a
 *   wait under {@link WAIT_SAID_MS}. While the answer is {@link Session.owed}, the keys that act on a row wait for
 *   it (`Launcher.svelte`), so what a row of keys opens does not depend on how fast it was typed.
 *
 * A `.svelte.ts` module: `$state` is compiler syntax, and only files with this
 * suffix are compiled by `vite-plugin-svelte`.
 */
import { untrack } from "svelte";

import {
  type FavouriteTarget,
  type FilterSuggestions,
  type LauncherHome,
  type SearchQuery,
  type SearchResponse,
  type SmartListSummary,
  type UrlMatch,
  ipcErrorMessage,
  noFilters,
} from "../ipc";
import { PLACEHOLDER_MS } from "../detail/view-read";
import type { LauncherAction } from "./actions";
import { type BoardExtras, type LauncherMode, type LauncherRow, flatten, modeOf } from "./rows";
import { SYNTAX } from "./syntax";
import { pastedUrl } from "./url";

/** How long the box waits after the last keystroke. */
export const DEBOUNCE_MS = 90;

/**
 * How long the box waits in silence for an answer before it says so: the app's one threshold for a read (#703,
 * `detail/view-read.ts`). Under it the list keeps what it drew, or its place where it drew nothing, and an answer
 * lands with no line before it: a line drawn for the frame or two a search takes and then swapped for its rows was
 * the flicker on the first key. Over it the rows kept are dimmed, since they answer older text, and a list that
 * drew nothing says what it waits for. Counted from the last change of the box's text, so typing a long word at
 * speed is no wait.
 */
export const WAIT_SAID_MS = PLACEHOLDER_MS;

/** How many rows one answer may carry. The engine clamps to 200 anyway. */
export const SEARCH_LIMIT = 40;

/**
 * What the engine is asked for the words in the box. A developer writes a pull request as *PR 142*, and the engine would look
 * for the word *PR* in its titles (F-066), so that form asks for pull requests holding 142, in the grammar's own `#p`. The box
 * keeps what was typed. Anything else goes as typed: the grammar stays the engine's.
 */
export function askedAs(raw: string): string {
  const number = /^\s*(?:pr|pull request)(?:\s+#?|#)(\d+)\s*$/i.exec(raw)?.[1];
  return number === undefined ? raw : `#p ${number}`;
}

/** The IPC the session drives. Injected so tests need no bridge. */
export interface SessionPorts {
  search(query: SearchQuery): Promise<SearchResponse>;
  launcherHome(): Promise<LauncherHome>;
  /**
   * What a pasted link names — `resolve_url` (#496).
   *
   * **Optional, and its absence is the switch.** A session with no resolver
   * never leaves the search path: an absolute URL typed into it is a query
   * like any other, which is what the two link pickers built on this class
   * want (`detail/LinkDialog.svelte`, `notes/NoteView.svelte`) — they are
   * choosing a target from the corpus, and a paste there is not a request to
   * navigate anywhere. The launcher passes one, and it is the launcher that
   * draws the two outcomes.
   */
  resolveUrl?(url: string): Promise<UrlMatch | null>;
  /** The files of a repository the words find, for the pane (the everything-search decisions, D11); none when omitted. */
  searchFiles?(repository: string, raw: string): Promise<FilesInRepo>;
  /**
   * Save the box's current query as a list, and the two writes that keep the
   * lists tidy afterwards — `create_smart_list`, `rename_smart_list`,
   * `delete_smart_list` (#506).
   *
   * **Optional as a group, and their absence is the switch**, exactly as
   * {@link SessionPorts.resolveUrl}'s is: the two link pickers built on this
   * class (`detail/LinkDialog.svelte`, `notes/NoteView.svelte`) are choosing a
   * target from the corpus and have no lists to save anything to, so they pass
   * none and {@link Session.canSave} is false there. The launcher passes all
   * three, and it is the launcher that draws the controls.
   */
  createSmartList?(label: string, query: string): Promise<SmartListSummary>;
  renameSmartList?(id: string, label: string): Promise<void>;
  deleteSmartList?(id: string): Promise<void>;
  /**
   * *Favourite* and *Unfavourite* (#2428) — `add_favourite`,
   * `remove_favourite`. Optional as a pair, as the list writes are: the link
   * pickers pass none and favourite nothing.
   */
  addFavourite?(target: FavouriteTarget): Promise<void>;
  removeFavourite?(target: FavouriteTarget): Promise<void>;
  /**
   * The values the box suggests after `kind:`, `source:` and `under:` —
   * `filter_suggestions` (#601).
   *
   * **Optional, and its absence is the switch**, as {@link
   * SessionPorts.resolveUrl}'s is: the two link pickers built on this class
   * pass none and draw no suggestions; the launcher passes it.
   *
   * `under` is the `under:` value being typed: the engine answers the
   * parents by that prefix (#761). `parentsOnly` asks for the parents alone,
   * `kinds` and `sources` coming back empty (#768): the session sets it on
   * every read after an opening's first, which already holds those two.
   */
  filterSuggestions?(under?: string, parentsOnly?: boolean): Promise<FilterSuggestions>;
}

export interface SessionOptions extends SessionPorts {
  actions?: LauncherAction[];
  debounceMs?: number;
  /**
   * Whether each query asks for *Titles* (#2430), read when it is sent. The
   * launcher passes the reader's choice; the link pickers built on this class
   * pass none and search everything, as they always have.
   */
  titles?: () => boolean;
}

export class Session {
  #ports: SessionPorts;
  #debounceMs: number;
  #titles: () => boolean;
  #timer: ReturnType<typeof setTimeout> | undefined;
  /** When the last query was sent and the last key typed (`Date.now()`), so a key typed long after both reads at once. */
  #sentAt = 0;
  #keyAt = 0;

  /**
   * The last id handed out, and the newest id whose answer has been applied.
   *
   * Two counters and not one: `#issued` orders the requests, `#applied` is
   * what makes a late answer to an older request droppable. A single "is this
   * the latest" check against `#issued` would also drop a *correct* answer
   * that merely raced the next keystroke's timer.
   */
  #issued = 0;
  #applied = 0;

  raw = $state("");
  response = $state<SearchResponse | null>(null);
  /**
   * The text the list answers: `""` for the board, the text {@link response} was asked with, and `null` where the
   * list has drawn nothing yet (an opening that starts on words, a search that failed). It trails {@link raw} by
   * the answer that is owed, and is what the panel and its rows are read from: until the answer lands the list is
   * what it was.
   */
  #answered = $state<string | null>("");
  /** Whether {@link response} was asked of *Titles*: ⌘D changes the scope at once, and the list when it is answered. */
  #answeredTitles = $state(false);
  /** A query waits for the keys to pause. With {@link pending}, the answer to the box's text is {@link owed}. */
  #scheduled = $state(false);
  /** The board's first read is out: the empty box has nothing to draw yet. */
  #boardOut = $state(false);
  /**
   * The wait has lasted {@link WAIT_SAID_MS} and may be said: the rows the list kept are dimmed, and a list that
   * drew nothing says what it waits for.
   */
  late = $state(false);
  #lateTimer: ReturnType<typeof setTimeout> | undefined;
  /**
   * The absolute URL the box currently holds, or `null` when it holds a query
   * (#496).
   *
   * Set the moment the box is read, before anything is sent, because it
   * decides *which* backend read happens — the box is either a search or a
   * link, never both. It is what {@link mode} answers `"url"` on.
   */
  url = $state<string | null>(null);
  /**
   * What the resolver said about {@link url}, or `null` while it is still
   * being asked.
   *
   * Two levels of `null` and they are different answers, which is why the
   * outer one is a wrapper rather than the match itself: `urlAnswer === null`
   * is *still asking*, and `urlAnswer.match === null` is *the mirror does not
   * hold this link* — the miss, and the only state that offers *Open in
   * browser*. Collapsed into one field, a paste would flash the miss for as
   * long as the round trip takes.
   */
  urlAnswer = $state<{ match: UrlMatch | null } | null>(null);
  home = $state<LauncherHome | null>(null);
  error = $state<string | null>(null);
  pending = $state(false);
  selected = $state(0);
  actions = $state<LauncherAction[]>([]);
  /**
   * The shell's live inbox (#1418), set by the launcher from its props. The
   * empty box no longer draws it (#2421); `#i` answers from it (#2423).
   */
  extras = $state<BoardExtras>({ inbox: null });
  /**
   * The id of the list the query in the box was just saved as, or `null`.
   *
   * A statement about the *current* query, so every path that changes the box
   * clears it — otherwise a control would go on saying "Saved" over a query
   * nobody has saved.
   */
  savedId = $state<string | null>(null);
  /**
   * The values the box can suggest, or `null` until they are read (#601).
   *
   * Read **only when first needed** — the first time the box holds a
   * `kind:`, `source:` or `under:` token being typed — so a reader who never
   * types one never pays for the read, and a reopened launcher sees the
   * values that exist then. The parents are asked again for each `under:`
   * value typed (#761): the engine answers them by prefix, and the box
   * narrows the last answer itself until the next one lands. The kinds and
   * the sources are read once per opening (#768); a later read asks for the
   * parents alone and keeps the opening's two lists.
   */
  suggestions = $state<FilterSuggestions | null>(null);
  /** The `under:` prefix last asked for, or `null` before the first read. */
  #suggestionsFor: string | null = null;
  /** The opening's first read, whose kinds, sources and ticket-key values every later answer keeps. */
  #lists: Promise<Pick<FilterSuggestions, "kinds" | "sources" | "fields">> | null = null;
  /** A read failed: nothing is asked again until the next opening. */
  #suggestionsFailed = false;
  /** Orders the reads, so a late answer to an older prefix is dropped. */
  #suggestionsIssued = 0;
  #suggestionsApplied = 0;

  constructor(options: SessionOptions) {
    this.#ports = options;
    this.#debounceMs = options.debounceMs ?? DEBOUNCE_MS;
    this.#titles = options.titles ?? (() => false);
    this.actions = options.actions ?? [];
  }

  /**
   * Whether the answer to what the box holds is still to come: a query waits for the keys to pause, or one is
   * out. The list is then what it was, and a key that acts on a row waits (`Launcher.svelte`).
   */
  get owed(): boolean {
    return this.#scheduled || this.pending;
  }

  /** The text the list answers: the box's, less the answer that is {@link owed}. */
  get answered(): string {
    return this.#answered ?? this.raw;
  }

  get answeredTitles(): boolean {
    return this.#answeredTitles;
  }

  /**
   * Whether the list holds rows of an older text while the answer is {@link owed} and {@link late}: what the
   * launcher dims. A list that drew nothing has no rows to dim, and says its wait instead.
   */
  get outdated(): boolean {
    if (!this.late || !this.owed || this.mode === "url") return false;
    return this.mode === "board" ? this.home !== null : this.response !== null;
  }

  get mode(): LauncherMode {
    // A pasted link takes the panel once its lookup has answered, or has been waited on long enough to say so,
    // or where the list had drawn nothing; until then the list is what it was.
    if (this.url !== null && (this.urlAnswer !== null || this.late || this.#answered === null)) return "url";
    return modeOf(this.answered, this.response);
  }

  /**
   * The rows, flattened once for each answer and not on every read (the ux30 Windows pass, 2026-11-23): the launcher
   * reads them ten times in a key's update, and each read flattened the answer again, 27 ms of a key's 100 at CPU 4x in
   * WebView2 on Björn's PC. Lazy, so `#titles` is set before the first read.
   */
  #rows = $derived.by(() =>
    flatten({
      mode: this.mode,
      response: this.response,
      home: this.home,
      actions: this.actions,
      syntax: this.syntax,
      extras: this.extras,
      titles: this.#titles(),
      raw: this.answered,
    }),
  );

  get rows(): LauncherRow[] {
    return this.#rows;
  }

  /**
   * The `?` card's rows. `note:` is dropped while *Show notes and quick
   * capture* is off (#1036, R-13a.6): the search finds no note then, so the
   * card must not offer it. Until the board has answered the card is whole.
   */
  get syntax(): typeof SYNTAX {
    return this.home?.notes_shown === false ? SYNTAX.filter((e) => e.prefix !== "note") : SYNTAX;
  }

  /** The row `Enter` opens, if there is one. */
  get current(): LauncherRow | null {
    return this.rows[this.selected] ?? null;
  }

  /** A keystroke: remember it and schedule the query. */
  type(raw: string): void {
    this.raw = raw;
    this.savedId = null;
    this.#waitFrom();
    this.#schedule();
  }

  /** Replace the box's contents and query immediately — a clicked chip. */
  set(raw: string): void {
    this.raw = raw;
    this.savedId = null;
    this.#cancel();
    this.#waitFrom();
    void this.run();
  }

  /**
   * A new opening on `query`: the list holds nothing of the opening before. An empty box is the board, at once;
   * words draw when their answer lands, and nothing until then.
   */
  begin(query: string): void {
    this.response = null;
    this.#answered = null;
    this.set(query);
  }

  /**
   * Ask now what the box holds, if its query still waits for the keys to pause: a key that acts on the answer
   * says the typing is done.
   */
  flush(): void {
    if (this.#timer === undefined) return;
    this.#cancel();
    void this.run();
  }

  /**
   * The same words asked again at once, under a mode that changed (*Titles*
   * or *Everything*, #2430). Unlike {@link Session.set} the query is the one
   * it was, so a list just saved from it stays saved: a saved list keeps the
   * text, never the mode.
   */
  rerun(): void {
    this.#cancel();
    void this.run();
  }

  /** Move the cursor, clamped. The list does not wrap: a launcher whose
   *  selection jumps from the last row back to the first loses the reader. */
  move(delta: number): void {
    const last = this.rows.length - 1;
    if (last < 0) {
      this.selected = 0;
      return;
    }
    this.selected = Math.min(last, Math.max(0, this.selected + delta));
  }

  /**
   * Whether this session can save what is in the box as a list.
   *
   * Four things: a caller that supplied the write, a query to save, an answer
   * to it, and an answer the backend could save. Without an answer there is
   * nothing to save — nothing has answered yet, or the search failed and the
   * box shows its error line. The mode is what keeps the control off the `>`
   * palette, the `?` card and a pasted link. The prefix check keeps it off the
   * one that draws as results and that `saved::create` still refuses: a
   * worklog query (`t `), #1413. (`list:` was the other until #2423 retired
   * it; a saved list is applied by its own text now.)
   *
   * **Ruling P2 holds for the parse, not for the rule.** Both the mode and the
   * prefix are read off the *backend's own interpretation* of the query (the
   * same field `modeOf` reads for `?` and `>`), so no prefix is recognised
   * here. The rule that a worklog query cannot be saved is `saved::check`'s,
   * and this name is the case of it the box can reach; a prefix `check` starts
   * refusing is refused by name until it is added here.
   */
  get canSave(): boolean {
    const prefix = this.response?.interpreted.prefix;
    return (
      this.#ports.createSmartList !== undefined &&
      this.raw.trim() !== "" &&
      this.response !== null &&
      this.mode === "results" &&
      prefix !== "time"
    );
  }

  /**
   * Save what is in the box, under `label`, and ask the box again.
   *
   * The id the backend generated is remembered in {@link Session.savedId} so
   * the control can say it worked; the next keystroke clears it, because it is
   * a statement about *this* query.
   */
  async saveCurrent(label: string): Promise<void> {
    const create = this.#ports.createSmartList;
    if (!create) return;
    await this.#write(async () => {
      this.savedId = (await create(label, askedAs(this.raw))).id;
    });
  }

  /** Rename a saved list and ask the box again; whether the backend took it. */
  async renameList(id: string, label: string): Promise<boolean> {
    const rename = this.#ports.renameSmartList;
    if (!rename) return false;
    return this.#write(() => rename(id, label));
  }

  /** Delete a saved list and ask the box again; whether the backend took it. */
  async deleteList(id: string): Promise<boolean> {
    const remove = this.#ports.deleteSmartList;
    if (!remove) return false;
    return this.#write(async () => {
      await remove(id);
      if (this.savedId === id) this.savedId = null;
    });
  }

  /**
   * Favourite (`on`) or unfavourite `target`, then read the board again, so
   * the empty box draws the block as the backend now has it (#2428). The
   * board, whatever the box holds: the favourites are the board's, and the
   * sheet's *Favourite* or *Unfavourite* reads them. Whether the backend took
   * it; a refusal is in {@link Session.error}.
   */
  async favourite(target: FavouriteTarget, on: boolean): Promise<boolean> {
    const write = on ? this.#ports.addFavourite : this.#ports.removeFavourite;
    if (!write) return false;
    try {
      await write(target);
      this.error = null;
    } catch (cause) {
      this.error = ipcErrorMessage(cause);
      return false;
    }
    await this.loadHome();
    return true;
  }

  /**
   * One write to the lists, then a **re-read** of what the box shows: the
   * query in it asked again (a `#l` answer draws the renamed or deleted list
   * as the backend now has it), or the board for an empty box.
   *
   * Never a patch of the answer in place: a hand-patched array is a second
   * opinion about what the backend holds. The re-read is one round trip on a
   * gesture a reader makes by hand, which is not the ⌘K budget.
   */
  async #write(write: () => Promise<void>): Promise<boolean> {
    try {
      await write();
      this.error = null;
    } catch (cause) {
      this.error = ipcErrorMessage(cause);
      return false;
    }
    if (this.raw.trim() === "") await this.loadHome();
    else await this.run();
    return true;
  }

  /**
   * Read the suggestion lists, with the parents for the `under:` prefix
   * `under` (`""` for a token that is not an `under:` one).
   *
   * Asked once per prefix: the same value typed again, or a `kind:` token
   * after an empty `under:`, asks nothing. Newest request wins, the way
   * {@link Session.run}'s counter makes it: an answer to an older prefix that
   * lands after a newer one is dropped.
   *
   * A failure leaves {@link Session.suggestions} as it was for the rest of
   * the opening and says nothing: suggestions are a help to typing, the query
   * still runs without them, and the error line belongs to the query's own
   * answer.
   */
  async loadSuggestions(under = ""): Promise<void> {
    const read = this.#ports.filterSuggestions;
    if (!read || this.#suggestionsFailed || this.#suggestionsFor === under) return;
    this.#suggestionsFor = under;
    const id = ++this.#suggestionsIssued;
    try {
      let answer: FilterSuggestions;
      if (this.#lists === null) {
        const first = read(under, false);
        this.#lists = first.then(({ kinds, sources, fields }) => ({ kinds, sources, fields }));
        // A failed first read is reported by the `await` below; this copy of
        // it has no other reader when no second read follows.
        this.#lists.catch(() => {});
        answer = await first;
      } else {
        // The parents alone, beside the opening's read if it is still in flight.
        const [lists, next] = await Promise.all([this.#lists, read(under, true)]);
        answer = { ...lists, parents: next.parents };
      }
      if (id <= this.#suggestionsApplied) return;
      this.#suggestionsApplied = id;
      this.suggestions = answer;
    } catch {
      // Not asked again until the next opening: a read that failed once on
      // this keystroke would fail on the next one too.
      this.#suggestionsFailed = true;
    }
  }

  /** Load the board. Called once when the overlay opens. */
  async loadHome(): Promise<void> {
    // Only the first read is a wait: a later one redraws a board that is on screen. Read untracked: the launcher
    // calls this from the effect that opens it, which must not run again because the board arrived.
    if (untrack(() => this.home === null)) {
      this.#boardOut = true;
      this.#waitFrom();
    }
    try {
      this.home = await this.#ports.launcherHome();
      this.error = null;
    } catch (cause) {
      this.error = ipcErrorMessage(cause);
    } finally {
      this.#boardOut = false;
      this.#settled();
    }
  }

  /**
   * Ask the backend, now.
   *
   * An empty box asks nothing: the board is already loaded, and a query with
   * neither text nor a filter is one the engine refuses anyway.
   */
  async run(): Promise<void> {
    this.#sentAt = Date.now();
    if (this.raw.trim() === "") {
      // The clear is the newest answer (#1668): a search still in flight for
      // the text just cleared is older than it, so when it lands it is
      // dropped rather than written back under an empty box.
      this.#applied = ++this.#issued;
      this.#clear();
      this.pending = false;
      this.#settled();
      return;
    }
    // Before the query is sent, and never as a branch of the grammar (spec
    // #491): a link is not a search, and handing one to the FTS engine would
    // answer with whatever words happen to be in the host.
    const resolveUrl = this.#ports.resolveUrl;
    if (resolveUrl) {
      const url = pastedUrl(this.raw);
      if (url !== null) {
        await this.#resolve(url, resolveUrl);
        return;
      }
    }
    this.url = null;
    this.urlAnswer = null;
    const id = ++this.#issued;
    const asked = this.raw;
    const titles = this.#titles();
    this.pending = true;
    if (this.#lateTimer === undefined && !this.late) this.#waitFrom();
    try {
      const response = await this.#ports.search({
        raw: askedAs(asked),
        limit: SEARCH_LIMIT,
        // `noFilters()` rather than the literal: the shape is the bridge's, so
        // a dimension added to `SearchFilters` is one edit there and none here.
        filters: noFilters(),
        titles,
      });
      // The whole point of the counter. A stale answer is dropped *silently*:
      // a newer one is already on screen and there is nothing to report.
      // The second half is what a counter cannot see: a paste issued after
      // this query has already put a link in the box, and an answer applied
      // over it would put results behind a panel that is not showing them.
      if (id <= this.#applied || this.url !== null) return;
      this.#applied = id;
      this.response = response;
      this.#answered = asked;
      this.#answeredTitles = titles;
      this.error = null;
      this.selected = 0;
    } catch (cause) {
      if (id <= this.#applied) return;
      this.#applied = id;
      this.error = ipcErrorMessage(cause);
      this.response = null;
      this.#answered = null;
    } finally {
      // Only the newest request may clear the spinner, or an overtaken slow
      // answer would say "done" while a newer query is still in flight.
      if (id === this.#issued) {
        this.pending = false;
        this.#settled();
      }
    }
  }

  /**
   * Stop the pending timer and forget the paste. Called when the overlay
   * closes.
   *
   * **The box is emptied too, and only for a paste.** A query and its answer
   * survive a close on purpose — reopening the launcher shows what was last
   * searched for. A paste has no such state to come back to: it has already
   * been opened or handed to the browser, and what makes the difference
   * structural rather than cosmetic is that the answer is what the launcher
   * *navigates on*. Left behind, it would either re-navigate on the next
   * opening or sit in a box that says it is searching with nothing in flight.
   */
  dispose(): void {
    this.#cancel();
    clearTimeout(this.#lateTimer);
    this.#lateTimer = undefined;
    this.late = false;
    // Read again on the next opening: the values that exist may have moved.
    this.#suggestionsFor = null;
    this.#suggestionsFailed = false;
    this.#lists = null;
    this.suggestions = null;
    // Whatever else survives a close, this does not: it is a statement about
    // the query in the box, and the paste branch below empties the box. Left
    // set, a reopened launcher would read "Saved as list" over a query nobody
    // saved this time.
    this.savedId = null;
    if (this.url !== null) {
      this.raw = "";
      this.#clear();
    }
  }

  /**
   * Ask the resolver what a pasted link names.
   *
   * Sequenced by the same two counters the search is, and for the same reason:
   * a reader who pastes a second link over the first must not be navigated to
   * whichever answer the network returned last.
   */
  async #resolve(
    url: string,
    resolveUrl: (url: string) => Promise<UrlMatch | null>,
  ): Promise<void> {
    const id = ++this.#issued;
    this.url = url;
    this.urlAnswer = null;
    this.pending = true;
    if (this.#lateTimer === undefined && !this.late) this.#waitFrom();
    // The list keeps what it drew until the lookup answers (`mode`): its rows go with the answer, not before it.
    const answered = () => {
      this.#applied = id;
      this.response = null;
      this.#answered = null;
      this.selected = 0;
    };
    try {
      const match = await resolveUrl(url);
      if (this.#stale(id, url)) return;
      answered();
      this.urlAnswer = { match };
      this.error = null;
    } catch (cause) {
      if (this.#stale(id, url)) return;
      answered();
      this.error = ipcErrorMessage(cause);
      this.urlAnswer = null;
    } finally {
      if (id === this.#issued) {
        this.pending = false;
        this.#settled();
      }
    }
  }

  /**
   * Whether the answer to request `id` about `url` is worth applying.
   *
   * **Two questions, and the counter answers only one of them.** `#applied`
   * orders the answers, which is enough for a read whose result is *drawn* --
   * a stale one is replaced by the newer one already on screen. A resolved
   * paste is not drawn: the launcher **navigates** on it. So an answer that
   * arrives after the reader has typed the link back into a query would open
   * an entity nobody asked for and close the box over it, and the counter
   * cannot see that: the query bumps `#issued` but does not touch `#applied`
   * until its *own* answer lands, so a resolver that beats a slow search sails
   * through the ordering check. The box itself is what closes it -- the answer
   * is good only while the box still holds the URL it was asked about.
   */
  #stale(id: number, url: string): boolean {
    return id <= this.#applied || this.url !== url;
  }

  /** Everything an empty box has nothing to say about: the list is the board. */
  #clear(): void {
    this.response = null;
    this.#answered = "";
    this.url = null;
    this.urlAnswer = null;
    this.selected = 0;
  }

  /** The wait counts from now: the box's text changed, or a read began with no count running. */
  #waitFrom(): void {
    clearTimeout(this.#lateTimer);
    this.late = false;
    this.#lateTimer = setTimeout(() => {
      this.#lateTimer = undefined;
      if (this.owed || this.#boardOut) this.late = true;
    }, WAIT_SAID_MS);
  }

  /** A read ended: with nothing left to wait for, the wait is over and unsaid. */
  #settled(): void {
    if (this.owed || this.#boardOut) return;
    clearTimeout(this.#lateTimer);
    this.#lateTimer = undefined;
    this.late = false;
  }

  #schedule(): void {
    this.#cancel();
    // The first key after the box settled is asked at once (the broad-filters pass, 2026-11-13): the debounce made it
    // wait 90 ms for keys that were not coming. One typed within the debounce of the last query, or while one is out,
    // waits as before, so the rest of a word typed at speed is one query.
    const at = Date.now();
    const settled = !this.pending && at - Math.max(this.#sentAt, this.#keyAt) >= this.#debounceMs;
    this.#keyAt = at;
    if (settled) {
      void this.run();
      return;
    }
    this.#scheduled = true;
    this.#timer = setTimeout(() => {
      this.#timer = undefined;
      this.#scheduled = false;
      void this.run();
    }, this.#debounceMs);
  }

  #cancel(): void {
    if (this.#timer !== undefined) {
      clearTimeout(this.#timer);
      this.#timer = undefined;
    }
    this.#scheduled = false;
  }
}
