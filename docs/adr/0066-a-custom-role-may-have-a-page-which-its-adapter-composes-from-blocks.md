---
status: accepted
---

# A custom role may have a page, which its adapter composes from blocks

Widens [ADR-0029](0029-the-shell-draws-a-role-never-a-source.md) and [ADR-0020](0020-a-source-draws-the-views-of-its-own-kinds.md). Spec #2719, origin #2635, the grilling of 2026-11-30 over the clickdummy in `mockups/orchestra/`. Accepted with #2720 (2026-11-30).

## Why

An external adapter can sync the items of a system no built-in role fits, such as an integration server's processes, scenarios and channels. All they get is a detail that opens when the reader finds one: no nav entry, no list, no page. ADR-0029 gives a custom role no surface of its own and rejects an adapter shipping its own UI, so a working place for a new kind of system can only be built into knobas, one system at a time, in a knobas release. Björn wants it to come with the adapter.

## Decided

### The page is a custom role's surface

- **A custom role may declare one [adapter page](../../CONTEXT.md#adapter-page), with the name its nav entry carries.** One page per role, shared by every source of the adapter that passes the role's checks. ADR-0029's rule stands otherwise: the shell draws a role, never a source.
- **The page is a section like the built-in ones.** It has a place its nav entry comes back to and is kept open, and where it is opened ahead of its first press it reads only the mirror. The sections the shell knows become the fixed ones plus the installed pages, read from one list, and every place that enumerates sections takes them from that list.
- **The nav entry shows only while an enabled source fills the role**, after the built-in sections and before *Link sets* and *Time*. A switch in Settings hides it.
- **The entry may carry two counts**, amber for items in a state that waits for the reader and red for items that failed, with the bubble the top bar draws for Builds. A kind declares which tones of its state chip count. knobas counts the live items by tone from the mirror, per source, so a closed page sends no request for them. A reader's tone override moves the count with the chip, and the count is read again when a run or a refresh changed the source's items. A switch per source, on by default, takes that source out of the nav's counts; the page's rail keeps its counts either way. These count a state, not an unread mark: ADR-0063's marks are a run's. *Amended 2026-12-18 (#3020, [ADR-0073](0073-an-adapter-s-item-is-unread-until-opened-or-marked.md)): a tone the kind says can be read counts the items with no mark.*

### The adapter composes, knobas draws

- **Each address on the page is answered as a [source view](../../CONTEXT.md#source-view)**, from the same blocks as an item's detail. An adapter ships no markup, no style and no script.
- **One vocabulary, additive, with general names.** This decision adds blocks and leaves the existing ones as they are. A new block has a general name and data shape, and an item's detail may use it too. What the first slice adds: a page head (crumbs, a title with a state chip, a sub line, facts, a toolbar, tabs that are addresses), blocks that arrange others (columns with typed tracks, a stack, a side panel that stays in view), a table with typed columns, filters bound to keys of the view state, and a note. Every block and every field of one is a frozen surface, additive only. ADR-0020 froze the vocabulary itself.
- **Values and sizes are typed.** A value is an instant, a duration, a size, a count or a tone from the five, never a string the adapter formatted. A size is a typed number: a fraction, pixels, a least and a most, a wrap width. The shell applies sizes in its one sanctioned way and stacks columns on a narrow window, so no adapter's layout breaks the reader's. No string of an adapter's reaches markup or a style. ADR-0020's rule 5 already keeps one out of markup.
- **The rail is its own answer, per source**, not a block inside a view: rows with a label, a fold, a tone mark, up to three counts by tone, and the address each opens. An adapter answers it for one source at a time and never learns its sibling sources.
- **The *Live* control, the echo, the held line and the keys are the shell's** and no block's. `/`, `J`, `K`, `R` and `L` mean the same on every adapter page. An adapter declares no keys.
  *Amended 2026-12-13 (spec #2939, #2943, [the ruling of that day](../decisions/2026-12-13-j-and-k-walk-the-steps.md)): on a tab whose view draws *Step by step*, `J` and `K`, and `↓` and `↑`, open the next and the previous step, and `⇧J` and `⇧K` walk the list the page was opened from, keeping the tab, as `J` and `K` do on every other tab. They are still the shell's: no block carries a key, and the block's `pick` names only the view-state key that holds the open step.*

### Addresses and view state

- **An address is the page, the source, a path the adapter owns, and the view state.** knobas owns the view state (pills, search, range, the open tab, what is picked), keeps it in the address and hands it to every read. Every address can be copied, reloaded and gone back to.
  *Amended 2026-12-01 (#2729): the page names the keys of its view state in the descriptor, `"page": {"name", "state_keys"}`, constants like its name. knobas hands every read only those keys, a value at most 256 characters, a key's values sorted and once each, so a pasted address with a key the page never named reads as the screen it names, and one screen is held once (ADR-0042). The values are the reader's and live only in the address; the adapter keeps nothing between two reads. The field is not `keys`, which above means the keyboard's.*
  *Amended 2026-12-01 (#2770, the early review's ruling on "what is picked"): what is picked is a pick that changes what the adapter draws, such as the rail's scope or the row a side panel shows, and the adapter names a key of the view state for it, which a row's or a rail row's address sets. A table's picked row, the one the arrows move and `Enter` opens, is the table's own press under the next point: it asks nothing of the source and is not in the address, since a key that changed with every arrow would read the source on every arrow. A walk back to the list (`Esc`) picks the row last stood at again.*
- **A press that needs nothing new from the source is the block's own**: it calls nobody and is answered in the frame after it. A press that changes what is asked of the source changes the address and reads.
- **A kind may declare the address its items open at.** Such an item opens there from the launcher, a job and a link. A kind that declares none opens its detail as before.
- **An address need not be an item.** A channel, a check or the page itself has an address without being synced.

### Writes from a page

- **A page's action is a [source action](../../CONTEXT.md#source-action)** (ADR-0029). Its target is an item where the thing is one, and otherwise the page address it was pressed on. Order is promised per target.
- **A write whose target is an address is never held for a changed target**, since the mirror has no record to compare. It is held when it was sent and never answered, as every source action is.
- **The echo is the shell's existing one**, found by the write's target: *queued*, *sent*, then gone when a read shows the state.
- ***Ask before every write* is a switch per source, off by default.** With it on, an action that declares no dialog asks in a sentence the shell builds from the action's label and its target's title. An action that declares a dialog asks in the adapter's sentence, as before.

### The interface and install

- **The page is a capability of the shared adapter interface**, with defaults that mean no page, so a built-in adapter could bring one later by the same route. None does in spec #2719.
- **It crosses to an external adapter in the three ways ADR-0065 names.** Constants in the descriptor: a custom role's page, and for a kind the address its items open at, the tones that count on the nav, and whether its items expire ([ADR-0068](0068-a-kind-may-declare-that-its-items-expire.md)). Reads of the source: the rail of one source, the view of one address with its view state, and rows older than what the mirror keeps. Draws with no network: the rail and the view of an address as far as the mirror's records can draw them ([ADR-0067](0067-a-shown-page-is-watched-and-a-watch-may-write-the-mirror.md)).
  *Amended 2026-12-15 (#2982): one more read of the source, the children of a call tree's row the view sent `unsent`, read when the reader opens it and stored nowhere (`page-branches.page-branch`, 1.17.0, looked up as optional).*
- **One new interface version, `knobas:adapter@1.9.0`, additive.** 1.8.0 is first frozen in the SDK beside the older worlds, which it is not when this is decided. A component built against an earlier version keeps loading, with no page. Every new method is listed as carried in the parity guard in the change that adds it.
- **A page is no permission.** The install preview says that the adapter adds a page and what it is called, and the confirm hash covers it.
- **Install and update check the declaration** and refuse it with a message that names the fault: the page belongs to a custom role the adapter claims, a kind's address is well formed, and the tones that count exist in the kind's state map.

## Rejected

- **A sandboxed frame for the page.** ADR-0029's reasons stand: a second sandbox beside the WASM one that ignores the app's theme. It would sit outside the shell's keys and dialogs too, which this decision keeps the shell's. It stays open only as a single block inside a page, later, when a real adapter needs something no block can draw.
- **A page shipped inside knobas as a built-in role's frame**, as ADR-0022 did for Builds and Docs. Every new kind of system would wait for a knobas release, which is what this decision exists to end.
- **The adapter's items drawn as runs in Builds.** A process looks like a run, but a scenario's channels, its landscape and the server have no place in the CI role, and the role would bend to one adapter.
- **One fixed frame for every custom role.** Björn, 2026-11-30: a page has to fit its tool.

## Where this differs from the mockup's README

- The nav entry shows two counts, amber and red, and each source has a switch for them. The README has one amber count over every source.
- *Ask before every write* answers the README's open question 6.

## Consequences

- ADR-0029 is amended in place, with a dated note, by the ticket that changes each behaviour: a custom role's surface and what a source action targets. So is ADR-0020: the vocabulary, what an action targets and an address that is no entity. ADR-0028 and ADR-0065 are amended on the interface version and the install preview.
- Frozen surfaces (contract §10.8): in the source crate, a page on a custom role's claim, a kind's address and its counting tones, the new methods, the new blocks, and a battery clause for each declaration. In the IPC schema, the reads for installed pages, a rail and a view, the nav's counts, the page and per-source settings, and the install preview's page. The HTTP crate does not change.
- Settings gains a switch per page that hides its nav entry, and per source the count switch and *Ask before every write*. They are settings rows keyed by their source, dropped with it and carried in a backup.
  *Amended 2026-12-01 (#2727): the page's switch is shared by every source that fills the role, so it is keyed by the page's role and dropped with the adapter that brings the page; the per-source switches are keyed by their source and dropped with it. All are carried in a backup.*
- The author guide gains a page on bringing a page, and the local check tests the declaration.
