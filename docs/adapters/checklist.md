# Checklist

For a person before a tag, and for an agent building an adapter end to end: work down the list, and do not tag while an item is open. Each item links to where it is explained.

## Before the first line of code

- [ ] Read [concepts.md](concepts.md) and pick the role you fill, or a custom role `<kind>:<name>` if none fits.
- [ ] Stand up a real instance of the product with test data ([testing.md](testing.md#a-test-instance)), and record real responses for each endpoint you will read. Check what a bad credential really gets: a `401`, or a guest's `200`.
- [ ] Find how the product reports changes since a point, and **deletions**. If it reports none, decide how the cursor finds them ([sync.md](sync.md#deletions-on-an-incremental-run)).

## The descriptor

- [ ] `adapter_kind` is a constant slug, never `instance.kind`.
- [ ] The descriptor depends on nothing but the instance's `id` and `name`: knobas reads it with config `{}`, an empty base URL and no network. The template's name, read with `name == adapter_kind`, is the product's name.
- [ ] `adapter_version` is the crate's version, which is the manifest's.
- [ ] `Capability::Write` exactly when `write_ops` is not empty; `Capability::Refresh` exactly when `refresh` answers for some kind, and `refreshes` set per kind.
- [ ] Each kind's `full_sync_exhaustive` is true only if a full sync hands over all of it.
- [ ] A kind whose items are opened and drawn but never looked for (kept messages, kept traces) says `searchable: false` (from 1.20.0).
- [ ] A kind whose items mean nothing without their parent (a process's kept messages) says `leaves_with_parent` (from 1.21.0), so they leave the mirror when it expires ([pages.md](pages.md#expiry)).
- [ ] `config_schema` holds no secret. With `UserPassword`, it declares `username`. No property name ends in a credential word (`key`, `token`, `pat`, `password`, …): the Add-source form refuses to draw it ([reference/descriptor.md](reference/descriptor.md#config_schema)).
- [ ] A unit test resolves every declared path on a payload your sync builds. A path that runs into a string reads as nothing, and no check catches it ([sync.md](sync.md#declared-paths-and-the-trap-of-a-string)).

## Sync

- [ ] Every item id is `<source id>:<stable key>`; every kind is declared.
- [ ] `sink.item(item)?`, never ignored.
- [ ] An idle run returns the cursor it was given, byte for byte. Changes out of scope do not move it. The position comes from the same clock the next run filters on.
- [ ] Deletions reach the mirror from incremental runs: knobas sweeps only after a source's first run.
- [ ] Every listing you diff for deletions is checked, on that answer, to have been served as the configured login; a listing served as anyone else fails the run as `Unauthorized` and tombstones nothing. A kept who-am-I is never the check ([sync.md](sync.md#deletions-on-an-incremental-run); the XWiki adapter's v0.2.1 `XWiki-User` check).
- [ ] The cursor has a version; a cursor of another version is a walk from the top.
- [ ] Faults: 401/403 is `Unauthorized`, no answer is `Unreachable`, the rest `Protocol` with a message that says what to do. The same in `test_connection` and `sync`.
- [ ] `refresh`, if offered, builds its item with the same code as `sync`.
- [ ] If the server takes more (or less) than five requests a second, `config_schema` declares `rate_per_sec` and `rate_burst` with that default ([http.md](http.md#pacing-and-time)).
- [ ] The component's own work in one call fits the deadline, which counts running time, not requests or the sink ([http.md](http.md#pacing-and-time)); ask for a longer one in `limits` if it does not.

## Writes

- [ ] An undeclared op is refused with `Protocol`.
- [ ] A write that left and got no answer is `Unconfirmed`, not `Unreachable`.
- [ ] An edit against an old version is `Moved { base, current }`, and writes nothing.
- [ ] A create answers the new item's key; a comment its id; everything else `none`.
- [ ] Typed text is escaped into the source's markup and round-trips.
- [ ] A kind whose items move after a write declares where they rest and is refreshed by id ([writes.md](writes.md#followed-until-it-rests)).

## A docs source

- [ ] `project` answers `None` for every kind but `page`, and reads nothing but the payload.
- [ ] Includes and page links carry the target's title and space key, resolved at sync and kept in the payload.
- [ ] `sections` has one entry per top-level heading of `blocks`, from 1, each with text or a refusal; `edit_section` refuses the same sections for the same reasons.
- [ ] A part you cannot draw is a placeholder, not dropped.

## A page

Only for a custom role that brings a page ([pages.md](pages.md)); every function and key here is new at 1.9.0, except those marked with a later version.

- [ ] The claim's `page` has a `name`; `state_keys` names every key a tab, pill, search, range, rail row or count sets; `pace` is one the server bears; `draws` names the kinds the page is drawn from ([reference/descriptor.md](reference/descriptor.md#a-custom-roles-page)).
- [ ] `page-view` answers the page's first address, every path you hand out, and an unknown path with a head of its own, a page head first; none only for another role's page.
- [ ] `page-rail` answers your source's own rows, and the counts in fixed columns, a zero rather than one left out.
- [ ] A view with several tables gives every table but one an `id`, each its own; a row's `key` is unique within its table.
- [ ] `page-rows` answers each key you still know as the table `table` names draws its row, whatever the address's view state narrows, and leaves out a key you no longer know.
- [ ] `page-branch` (1.17.0), if a call tree sends a row `unsent`, answers that row's children keyed apart from every row of the tree, none `here`; the battery's clause 51 passes ([pages.md](pages.md#call-tree)).
- [ ] `page-older`, if a table names `older`, answers the items of the table `table` names before `before`, newest first, narrowed as that table is, and fewer than `count` at the start.
- [ ] `page-draw` and `rail-draw` draw from the records with the code `page-view` and `page-rail` use, and answer none where the records cannot draw the address.
- [ ] `page-draw-with-counts` (1.20.0) counts a list's pills from the counts it is handed where they say what a pill counts (a parent and a tone), and from the records where the view state narrows further; the battery's clause 55 passes ([pages.md](pages.md#reads-and-draws)).
- [ ] `rail-draw-with-counts` (1.12.0) counts the rail from the counts it is handed, not the records, and draws its rows as `rail-draw` does; the battery's clause 42 passes ([pages.md](pages.md#reads-and-draws)).
- [ ] A rail count of failed items names them in `unread` (from 1.21.0), and the kind declares the tone in its own `unread`, so the reader can mark them as read; the battery's clause 58 passes ([pages.md](pages.md#a-count-the-reader-can-clear)).
- [ ] A row's `key` is stable from read to read; `no_match` is set only while a filter is; every length is a typed size.
- [ ] A kind's `opens_at`, `nav_counts`, `unread`, `expiry` and `leaves_with_parent` keep their rules (below), and `page-view` answers each such kind's address.
- [ ] Each kind an `opens_at` names in `with` is a declared child of the opening kind, its first `parent` declaration naming it with `names` and `key`.
- [ ] An item a page needs beside the shown item that is not its child (a process's model of its own version) is named in `opens_at.beside` (from 1.20.0), by a key built from strings the shown item's record holds.
- [ ] A `steps`, `problem` or `timeline` block (1.11.0) sets only `state_keys` in the state of a step, a pass (1.14.0), a chip, an `earlier` or a `later` link (1.14.0), a `problem` block's heading is not blank, and a timeline keeps at most 500 entries, oldest first, with its `focus` read from the address alone; the battery's clauses 36 to 38 pass, on tabs and details too ([pages.md](pages.md#steps)).
- [ ] Only a table row's action says `"bulk": true` (1.11.0), and its `confirm` reads after knobas' sentence with the count ([writes.md](writes.md#many-items-at-once)); the battery's clause 35 passes.
- [ ] An action that names `items` (1.11.0) stands off a table row, is not bulk-able, names no `entity` and names each item once, none blank; the battery's clause 39 passes.
- [ ] A loose file (1.13.0) has a key of your own and a path that is the same on every read and every item, `unchanging` only where it never changes, an `item` only of a kind you declare, and `follows` only a file of the same list; `loose_bytes` answers it whole or not at all, from the payload only once your server no longer has it; the battery's clause 43 passes ([pages.md](pages.md#loose-files)).
- [ ] A loop is one step with its `passes` (1.14.0), each labelled; an entry's `changes` (1.14.0) name only what it changed, each with a value before or after; a text value past 64 KiB is cut and says `cut`; the battery's clauses 36 and 38 pass ([pages.md](pages.md#steps)).
- [ ] An item longer than you send is read from its newest end, and every block drawn from it says the same window (1.14.0); clauses 36, 38, 43 and 44 pass, on the earlier window too ([pages.md](pages.md#a-long-item)).
- [ ] A `values_by_step` block (1.14.0) counts its entries in the item's whole record, gives every write of a local name the same `local` line and names its `focus` and where the item `stands`; the battery's clause 44 passes ([pages.md](pages.md#values-by-step)).
- [ ] From 1.16.0, a `values_by_step` block drawn as *Step by step* or *Changes* says so in `view`, names its `pick` among `state_keys`, gives each column its `number`, `kind`, `began` and `ended`, nests a loop's `passes` with `keeps` on the loop alone, and marks a parameter by its `side` with an `after`; it hands no count, repeat or *pass N of M*, which knobas works out; the battery's clause 44 passes ([pages.md](pages.md#values-by-step)).
- [ ] From 1.17.0, a `values_by_step` block hands a step whose entries interleave with another path's as one column with its `runs` (#2964).
- [ ] From 1.17.0, a page that draws its trace as *Step by step* or *Changes* and has no timeline gives its `values_by_step` block `earlier` and `later` on the block's own tab, as a timeline's ([pages.md](pages.md#a-long-item), #2959); clause 44 passes on the newest window and the one before.
- [ ] A `picture` block (1.14.0) names an `unchanging` image by a key no other picture in your source has, `loose_bytes` answers its bytes, its width and height go out together or not at all, each mark lies within it and names its item's `shape` where you know it, and a picture your marks don't fit goes out without them under a note; the battery's clause 45 passes ([pages.md](pages.md#picture)).
- [ ] From 1.16.0, a picture opened with `M` says `dialog`, goes out on every tab's view, numbers its marks as the steps' `number` and sends them in the order the item reached them, each with a worded `detail` where you have one; a table's `chip` and `span` cells keep clause 48 ([pages.md](pages.md#the-picture-as-a-dialog)).
- [ ] From 1.17.0, a form's queued *Save* is checked before it stores: a changed field your server holds as neither its value as read (`"knobas:read"`) nor its new one is refused with `moved`, `base` every changed field's value now, and no `knobas:` key is stored or passed on ([pages.md](pages.md#save-queued)).
- [ ] From 1.21.0, a *Save* whose `write` makes that check for every field it carries is listed in `compares_read`, and no other is; `refuses_a_moved_save` passes for each against the test instance ([testing.md](testing.md#writes)).
- [ ] From 1.18.0, a form that previews an earlier version carries `proposal` (`from`, optional `dismiss` on `state_keys`, and `unchanged_secrets` naming any `secret` fields that differed) and `proposed` on each changed editable field; clause 53 passes ([pages.md](pages.md#proposed-values)).
- [ ] From 1.19.0, a call tree row or a table `state` cell whose descendants hold a louder state than its own may carry `below` (`word`, `tone`), never blank and never on a `line` row; clauses 48 and 51 pass ([pages.md](pages.md#table), [Call tree](pages.md#call-tree)).
- [ ] From 1.21.0, a view whose server keeps another clock than your readers names its `zone`, in its reads and its draws alike, and its facts and texts are written in the same one; a call tree row's length is a `length`, not a worded text; clauses 48, 51 and 57 pass ([pages.md](pages.md#the-zone-a-views-times-are-said-in)).
- [ ] A unit test holds each of these blocks on the items that carry its unusual cases, which the battery does not open ([pages.md](pages.md#what-knobas-checks)).
- [ ] From 1.22.0, a `sync` that can't go on from its cursor says `position_refused` with its reason before it fails, and says it for nothing else; the battery's clause 60 passes ([sync.md](sync.md#a-cursor-you-cannot-go-on-from)).
- [ ] If your cursor follows items, `sync_anew` (1.12.0) hands each one the walk from the top no longer lists, as it stands now; it walks from the top whatever cursor it is handed, and one it cannot read is no failure. The battery's clause 40 passes.
- [ ] If your cursor records its scope, the cursor `sync_anew` returns still owes the whole walk where a run from the discarded one would have walked a kind whole ([sync.md](sync.md#a-backfill-and-the-cursor-it-discards)). The battery can't narrow your scope, so a test of your own holds it.
- [ ] If your cursor remembers what the source holds, the cursor `sync_anew` returns still lets the next run find a record deleted just before the backfill: it keeps the entry, or, where the cursor is one digest of everything, matches nothing ([sync.md](sync.md#a-backfill-and-the-cursor-it-discards)). The battery can't delete a record of yours, so a test of your own holds it.
- [ ] If your walk from the top has a budget, `sync_anew` leaves no item in an old state that `discarded` would still have read: the cursor it returns owes the rest, or it reads those items itself ([sync.md](sync.md#a-backfill-and-the-cursor-it-discards)).
- [ ] `knobas-adapter-check` passes, names the page, and prints a line for each kind you expect a write to be followed on ([testing.md](testing.md#static-what-install-checks)); `knobas-adapter-check … --views instance.json` over a test instance passes too, which holds every view your pages draw, forms included, to the view clauses ([testing.md](testing.md#reading-your-views---views)).

## The gate

- [ ] `cargo test`, `cargo clippy -- -D warnings` on the host and on `wasm32-wasip2`.
- [ ] The static checks pass on the built component and its manifest. Beside the role claims, install holds the descriptor to twenty-two rules, and refuses a release that breaks one ([testing.md](testing.md#static-what-install-checks)):
  - [ ] **write ops**: each of `write_ops` is an op knobas knows, and `Capability::Write` is declared exactly when `write_ops` is not empty;
  - [ ] **source actions**: `source_actions` is declared exactly when `write_ops` lists `source_action`, each id once and none blank;
  - [ ] **URL forms**: each of `url_forms` names a declared kind, starts with `/` (or is `{*}` alone), and has exactly one field per placeholder; the refusal names which of the form's rules it breaks;
  - [ ] **code pages**: each of `code_pages` starts with `/` and carries only its page's placeholders;
  - [ ] **credential spelling**: a `credential_spelling` is one the host can attach, for `Pat` or `ApiToken` ([reference/descriptor.md](reference/descriptor.md#credential_spelling));
  - [ ] **undeclared reasons**: each of `undeclared_reasons` names an op knobas knows that `write_ops` leaves out, with a reason that is not blank;
  - [ ] **mirror listings**: each of `mirror_listings` names declared kinds and no blank section, no kind declares a section twice, and no section holds two kinds ([reference/descriptor.md](reference/descriptor.md#mirror_listings));
  - [ ] **tree shape**: a `tree_shape` names declared kinds, each path at least one key and none blank, and `open` is not blank ([reference/descriptor.md](reference/descriptor.md#tree_shape));
  - [ ] **tree sections**: `tree_sections` names at least one declared kind, each once, with `dir` and `file` not blank and not the same ([reference/descriptor.md](reference/descriptor.md#tree_sections));
  - [ ] **editor name**: an `editor_name` path is declared on the `page` kind alone, and none is the empty path;
  - [ ] **search aliases**: each of `search_aliases` is a lowercase letter then lowercase letters, digits and `-`, at most 32 characters, listed once;
  - [ ] **held shape**: a `held_shape` names a declared kind, `section` and `open` are not blank, and each path names at least one key and no blank one ([reference/descriptor.md](reference/descriptor.md#held_shape));
  - [ ] **config projects**: a kind's `config_projects` names a `config_schema` property typed as an array, and only a saved-view kind declares one ([reference/descriptor.md](reference/descriptor.md));
  - [ ] **saved view paths**: `view_kind`, `view_id`, `view_query`, `view_columns` and `view_keys` sit only on a saved-view kind, and each path names non-blank keys ([reference/descriptor.md](reference/descriptor.md));
  - [ ] **pages**: a `page` sits only on a claim of the adapter's own custom role, one per role, with a name that is not blank and at most 32 characters ([reference/descriptor.md](reference/descriptor.md#a-custom-roles-page)).
  - [ ] **expiry**: a kind whose items expire declares where its finished instant is, at least one resting state, each a value of its own state map and none twice, and a group, if it has one, with a label of at most 32 characters and a path ([reference/descriptor.md](reference/descriptor.md#a-kind-whose-items-expire)).
  - [ ] **leaves with parent**: a kind whose items leave with their parent declares a `parent` with an `at` and a `key` ([reference/descriptor.md](reference/descriptor.md#a-kind-whose-items-leave-with-their-parent)).
  - [ ] **opens at**: a kind whose items open on a page names a page a role it claims declares, and a path of plain segments holding `{key}` once, with no `?` or `#` ([reference/descriptor.md](reference/descriptor.md#where-a-kinds-items-open)).
  - [ ] **nav counts**: each tone a kind counts on the nav is one its own state map draws, named once ([reference/descriptor.md](reference/descriptor.md#tones-that-count-on-the-nav)).
  - [ ] **unread**: each tone a kind says its items can be read in is one its own state map draws, named once ([reference/descriptor.md](reference/descriptor.md#items-that-can-be-read)).
  - [ ] **direct actions**: each of `direct_actions` is one of your `source_actions`, named once, and none says both `only` and `check` ([reference/descriptor.md](reference/descriptor.md#direct_actions)).
  - [ ] **compares read**: each of `compares_read` is one of your `source_actions`, named once ([reference/descriptor.md](reference/descriptor.md#compares_read)).
- [ ] Against the real instance: the role data check, the docs contract and the whole contract battery pass, run with a user that does not exist for the unauthorized case.
- [ ] Every declared write performed and read back against the test instance.
- [ ] Installed once into a real knobas from the local manifest, a source added, *Test connection* run, a sync looked at.

## Release

- [ ] The manifest is written by the build: hash, versions, hosts, limits.
- [ ] The tag is `v<version>`, and the release carries `knobas-adapter.json` and the `.wasm`.
- [ ] No tag moved and no asset replaced, ever: readers' backups name them.
- [ ] A changelog entry says what readers see change.

## When install refuses

The reader sees the refusal's text. Each is one static check ([testing.md](testing.md#static-what-install-checks)).

| The refusal says | Fix |
|---|---|
| `the manifest is not well formed: …` | the named field; unknown fields are refused too |
| `the manifest asks for knobas:adapter@X, and this knobas hosts knobas:adapter@1.x up to Y` | build against an older SDK tag, or the reader updates knobas |
| `cannot read the artifact …` | `artifact.file` names no file beside the manifest |
| `the artifact's SHA-256 is …, and the manifest names …` | rebuild the manifest from the file you publish |
| `the artifact is not a knobas adapter: …` | not a component, or it exports no `knobas:adapter/source`, or imports something the host does not provide |
| `the artifact is built against knobas:adapter@X, and the manifest says Y` | `interface_version` is the SDK's version, exactly |
| `the adapter's descriptor is not well formed: …` | the descriptor's JSON; it must answer without config or network |
| `the descriptor names adapter_kind … and the manifest …` | `adapter_kind` or `adapter_version` disagree |
| `the manifest's host template {key} names no key the descriptor's config_schema declares (nor base_url)` | declare the key, or use `{base_url}` |
| `the manifest's limits are refused: …` | over 3600 s, 1024 MiB or 65536 KiB kept, or zero |
| `the adapter's role claims are refused: …` | the kind, path or read the message names ([reference/descriptor.md](reference/descriptor.md#why-a-claim-is-refused)) |
| `the adapter claims the wiki role, and its component exports no docs projection …` | build against 1.5.0 or later and implement `project` |
| `the adapter's descriptor breaks the write ops rule (write_ops): …` | an op knobas does not know, or `Capability::Write` and `write_ops` disagree |
| `the adapter's descriptor breaks the source actions rule (source_actions): …` | `source_actions` without `source_action` in `write_ops`, or the other way round, or a blank or repeated id |
| `the adapter's descriptor breaks the URL forms rule (url_forms): …` | the form the message quotes ([reference/descriptor.md](reference/descriptor.md)) |
| `the adapter's descriptor breaks the code pages rule (code_pages): …` | the page the message names |
| `the adapter's descriptor breaks the credential spelling rule (credential_spelling): …` | the rule the message names ([reference/descriptor.md](reference/descriptor.md#credential_spelling)) |
| `the adapter's descriptor breaks the undeclared reasons rule (undeclared_reasons): …` | an op knobas does not know, one `write_ops` declares, or a blank reason |
| `the adapter's descriptor breaks the editor name rule (payload_paths): …` | declare `editor_name` on the `page` kind only, at a path that is not empty |
| `the adapter's descriptor breaks the search aliases rule (search_aliases): …` | the alias the message quotes: its spelling, or a second listing of it |
| `the adapter's descriptor breaks the mirror listings rule (mirror_listings): …` | a kind the descriptor does not declare, a blank section, a section declared twice for a kind, or a section holding two kinds |
| `the adapter's descriptor breaks the tree shape rule (tree_shape): …` | a kind the descriptor does not declare, an empty path or a blank key, or a blank `open` |
| `the adapter's descriptor breaks the tree sections rule (tree_sections): …` | no kind, a kind not declared or named twice, or `dir` and `file` blank or the same |
| `the adapter's descriptor breaks the held shape rule (held_shape): …` | a kind the descriptor does not declare, a blank `section` or `open`, or an empty path or a blank key |
| `the adapter's descriptor breaks the config projects rule (payload_paths): …` | name a `config_schema` property typed `array`, and declare `config_projects` on the saved-view kind only |
| `the adapter's descriptor breaks the saved view paths rule (payload_paths): …` | declare `view_kind`, `view_id`, `view_query`, `view_columns` and `view_keys` on a saved-view kind only, with non-blank keys |
| `the adapter's descriptor breaks the pages rule (roles): …` | a page on a built-in role or on a role that is not your adapter's own custom role, two pages on one role, or a name that is blank or over 32 characters |
| `the adapter's descriptor breaks the expiry rule (payload_paths): …` | an expiring kind with no path to its finished instant, no resting state, a resting state its state map does not name or names twice, or a group with a blank label or no path |
| `the adapter's descriptor breaks the leaves with parent rule (payload_paths): …` | a kind that leaves with its parent and declares no path to its parent's key, or that the descriptor does not declare |
| `the adapter's descriptor breaks the opens at rule (payload_paths): …` | a kind that opens on a page no role it claims declares, or at a path without `{key}` once, with `?` or `#`, a space, a backslash, or an empty, `.` or `..` segment |
| `the adapter's descriptor breaks the nav counts rule (payload_paths): …` | a kind that counts a tone on the nav its state map does not draw, counts one twice, or is not a kind the descriptor declares |
| `the adapter's descriptor breaks the unread rule (payload_paths): …` | a kind that says its items can be read in a tone its state map does not draw, says one twice, or is not a kind the descriptor declares |
| `the adapter's descriptor breaks the direct actions rule (direct_actions): …` | a direct action that is not in `source_actions` (add it there, or drop it from `direct_actions`), one named twice, or one declared direct only and a check (drop `only` or `check`) |
| `the adapter's descriptor breaks the compares read rule (compares_read): …` | an action that is not in `source_actions` (add it there, or drop it from `compares_read`), or one named twice |

A rule a knobas release adds does not strand an adapter a reader already has. It loads and its sources run, and Settings › Sources › *Installed adapters* names each rule it breaks on its row. The next release you publish is held to the rule, so fix it there.
