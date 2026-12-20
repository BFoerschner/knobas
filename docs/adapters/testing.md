# Testing

knobas checks an adapter at two moments: install runs the **static checks**, and a source's first sync runs the **data checks**. A refused install tells the reader why. A failed data check does not stop the sync; by [ADR-0028](../adr/0028-an-external-adapter-is-a-sandboxed-wasm-component-installed-from-a-release.md) the shell then draws no surface of that role for the source, and its health line names the path that missed. Neither tells you about a wrong cursor, a swallowed sink error or a misclassified fault. Those are the **contract battery**'s, which knobas holds every built-in adapter to and which you run yourself. Run all of them before every release, the same way knobas would.

knobas has no `knobas adapter` subcommand. Install's static checks also run as the `knobas-adapter-check` binary (below); the battery and the data checks are library functions in two knobas crates, and a host-side crate of your own calls them over your built component. The XWiki adapter's [`check/`](https://github.com/BFoerschner/knobas-adapter-xwiki/tree/main/check) is about 350 lines; copy it and change `instance()`.

## The layers

| Layer | Runs on | What it catches | Where |
|---|---|---|---|
| unit tests | the host, `cargo test` | your parsing, mapping, markup and cursor logic, over recorded responses, and the rules of each block your page draws | your crate |
| static checks | the built `.wasm` | what install refuses | `knobas_wasm_host::manifest::check` |
| role data check | records from a real sync | a role path that misses on real records | `knobas_source::role::data::DataCheck` |
| docs contract | the component and its real sync | a projection and edits that disagree | `knobas_wasm_host::docs_contract::check` |
| contract battery | the component against a real instance | the SPI's rules, clause by clause | `knobas_source::contract::battery` |
| your write tests | the component against a test instance | the writes the battery never performs | yours |

## Unit tests on the host

Make the crate an `rlib` and link the component with `cargo rustc --crate-type cdylib` for `wasm32-wasip2` only. A `cdylib` cannot link on the host, where the WIT imports do not exist; an `rlib` test binary links, because tests do not reach the imports. The SDK's HTTP client fails every request as `Unreachable` on the host, so test everything but the requests there.

Record real responses once and test against them: the XWiki adapter's `adapter/testdata/` holds five pages as XWiki rendered them, and the projection's tests assert the blocks they draw. A recording certifies your parsing, not the product ([ADR-0013](../adr/0013-the-real-instance-is-the-witness-a-mock-certifies-nothing.md)); the live layers below are what do.

## The check crate

```toml
[dependencies]
knobas-wasm-host = { git = "https://github.com/BFoerschner/knobas", tag = "<release>" }
knobas-source = { git = "https://github.com/BFoerschner/knobas", tag = "<release>" }
serde_json = "1"
tokio = { version = "1", features = ["macros", "rt-multi-thread", "time"] }
```

Pin the same tag as your SDK. The host is wasmtime and the first build takes a few minutes.

### Static: what install checks

```rust
let manifest = Manifest::parse(&std::fs::read_to_string(path)?)?;
let artifact = std::fs::read(dir.join(&manifest.artifact.file))?;
let checked = knobas_wasm_host::manifest::check(manifest, artifact)?;
```

In order: the manifest is well formed, its interface version is hosted, the artifact's hash is the manifest's, the artifact is a knobas adapter built against that version, its descriptor is well formed and names the manifest's kind and version, each host template names `base_url` or a `config_schema` key, every role claim is covered (a custom role's page is checked first, so its own fault is named), the descriptor keeps the twenty-two static rules (write ops, source actions, URL forms, code pages, credential spelling, undeclared reasons, mirror listings, tree shape, tree sections, editor name, search aliases, held shape, config projects, saved view paths, pages, expiry, leaves with parent, opens at, nav counts, unread, direct actions, compares read: the contract battery's clauses 5, 11, 12, 14, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31, 32, 47, 49, 56, 58 and 59, whose descriptor-only halves run here too; `manifest::rule_tests::the_guide_names_every_rule_install_checks` holds this list and the checklist's to `Rule::ALL`), and a wiki claim comes with the docs projection. `checked.adapter` is the component loaded with the manifest's hosts and limits, exactly as the app loads it. `manifest::descriptor_faults` lists every static rule the descriptor breaks, each in install's words, where install names the first. Install refuses one thing this does not check: a kind a built-in or an installed adapter already has.

