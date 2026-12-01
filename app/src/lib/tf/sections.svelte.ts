/**
 * The shell's sections, in one list (#2722, spec #2719): the only module that says what the sections are. Their names,
 * the nav, the map from an address to its section, the launcher's rows and filters and the pages opened ahead all read
 * from here; the shell's memories of where a reader stood are keyed by what this list holds. `house-rules.test.ts`
 * fails on a new enumeration of the sections anywhere else.
 *
 * The built-in sections are fixed. A section can also be added at run time ({@link addSection}): an adapter's page
 * (spec #2719) is a section that exists only while an enabled source fills its role. An added one gets a nav entry
 * after the built-in sections and before *Link sets* and *Time*, where the mockup (`mockups/orchestra/`) has it.
 *
 * A section's special cases (Builds' bubble, Docs' home, Settings' cog, the tabs of Code) stay with the module that
 * draws them, by the section's id: they say what one section does, not which sections there are.
 */

/** One section. */
export interface SectionEntry {
  /** The section's id, and its own page's address: `#/<id>`. */
  readonly id: string;
  /** What the nav, crumbs, *Back to …* and the launcher call it. */
  readonly name: string;
  /** The launcher row's second line: what the section holds. Every section with a way in has one. */
  readonly detail?: string;
  /** The other first segments of an address that belong to the section: a run (`#/build/…`) is Builds'. */
  readonly heads?: readonly string[];
  /**
   * Where its way in is drawn: an entry in the nav, the cog (Settings), only the launcher's row (an adapter's page whose
   * entry the reader hid, #2727), or nowhere (Job, which is a ticket's page).
   */
  readonly shown: "nav" | "cog" | "launcher" | "none";
  /** Its turn among the pages opened ahead of their press (`ahead.ts`), lowest first; none when it is not. */
  readonly ahead?: number;
  /** The launcher's filter on the section (#2425): the grammar's own text, with the space after it. */
  readonly filter?: string;
}

/**
 * The sections the shell is built with. Prototype-6's words for the names; the nav left to right (R-1.1), with Job,
 * which has no entry (spec #2396), after Tickets, whose page it is. Assets follows Monitors, whose monitors watch what
 * it holds (Björn, 2026-11-19: `docs/decisions/2026-11-19-assets-has-a-nav-entry-again.md`). The sections opened ahead
 * are most used first, each a page whose first open was over its line or near it (the ux13-overs pass, 2026-11-15).
 */
const BUILT_IN = [
  { id: "tickets", name: "Tickets", detail: "Every ticket from every configured source", heads: ["ticket"], shown: "nav", ahead: 1, filter: "#t " },
  { id: "job", name: "Job", shown: "none" },
  { id: "inbox", name: "Inbox", detail: "What asks for you: mentions, reviews, failed builds", shown: "nav", ahead: 5, filter: "#i " },
  {
    id: "code",
    name: "Code",
    detail: "Repositories, branches and pull requests",
    // A branch's and a commit's addresses (#816's rows open them) draw on the repository page (#1440); a diff between
    // any two commits of a repository is #2271's.
    heads: ["repo", "pr", "branch", "commit", "diff"],
    shown: "nav",
    ahead: 3,
    filter: "#rp ",
  },
  { id: "builds", name: "Builds", detail: "Pipelines and their runs", heads: ["build"], shown: "nav", ahead: 2, filter: "#b " },
  { id: "docs", name: "Docs", detail: "The wiki's spaces and pages", heads: ["page"], shown: "nav", ahead: 6, filter: "#d " },
  // A secrets source's entries (ADR-0056, #2515). Legacy `#/passwords/...` addresses are `address.ts`' `legacyAddress`.
  { id: "secrets", name: "Secrets", detail: "Your secret entries and their one-time codes", shown: "nav", filter: "#s " },
  { id: "monitors", name: "Monitors", detail: "Uptime checks and their current state", shown: "nav", ahead: 4, filter: "#m " },
  // The asset tree (#871). A route's address (#432) opens it at the asset exposing the route.
  {
    id: "assets",
    name: "Assets",
    detail: "The asset tree: your machines, VMs, containers and services, and what watches them",
    heads: ["asset", "route"],
    shown: "nav",
  },
  { id: "sets", name: "Link sets", detail: "Groups of repos, pipelines and pages shown on tickets by rule", shown: "nav" },
  { id: "time", name: "Time", detail: "Your day, your worklogs and your standup", shown: "nav" },
  { id: "settings", name: "Settings", detail: "Sources, checkouts, time, notifications and the rest", shown: "cog" },
] as const satisfies readonly SectionEntry[];

/** A built-in section. */
export type BuiltInSection = (typeof BUILT_IN)[number]["id"];

/**
 * A place in the main navigation, Settings, which has its cog instead, Job, or a section added at run time. Any string
 * the list holds; the built-in ids stay spelled out for the special cases that name one.
 */
export type Section = BuiltInSection | (string & {});

/** The first built-in section after the added ones: added sections go before *Link sets* and *Time*. */
const AFTER_ADDED = BUILT_IN.findIndex((one) => one.id === "sets");

/**
 * The first segments that are the shell's already, which an added section can't take: those `route.ts` reads before it
 * asks this list (an item's page, a note's, a source's website), and the rooms UI's that `address.ts`' `legacyAddress`
 * still sends on once `route.ts` finds no place at them (`#/sources`, `#/monitor/<id>`, ...), so old bookmarks land.
 */
const SHELL_HEADS: readonly string[] = ["item", "note", "site", "ctx", "sources", "standup", "passwords", "entity", "start-work", "monitor"];

/** The sections added at run time, in the order they came. */
let added = $state.raw<readonly SectionEntry[]>([]);

/** Every section, in the nav's order, the added ones before *Link sets*; Job after Tickets and Settings last. */
export function sections(): readonly SectionEntry[] {
  return [...BUILT_IN.slice(0, AFTER_ADDED), ...added, ...BUILT_IN.slice(AFTER_ADDED)];
}

/** The section `id`, or `undefined` for one the list does not hold. */
export function sectionEntry(id: string): SectionEntry | undefined {
  return sections().find((one) => one.id === id);
}

/** What section `id` is called; the id itself for one the list does not hold. */
export function sectionName(id: string): string {
  return sectionEntry(id)?.name ?? id;
}

/** The nav's entries, left to right (R-1.1). Settings is the cog, not an entry, and Job has none. */
export function navSections(): Exclude<Section, "job" | "settings">[] {
  return sections()
    .filter((one) => one.shown === "nav")
    .map((one) => one.id);
}

/** The sections with a way in (the nav's entries, then the cog, then the hidden pages), in that order: the launcher's rows. */
export function placeSections(): Exclude<Section, "job">[] {
  const all = sections();
  return [...all.filter((one) => one.shown === "nav" || one.shown === "cog"), ...all.filter((one) => one.shown === "launcher")].map((one) => one.id);
}

/** The sections opened ahead of their press, in their turn; added ones after the built-in, in the order they came. */
export function aheadSections(): Section[] {
  return sections()
    .filter((one) => one.ahead !== undefined)
    .sort((left, right) => left.ahead! - right.ahead!)
    .map((one) => one.id);
}

/** The section an address's first segment belongs to, or `undefined`. */
export function sectionOfHead(head: string): Section | undefined {
  return sections().find((one) => one.id === head || one.heads?.includes(head))?.id;
}

/** The launcher's filter on section `id`, or `""` where it has none. */
export function sectionFilterText(id: string): string {
  return sectionEntry(id)?.filter ?? "";
}

/** Whether section `id` was added at run time ({@link addSection}): an adapter's page, whose address may carry view state. */
export function isAddedSection(id: string): boolean {
  return added.some((one) => one.id === id);
}

/** The section whose launcher filter is `text`, or `undefined`. */
export function sectionWithFilter(text: string): Section | undefined {
  return sections().find((one) => one.filter === text)?.id;
}

/** What an added section says of itself: a nav entry, opened ahead when `ahead` says so, or no entry when `hidden`. */
export interface AddedSection {
  readonly id: string;
  readonly name: string;
  readonly detail: string;
  readonly heads?: readonly string[];
  readonly ahead?: boolean;
  /** No nav entry (#2727): its addresses still open, and the launcher still lists it. */
  readonly hidden?: boolean;
}

/**
 * Add a section at run time, with a nav entry after the built-in sections and before *Link sets* and *Time* (none when
 * `hidden`); returns
 * what takes it away again. Refuses an id or head that is already an address of the shell's: the address would be read
 * as two places. Every reader of the list follows it at once: the nav, the launcher, the addresses, crumbs and `Esc`.
 */
export function addSection(section: AddedSection): () => void {
  const heads = [section.id, ...(section.heads ?? [])];
  for (const head of heads) {
    if (head === "" || /[/#]/.test(head)) throw new Error(`a section's address needs a plain first segment, not ${JSON.stringify(head)}`);
    if (SHELL_HEADS.includes(head) || sectionOfHead(head) !== undefined) throw new Error(`#/${head} is already an address of the shell's`);
  }
  const entry: SectionEntry = {
    id: section.id,
    name: section.name,
    detail: section.detail,
    heads: section.heads ?? [],
    shown: section.hidden ? "launcher" : "nav",
    ...(section.ahead ? { ahead: Number.MAX_SAFE_INTEGER } : {}),
  };
  added = [...added, entry];
  return () => {
    added = added.filter((one) => one !== entry);
  };
}

/** Tests only: no section added. */
export function forgetAddedSections(): void {
  added = [];
}