The same call is a binary in `knobas-wasm-host`, so you can run it without a check crate of your own: `cargo run -p knobas-wasm-host --bin knobas-adapter-check -- dist/knobas-adapter.json` from a knobas checkout. It exits 0 with a line naming your adapter when install would take it, a line for each page a custom role declares, which the page rules held ([pages.md](pages.md#what-knobas-checks)), and a line for each kind a write is followed on until it rests, with the end it is followed to: `kind transfer is followed after a write until it rests in done, failed, removed or aborted` ([writes.md](writes.md#followed-until-it-rests)), and a line for each source action you declare in `direct_actions`, as the host loads your component: `source action test_lane_settings may be sent directly, as a check that changes nothing`, and for one declared direct only, `source action recover_with_changes is sent only directly, as a write, and never queued` ([pages.md](pages.md#form)). These lines are what the descriptor alone can tell; a block, a bulk-able action, an action that names its items, a loose file and a form are in your views, which the battery's clauses 35 to 39, 41, 43 to 46 and 48 to 50 hold against a running source, and which a unit test of yours can hold without one ([pages.md](pages.md#what-knobas-checks)). It exits 1 with install's reason when install would refuse it, followed, when the descriptor breaks a static rule install did not name, by every rule it breaks in install's words. A rule names its first fault, so run it again after each fix.

#### Reading your views: `--views`

Hand it an instance as well, and it reads your pages too:

```sh
cargo run -p knobas-wasm-host --bin knobas-adapter-check -- dist/knobas-adapter.json --views instance.json
```

`instance.json` describes one instance of your adapter, as the sources view stores it: `base_url` is required. `config` holds your `config_schema`'s keys, and `{}` is taken where you leave it out. `auth` is one of your `auth_methods` (`"UserPassword"`, `"Pat"`, `"ApiToken"`), `secret` its secret, and `account` an `{"username", "password"}` where you take one. `id` and `display_name` default to your kind. Any other key is refused. The secret is read from the file and from nowhere else, so keep the file out of your repository.

```json
{"base_url": "https://wiki.example", "auth": "UserPassword", "secret": "…", "config": {"space": "DOCS"}}
```

After install's checks pass, it builds your component on that instance and walks your pages as the battery's view clauses do, with the battery's own walk (`knobas_source::contract::walk_page_views`). It reads each page's first address, the address each row of its rail opens, a row under another too, and every tab a page head names, on the address that head stands on. It holds every view it reads to clauses 33, 35 to 39, 41, 43 to 46 48 to 53 and 57: tables named apart, bulk-able and naming actions, steps, problem blocks, timelines, a search's fields, file lists, values by step, pictures, forms, a table's chip and span cells, direct only with the ask and the address after, a form's loose-file fields, call trees, panels, proposed values and the view's zone. A form's `save` that is no direct write while the form holds a secret or a loose file is caught here too, and so is a queued button that offers an action declared direct only. It runs no sync, so it reads no item's address (clause 31's) and no item's detail; the battery reads those. It prints `view of PageAddress { … } keeps the view clauses` for each address and exits 0. Otherwise it exits 1 with every fault, each naming the address and the clause in the battery's words: `page_view of PageAddress { page: "acme:board", path: "", state: {"tab": ["settings"]} }: clause 46: two fields of form "Settings" share the id "name": …`. A read that fails is a fault too, so an instance it can't reach or sign in to fails the check rather than passing with nothing read, and so does an adapter none of whose pages answers a view. Without `--views` it reads nothing at run time, as before.

### knobas holds the XWiki adapter to these checks

knobas' CI builds the [XWiki adapter](https://github.com/BFoerschner/knobas-adapter-xwiki) at a pinned release, with its own build script and its own SDK pin, and runs `knobas-adapter-check` over the result, and over the release's own two assets, under the host at the commit under test (the `xwiki-adapter` workflow; `just xwiki-adapter` runs it locally, and the pin is at the top of `scripts/xwiki-adapter-check.sh`). It runs whenever a change touches the host, the crates the host depends on, the lockfile or the toolchain.

What it proves: a change to knobas that would make install refuse an adapter readers already have, built on an older interface version, fails before a release ships it. What it does not prove: anything the live layers below check. It reaches no XWiki and runs no sync, so it says nothing about your adapter, nor about whether a host change alters what a loaded adapter does at run time. Keep running your own checks against your own build.

### Live: the rest

```rust
let source = checked.adapter.build(instance(Fault::None))?;
source.test_connection().await?;
let mut sink = VecSink(Vec::new());
source.sync(None, &mut sink).await?;

let mut data = knobas_source::role::data::DataCheck::new(&source.descriptor());
for item in &sink.0 { data.observe(&item.kind, &item.payload); }
for verdict in data.finish() { assert!(verdict.miss.is_none(), "{verdict:?}"); }

knobas_wasm_host::docs_contract::check(&checked.adapter, &source.descriptor(), &sink.0)?;

knobas_source::contract::battery(|fault| checked.adapter.build(instance(fault)).unwrap()).await;
```

`battery` panics on the first clause that fails, and its message names the rule. It needs three instances of your source: healthy, `Fault::Unauthorized` and `Fault::Unreachable`. Make the faults real:

- **Unreachable**: a base URL nothing listens on, `http://127.0.0.1:9`.
- **Unauthorized**: a credential the instance refuses. Prefer a user that does not exist to a wrong password for a real one: products lock accounts after failed logins. XWiki does after three in five minutes, and a locked account is served as the guest with the right password too.

The battery is safe against a live instance: it never performs a write you declare. It does run every read: three syncs, a backfill's walk and a sync from a cursor you did not write, which is one more walk of everything where you walk without it, `view` of every item, a refresh of every item. It needs an instance that does not change between its first sync and its second. The XWiki adapter's first battery run failed clause 2 because a background job edited pages outside the synced spaces and its cursor moved for them; the fix was in the adapter, not the test ([sync.md](sync.md#cursors)).

### The battery's clauses

| Clause | Holds |
|---|---|
| 1 | a full sync hands over items, every id namespaced and parseable, every kind declared, the source id a usable instance id |
| 2 | an idle incremental sync hands nothing and returns the same cursor |
| 3, 4 | `test_connection` succeeds; an auth failure is `Unauthorized` and a connectivity failure `Unreachable`, in `test_connection` and in `sync` |
| 5 | `Capability::Write` agrees with `write_ops`; an undeclared op is refused |
| 6 | every declared path lands on your records with its type, or on nothing; none names a key your records lack |
| 7 | a sink failure fails the sync |
| 8 | without `transition`, `reachable_transitions` refuses by name |
| 9 | `view` answers every item without failing |
| 10 | every role claim is covered |
| 11 | source actions are declared exactly when `source_action` is |
| 12 | URL forms read as the paste resolver needs |
| 13 | `Capability::Refresh` agrees with what `refresh` answers, kind by kind, and a refresh hands back what the sync did, as does `refresh_with_payload` handed the payload the sync emitted |
| 14 | code page templates are well formed |
| 15 | `ticket_fields` answers exactly when `edit_ticket` is declared, each answer in the vocabulary's rules; an empty edit and an edit of an unoffered field are refused before anything is sent; every searched field's list answers |
| 16 | the web sign-in pages are well formed |
| 17 | the passwords role's rules (an entry's code key in a format `passwords.otp_formats` declares among them), and a source with no passwords claim answers `read_secret` and `passwords_write` as one that has none |
| 18 | the web links are well formed, each page template for a kind the descriptor declares |
| 19 | the credential's spelling is one the host can attach: a scheme word, a Basic username, a header or a query parameter, for a token method |
| 20 | each reason in `undeclared_reasons` is for a known op `write_ops` leaves out, is not blank, and is what `undeclared_reason` answers for it |
| 21 | the mirror listings are well formed (each kind declared, no section holding two kinds), and `mirror_listing_kind` answers the declared held kind for each record of a listed kind |
| 22 | the tree shape names declared kinds, `tree_shape` answers it, and each path lands on a string or on nothing, on a string for at least one record of each kind |
| 23 | the tree sections name declared kinds, and the first file and folder of each such kind's top open by the declared spellings |
| 24 | an `editor_name` path is declared on the `page` kind alone, never at the empty path |
| 25 | each search alias is spelled as an instance id, and listed once |
| 26 | the held shape names a declared kind, `held_shape` answers it, and its state and commits land on a string (its count on a string or a number) or on nothing, on that for at least one record of the kind |
| 27 | each `config_projects` names a `config_schema` property typed as an array, on a saved-view kind |
| 28 | each `view_kind`, `view_id`, `view_query`, `view_columns` and `view_keys` sits on a saved-view kind only, with non-blank keys |
| 29 | a page sits on a claim of the adapter's own custom role, one per role, with a name of at most 32 characters, its `state_keys` well spelled and named once, its `draws` declared kinds ([pages.md](pages.md#the-declaration)) |
| 30 | a kind that expires declares its finished instant, resting states of its own state map and a well-formed group, and the finished instant and the group resolve on a resting record |
| 31 | a kind that opens on a page names a page a role it claims declares and a path holding `{key}` once, and `page-view` answers a view at the address of its first record |
| 32 | each tone a kind counts on the nav is one its own state map draws, named once |
| 33 | the tables of each view `page-view` answers at a page's first address, at clause 31's addresses and at the address each row of its rail opens (#2872) name themselves apart: at most one names no `id`, and no two share one ([pages.md](pages.md#table)). knobas' host fails the read of a view that breaks it, so a page's first address whose `page-view` fails fails the clause too |
| 34 | handed the payload the sync emitted, `view_with_payload`, `view_with_standing_and_payload` and, at the address clause 31 opens, `page_view_with_payload` answer every live item without failing and draw what the source still has as `view`, `view_with_standing` and `page_view` draw it: the same sections, the same standing |
| 35 | only a table row's action is bulk-able: one marked `bulk` on a toolbar, a page head, an `actions` block, a note or a problem block fails ([pages.md](pages.md#writes)) |
| 36 | a step of a `steps` block (1.11.0) sets only keys its page names in `state_keys`; on an item's detail, which names no view state, it sets none; so does each of its `passes` (1.14.0), whose label is not blank, and neither is its `tip` where it has one; its `window` (1.14.0) is a part of its whole, its ends in order and within it; a step's `loop` (1.17.0, #2976) is not blank |
| 37 | a `problem` block's heading is not blank, and each of its links (1.13.0), and each link of a table row, is worded and sets only keys its page names ([pages.md](pages.md#problem)); a table row's own `state` (1.17.0, #2972) stands beside its `path` and sets only `state_keys` too ([pages.md](pages.md#an-items-way-in)) |
| 38 | a `timeline` block (1.11.0) keeps its shape: at most 500 entries, a `total` only past what it sent, a `focus` only on an entry it sent, a `start` (1.14.0) only beside entries and a `total` they end within, an `earlier` link only where `start` is past 0 and a `later` one (1.14.0) only where entries follow the last it sent, each worded and setting only those keys, the `earlier` one at least one, instants RFC 3339 and oldest first, each chip worded and setting only keys its page names (none on an item's detail), and each of an entry's `changes` (1.14.0) named, its `local` line not blank, with a value before or after, a text of at most 64 KiB or a file with a key, a path and a worded link on those keys, and its `tag` (1.17.0, #2973), where given, not blank and at most 8 characters |
| 39 | an action naming its `items` (1.11.0) stands off a table row, is not bulk-able, names no `entity` and names each item once, none blank |
| 40 | handed the cursor the full sync returned, `sync_anew` (1.12.0) hands again every item the full sync emitted live, none tombstoned, and a run from the cursor it returns hands nothing: a backfill walks from the top whatever cursor it is handed ([sync.md](sync.md#a-backfill-and-the-cursor-it-discards)) |
| 41 | a search's choice of `field` (1.12.0) is on a key its page names in `state_keys`, not the search's own, with at least one option, each worded, no two setting the same value (`null` included) and none a blank one ([pages.md](pages.md#filters)). Beside a list narrowed as the reader types (1.17.0, #2974; a column of the table that names no `id` marked `searched`): one search in the view, its own key not in `state_keys`, its `ask` worded and on a key the page names apart from the search's and the field's, and a `field` only beside an `ask`; an `ask` beside no searched column fails ([pages.md](pages.md#a-list-narrowed-as-the-reader-types)) |
| 42 | handed the full sync's live records of each kind a page `draws` and the counts of exactly those records, `rail_draw_with_counts` (1.12.0) draws what `rail_draw` draws from the records alone: the counts add only the items past the records ([pages.md](pages.md#reads-and-draws)) |
| 43 | a `file_list` block (1.13.0) keeps its shape, on the tabs of a page's views too: each loose file's key and path not blank, no two keys alike in a view, a `follows` naming a loose file of the same view, an `item` of a kind among your `entity_kinds`, its `pick` and a short list's `opens` only keys its page names, a `total` only past the files it sent, a `window` (1.14.0) that is a part of its whole ([pages.md](pages.md#how-knobas-checks-them)) |
| 44 | a `values_by_step` block (1.14.0) keeps its shape: its columns in order, apart and inside its `window`; column labels, the label of `before`, names and local lines not blank; a name with its line once in `before`; its writes in order by entry and by instant, each with a `before` or an `after`, at an RFC 3339 instant and at an entry in a column's range or, where the block has a `before`, before the first one; a `focus` in a column wherever it has one, and a `stands`, where it sends one, in a column or among the entries its `window` leaves out; each text at most 64 KiB; each held loose file keyed, with a path and a worded chip; and no column or chip that sets a key your page does not name. From 1.16.0 (spec #2939) also: a `view` that is `step_by_step` or `changes`; a `pick` among your `state_keys`; a loop's `loop` line not blank, and its `passes` inside it, apart and in order, labelled, on your keys, with no passes, `loop` or `keeps` of their own; `keeps` only on a column with passes, each name once, none blank; a write with a `side` holding an `after`; an `expression` of at most 1 KiB; each of a step's or a pass's `lines` `err` or `warn` with words; every chip it `called` or a line names held as clause 48 holds a cell's; and `keys` and `unset` each naming a name once, none blank ([pages.md](pages.md#values-by-step)). From 1.17.0 also: (#2964) a column's or a pass's `runs` in order and apart, the first beginning at its `first` and the last ending at its `last`, the runs of all columns apart, the columns in the order of their `first`, and a loop's passes inside its runs, their runs apart, so that every write, `focus` and `stands` falls in one column's runs; and (#2959) its `earlier` and `later` held as clause 38 holds a timeline's, each beside a `window`, worded and setting only keys your page names, no `earlier` on a window from entry 0 or with an empty `state`, no `later` on one that holds the last entry ([pages.md](pages.md#a-long-item)); its `values` (1.17.0, #2976) not blank and at most 40 characters; its `open` (1.17.0, #2973) among your `state_keys` and apart from its `pick`; a held file's `tag` (1.17.0, #2973) not blank and at most 8 characters ([pages.md](pages.md#the-value-dialog)). An `item` a held loose file names is clause 43's; its `view` is `step_by_step`, `changes` or, from 1.17.0 (#2972), `lives` ([pages.md](pages.md#an-items-way-in)) |
| 45 | a `picture` block (1.14.0) can be drawn with its marks on it, on the tabs of a page's views too: its loose file's key and path not blank, marked `unchanging`, a PNG, JPEG, GIF or SVG; a `width` and a `height`, both given or neither, not 0; each mark labelled, its `tip`, where given, not blank, its `count`, where given, not 0, its box not empty and within the width and height given, a `radius` only beside the `shape` `box`, from 0 to half the box's smaller side, its `state` only keys its page names. From 1.16.0 (spec #2939) also: a `dialog` that isn't blank, and each mark's `detail` with facts or chips, each fact labelled and each chip held as clause 48 holds a cell's, on the keys its page names; a `heading` (1.17.0, #2976) only beside a `dialog`, and not blank ([pages.md](pages.md#the-picture-as-a-dialog)) |
| 46 | a `form` block (1.15.0) keeps its shape, on the tabs of a page's views and the addresses its rail's rows open too: each field labelled, its `id` not blank, apart from the form's others, and neither `id` nor one that starts with `knobas:`; a `choice`'s value among its options; a `number`'s value a number or empty; its `save` and `test` source actions your descriptor declares, its `test` one declared in `direct_actions` as a check, and where it holds a `secret` field its `save` one declared in `direct_actions` with no `check` ([pages.md](pages.md#form)) |
| 47 | the descriptor's `direct_actions` (1.15.0) are source actions it declares, each named once, and `direct_action` refuses by name, `protocol` with no status, every source action not declared there; a declared one is never sent ([interface.md](reference/interface.md#interface-direct-actions-exported-optional-since-1150)) |
| 48 | a table's `chip` and `span` cells (1.16.0) keep their shape, on the tabs of a page's views and on every item's detail too: a chip's `name` not blank, its `context` not blank unless it is `gone`, its `state` only on `state_keys`, and a gone one with no `path` and no `state`; a span's instants RFC 3339, its `to` not before its `from`, and each of its `pieces` inside it, ending not before it starts and starting not before the one before it ends; a column's `align` (1.21.0, #3014) is `end`, on a `text` or a `mono` column; a column's `grain` (1.17.0, #2976) is `second`, on an `instant` column; and (1.17.0, #2974) a `pairs` cell holds at most 16 pairs, each name not blank and apart from the others, a column marked `searched` is a `text`, `mono`, `key`, `chip` or `pairs` column of the table that names no `id`, in a view whose filters have a search, and a table's `total` is not below the rows it sent ([pages.md](pages.md#table)); a `chips` cell (1.17.0, #2972) of one to eight chips, each held as a chip is, a `length`'s `since` and an `instant` column's `since` RFC 3339, the column's with no `grain` ([pages.md](pages.md#an-items-way-in)); and (1.19.0, #3041) a `state` cell's `below` worded ([pages.md](pages.md#table)) |
| 49 | direct only, the ask and the address after (1.16.0): a `direct_actions` entry with `"only": true` is no `check`; no button knobas queues (the toolbar, an actions block, a page head, a note, a problem block, a table row) offers a source action declared direct only, since only a form's `save` sends one; a form's `save.ask`, where given, not blank; and a form's `after` sets only keys its page names in `state_keys` ([pages.md](pages.md#direct-only-the-ask-and-the-address-after)); on an item's detail, no form is saved by a direct-only action, since a detail sends nothing directly |
| 50 | a form's loose-file field (1.16.0), on the tabs of a page's views and on every item's detail too: its file's `key` and `path` not blank, and a form that holds one saved by an action the descriptor declares in `direct_actions` with no `check`, since a changed loose file is always sent directly ([pages.md](pages.md#a-loose-file-in-a-form)) |
| 51 | a `call_tree` (1.17.0, #2982) keeps its shape, on the tabs of a page's views and on every item's detail too: at most one a view; its rows keyed apart, each a chip worded and on your `state_keys` or a line with words and nothing else; a state worded, and (1.19.0, #3039) a `below` state worded and only on a row with a chip, never on a line; at most two quiet values of the kinds a row draws, a `length` among them (1.21.0, #3014) with any `since` RFC 3339; children sent or `unsent`, never both, an `unsent` count not 0; exactly one row `here`; and each row's branch read once, its answer held to the same rules with no row `here`, its keys apart from the tree's ([pages.md](pages.md#call-tree)) |
| 52 | an item's way in (1.17.0, #2972) keeps its shape, on the tabs of a page's views and on every item's detail too: a `panel`'s `heading` not blank and at most 80 characters, its `sub` and `foot` not blank where given, its `link` worded and setting only `state_keys`, and no panel or page head inside it at any depth; a `lead`'s `text` not blank and at most 300 characters; a `links` block of one to eight links, each worded and setting only `state_keys`; a page head's `keys` at most 16, each `name` not blank and apart ([pages.md](pages.md#an-items-way-in)) |
| 53 | a form's proposed values and `proposal` (1.18.0, #3019) keep their shape, on the tabs of a page's views and on every item's detail too: `proposed` only on editable fields and only beside a `proposal` on the form, a proposed number finite or empty, a proposed choice among its options, `proposal.from` not blank, `proposal.dismiss` setting only keys your page names in `state_keys`, and each id in `proposal.unchanged_secrets` naming a `secret` field of the form once ([pages.md](pages.md#proposed-values)) |
| 54 | none: taken out before its release (the Fable ruling for Björn on #3050, 2026-12-18); the number is not used again |
| 55 | handed the full sync's live records of each kind a page `draws` and the counts of exactly those records, `page_draw_with_counts` (1.20.0, #3060) of the page's list address (no path, no view state) draws what `page_draw` draws from the records alone |
| 56 | a kind that leaves with its parent (`leaves_with_parent`, 1.21.0, #2855) is a declared kind with a `parent` that has an `at` and a `key` |
| 57 | a view's `zone` (1.21.0, #3002), on the tabs of a page's views and on every item's detail too, is `UTC` or a place of the IANA database by its name (`Europe/Berlin`): not blank, no offset (`+02:00`, `Etc/GMT+2`) and no abbreviation (`CET`) |
| 58 | each tone a kind says its items can be read in (`unread`, 1.21.0, #3020) is one its own state map draws, named once; each count of a page's rail that carries `unread`, in the rail `page-rail` answers and in the one `rail-draw-with-counts` draws, names a kind the page `draws` and a tone that kind declares so |
| 59 | the descriptor's `compares_read` (1.21.0, #2966) names source actions it declares, each once. The battery performs no declared write, so whether the adapter compares is for `refuses_a_moved_save` ([below](#writes)) |
| 60 | handed a cursor it did not write, `sync` succeeds, or says `position_refused` (1.22.0, #3145), with a line that is not blank, before it fails ([sync.md](sync.md#a-cursor-you-cannot-go-on-from)) |

Clauses 35 to 39, 44, 48 to 53 and 57 hold on the views clause 33 reads, on every tab a page head of those views names, and on every item's detail (`view`), a deferred section's own read included. Clauses 41, 43 and 45 hold on the views clause 33 reads and their tabs only: a detail's filters draw nothing, and it opens no loose file and draws no picture. On your page none of them reads an address a press leads to other than a tab's or a rail row's, or any item but the first of its kind, so an earlier window and every later item's page are for your unit tests ([pages.md](pages.md#what-knobas-checks)).

## Writes

Write a test that performs each declared write against a test instance and reads the result back through `refresh` and your projection. The XWiki adapter's `check writes` makes a page from `body_from_text`, edits section 1 through `edit_section` and `update_page`, sends the same edit again and expects `Moved`, posts a comment, and asserts the edited text and the comment on a fresh read. It leaves one page behind per run, under a parent you choose.

For each action in `compares_read` (1.21.0), hand `knobas_source::contract::refuses_a_moved_save` a form's *Save* of it that changes every field it carries. Make it against the values your server holds now. The check sends it once for each field, that one field's value as read made up, and expects `Moved` each time, with every changed field's value now in `base`. An adapter that breaks the promise stores the save, so run it against a test instance only.

A source action you declare in `direct_actions` (1.15.0) is a write the battery never sends, so send it yourself through `direct_action`, as knobas would ([pages.md](pages.md#form)): a check with a value it refuses and one it takes, expecting `refused` and `done` and nothing changed on a fresh read; a direct *Save* with every field and the secret typed, expecting `done`, then a `refresh` whose payload says a secret is set and holds no secret; one whose `read` of a field, or a secret's `set`, no longer matches the item, expecting `refused` and nothing stored, since knobas compares nothing for a direct action and your check is the only one ([writes.md](writes.md#declaring)); and an action you don't declare direct, expecting `protocol` with no status. The fixture's host tests do each (`crates/knobas-wasm-host/tests/it/direct.rs`; the moved save is `a_direct_save_over_a_lane_that_moved_since_its_read_is_refused`).

## A test instance

Run the real product, seeded, somewhere your tests reach. The XWiki adapter's [`testenv/`](https://github.com/BFoerschner/knobas-adapter-xwiki/tree/main/testenv) runs XWiki 17.10 LTS with PostgreSQL in Docker, installs the Standard flavor without its setup wizard, makes the wiki private like a company's, and seeds the Tidewater fixture from knobas' `fixtures/tidewater/work.json` plus a showcase page for each construct the reader maps. Its seed is idempotent and has a `--verify` mode. `testenv/samples/` keeps real responses next to the requests that made them, which is where most of the adapter's design came from.

Give the checks a way to watch one run: the XWiki check's `sync` mode prints what a sync from a given cursor hands over, which is how a deletion in the wiki was seen coming back as a tombstone.
