# Releasing

A reader installs an external adapter from a release: a manifest, `knobas-adapter.json`, and the component it names, side by side. knobas pins the release it installed and never updates on its own. This page is the manifest, where a release may live, and what install, update, uninstall and restore do with it ([ADR-0028](../adr/0028-an-external-adapter-is-a-sandboxed-wasm-component-installed-from-a-release.md)).

Source: `crates/knobas-wasm-host/src/manifest.rs`, `crates/knobas-app/src/sources/{remote,install,installed}.rs`.

## The manifest

```json
{
  "adapter_kind": "xwiki",
  "adapter_version": "0.1.0",
  "interface_version": "1.5.0",
  "artifact": { "file": "knobas_adapter_xwiki.wasm", "sha256": "f5c07da6…" },
  "hosts": ["{base_url}"],
  "limits": { "deadline_secs": 900, "memory_mib": 256, "kept_kib": 64 }
}
```

| Field | Rule |
|---|---|
| `adapter_kind` | a slug, as an instance id is ([reference/descriptor.md](reference/descriptor.md#instance-ids)); equal to the descriptor's `adapter_kind` |
| `adapter_version` | not empty; equal to the descriptor's `adapter_version` |
| `interface_version` | the `knobas:adapter` version the component is built against, exactly, patch included: the SDK's version at your tag |
| `artifact.file` | a bare file name beside the manifest: no directory, no `:` |
| `artifact.sha256` | the file's SHA-256, 64 lower-case hex digits |
| `hosts` | the allowlist, `{base_url}`, `{<config key>}` or a fixed host ([http.md](http.md#which-hosts-a-request-may-reach)); empty reaches nothing |
| `limits` | optional: `deadline_secs` up to 3600 (default 600), `memory_mib` up to 1024 (default 256), and from interface 1.8.0 `kept_kib` up to 65536 (default 1024), the bound of each source's kept memory ([memory.md](memory.md)); zero, or more than the maximum, is refused. The deadline is running time: the time the component itself runs in one call, not its waits on requests, on the quota or on the sink ([http.md](http.md#pacing-and-time)). Install shows it as *of running time per call* |
| `permissions` | optional, from interface 1.8.0: the [permissions](#permissions) the adapter asks for; absent asks for none |

Every field is required but `hosts`, `limits` and `permissions`, and a field the manifest does not know is refused: a misspelt `host` would otherwise install an adapter that reaches nothing. Write the manifest from your build so the hash and versions cannot drift; the XWiki adapter's [`scripts/build.sh`](https://github.com/BFoerschner/knobas-adapter-xwiki/blob/main/scripts/build.sh) reads the version from `Cargo.toml` and hashes the component it just linked.

## Permissions

A permission is a power beyond the sandbox's default that the manifest asks for and the reader grants ([ADR-0065](../adr/0065-an-external-adapter-does-what-a-built-in-can-under-permissions-the-reader-grants.md), *The two permissions*). Each entry has three fields, all required:

```json
"permissions": [
  { "id": "credential", "required": true, "without": "Signing in to an instance behind SSO fails." }
]
```

| Field | Rule |
|---|---|
| `id` | `credential` (seeing the source's secret and account) or `passwords` (filling the passwords role); any other is refused |
| `required` | `true`: declining it means not installing. `false`: the adapter works without it and offers less |
| `without` | one sentence on what stops working without it, not blank. The reader sees it quoted as yours; knobas does not judge it and enforces only the denial |

An id asked twice is refused, and so is the list in a manifest older than 1.8.0, whose component could not ask what it holds. Install shows each permission beside the hosts, and the hash the confirm is held to covers the list. An update that asks for a permission the adapter did not have says so and switches only on the reader's confirm. The reader's choice covers every source of the adapter. Ask which permissions the adapter holds with `knobas_adapter_sdk::permissions::held()` (the `permissions` import, [reference/interface.md](reference/interface.md#interface-permissions-imported-since-180)) and offer less where one is missing. An optional permission has a switch in the install dialog, on until the reader turns it off, and Settings switches it again later; a switch rebuilds every source of the adapter, so the component reads the new answer on its next call. An update keeps the reader's choices and asks only about a permission that is new. A required one has no switch: the reader's way out is not installing.

## Interface versions

A knobas release hosts one major version of `knobas:adapter`, up to its own minor. It hosts a component of the same major and the same minor or an older one; a minor only adds, and a component built against an older minor still links, with the newer reads answering their defaults. Install refuses a component built against a newer minor than the reader's knobas hosts.

The SDK's version is the interface version it binds, and you choose it by the knobas tag you depend on. A newer tag lets your adapter use more, and shuts out readers whose knobas is older than that tag's minor. The SDK's `v1_0`, `v1_3`, `v1_5`, `v1_6`, `v1_7`, `v1_8`, `v1_9`, `v1_10`, `v1_11`, `v1_12`, `v1_13`, `v1_14`, `v1_15`, `v1_16`, `v1_17`, `v1_18`, `v1_19`, `v1_20` and `v1_21` features build against the frozen 1.0.0, 1.3.0, 1.5.0, 1.6.0, 1.7.0, 1.8.0, 1.9.0, 1.10.0, 1.11.0, 1.12.0, 1.13.0, 1.14.0, 1.15.0, 1.16.0, 1.17.0, 1.18.0, 1.19.0, 1.20.0 and 1.21.0 worlds; knobas uses them to test its hold on older components, and an adapter could use them to reach older readers while doing without what came after (no refresh before 1.4.0, no docs before 1.5.0, no ticket edits before 1.6.0, no web sign-in pages before 1.7.0, none of [what 1.8.0 adds](reference/interface.md#version-history) before 1.8.0, no page before 1.9.0, no refresh handed the mirror's payload before 1.10.0, none of [what 1.11.0 adds to a page](reference/interface.md#version-history) before 1.11.0, none of [what 1.12.0 adds](reference/interface.md#version-history) before 1.12.0, none of [what 1.13.0 adds](reference/interface.md#version-history) before 1.13.0, none of [what 1.14.0 adds](reference/interface.md#version-history) before 1.14.0, none of [what 1.15.0 adds](reference/interface.md#version-history) before 1.15.0, none of [what 1.16.0 adds](reference/interface.md#version-history), such as the children handed beside an address, before 1.16.0, none of [what 1.17.0 adds](reference/interface.md#version-history) before 1.17.0, no form proposed values or `proposal` banner before 1.18.0, no `below` state on call tree rows or table `state` cells before 1.19.0, and no kind kept out of search, no list drawn with the mirror's counts and no item handed beside an address by a key before 1.20.0, and no item that leaves with its parent, no view that names its zone, no text column at the right, no length on a call tree row and no save whose values as read the adapter compares before 1.21.0, and no word that a sync cannot go on from its cursor before 1.22.0).

| Version | Added |
|---|---|
| 1.0.0 | the world: `source`, `sink`, `log` |
| 1.1.0 | downloads (`download-sink`, `downloads`) |
| 1.2.0 | `query`, a saved view's query translated |
| 1.3.0 | `sink.walked`, run progress |
| 1.4.0 | `refresh` |
| 1.5.0 | `docs`, the projection and the docs writes |
| 1.6.0 | `tickets`, a ticket's fields and a field's choices, for the `edit_ticket` write |
| 1.7.0 | the descriptor's `web_sign_in` and `web_links`, read by the host |
| 1.8.0 | the families of spec #2638, among them the manifest's `permissions` and `limits.kept_kib`: listed in full in [the interface's version history](reference/interface.md#version-history) |
| 1.9.0 | the pages family of spec #2719, a custom role's page: [the interface's version history](reference/interface.md#version-history) |
| 1.10.0 | the payloads family of #2778, a refresh handed the payload the mirror holds: [`payload-refresh`](reference/interface.md#interface-payload-refresh-exported-optional-since-1100) |
| 1.11.0 | what spec #2784 adds to a page, inside a view's JSON: [the interface's version history](reference/interface.md#version-history) |
| 1.12.0 | a backfill handed the cursor it discards, a search's choice of field in the filters block, and a rail drawn from the mirror's counts: [the interface's version history](reference/interface.md#version-history) |
| 1.13.0 | a loose file: the `file_list` block and the byte read `loose-files.loose-bytes` (#2842), a `problem` block's links and a short file list (#2847), a loose file's `follows` (#2848), and the rest of spec #2838's page fields: [the interface's version history](reference/interface.md#version-history) |
| 1.14.0 | the blocks and fields of spec #2857, inside a view's JSON, such as the `values_by_step` block (#2862), the `picture` block (#2866), what a `timeline` entry changed (#2860), the window of a longer whole a block shows (#2861) and a loop's passes on the `steps` block (#2865): [the interface's version history](reference/interface.md#version-history) |
| 1.15.0 | the `form` block (#2872); `direct-actions` and the descriptor's `direct_actions`, which a form's *Test* sends (#2874); a form's `secret` field, whose *Save* is sent through `direct-action` too (#2875); it opened for spec #2870's form and direct action: [the interface's version history](reference/interface.md#version-history) |
| 1.16.0 | a kind's `opens_at.with`, the kinds of an item's children handed beside it at its address, and the read handed them, `payload-items.page-view-with-items` (#2937): [`payload-items`](reference/interface.md#interface-payload-items-exported-optional-since-1160); *Step by step* and the folded *Changes*, a table's chip and span cells, and the picture as a dialog (spec #2939); a form saved direct only, with its ask, its address after and a loose-file field (spec #2879): [the interface's version history](reference/interface.md#version-history) |
| 1.17.0 | a form's queued *Save* carries each changed field's value as read, under `knobas:read` in the write's `fields`, so the adapter can refuse one that moved on its server since (#2935): [pages.md](pages.md#save-queued); a `values_by_step` block's `earlier` and `later`, the ways from its window to the entries before and back to the newest (#2959), a column's `runs`, its entries where they are not one run (#2964), a step's `loop`, a values by step block's `values`, a dialog's `heading` and an instant column's `grain` (#2976), and a column's `searched`, a table's `total`, a search's `ask` and the `pairs` cell, so a list narrows as the reader types (#2974), and an item's way in, its panels, lead, ways in, head's keys, rows that open a view state, row tones, lengths, chips, a column said from a start and each name's life (#2972), inside a view's JSON: [the interface's version history](reference/interface.md#version-history) |
| 1.18.0 | a `form` block's `proposal` (`from`, `dismiss`, `unchanged_secrets`) and each editable field's `proposed` value, so an adapter can fill a form with an earlier version's values for preview before saving (#3019): [pages.md](pages.md#proposed-values) |
| 1.19.0 | a `call_tree` row's (#3039) and a table `state` cell's (#3041) `below` state (`{"word", "tone"}`), saying the loudest state under the item apart from its own, sent or not: [pages.md](pages.md#table), [Call tree](pages.md#call-tree) |
| 1.20.0 | a kind's `searchable`, `false` for a kind whose items are opened and drawn but never looked for, such as kept messages: the launcher leaves them out of its index (#3050): [descriptor.md](reference/descriptor.md#entity_kinds); a list drawn handed the mirror's counts, `page-counts.page-draw-with-counts` (#3060); a kind's `opens_at.beside`, the items handed beside its items by a key their payload builds (#3066): [pages.md](pages.md#an-item-beside-it-by-a-key) |
| 1.21.0 | a kind's `leaves_with_parent`, for items that leave the mirror when their parent does, such as a process's kept messages (#2855): [descriptor.md](reference/descriptor.md#a-kind-whose-items-leave-with-their-parent); a view's `zone`, which its instants are said in (#3002): [pages.md](pages.md#the-zone-a-views-times-are-said-in); a text column at the right, `align`, and a call tree row's `length` to the millisecond (#3014): [pages.md](pages.md#table), [Call tree](pages.md#call-tree); a kind's `unread` and a rail count's `unread`, so the reader marks failed items as read and the rail counts what is new (#3020): [pages.md](pages.md#a-count-the-reader-can-clear); the descriptor's `compares_read`, the form saves you compare with the values they were read as, which the write queue then doesn't hold on the mirrored record (#2966): [descriptor.md](reference/descriptor.md#compares_read) |
| 1.22.0 | `sink.position-refused`, with which a sync says that it can't go on from its cursor, so that a reader whose removal is held back can still accept it (#3145): [sync.md](sync.md#a-cursor-you-cannot-go-on-from) |

## Where a release lives

What the reader pastes under *Install an adapter* is one of:

- **a GitHub repository URL**, `https://github.com/<owner>/<repo>`: its latest release, whose assets must include `knobas-adapter.json` and the file it names;
- **a manifest URL**: any URL of a `knobas-adapter.json`. One of the shape every forge's release downloads have, `<forge>/<owner>/<repo>/releases/download/<tag>/knobas-adapter.json` (GitHub, Gitea, Forgejo), carries its tag, and the forge's release API says which release is the latest. The artifact is fetched from beside the manifest;
- **a local path** to a `knobas-adapter.json`, for development. It has no tag; its hash alone pins it.

Releases are fetched over HTTPS through knobas' HTTP stack, with no credential: a release must be public. Plain HTTP is allowed only to this machine, and only when the reads started there. The manifest may be at most 1 MiB and the artifact 64 MiB.

## Install, update, uninstall, restore

**Install** fetches the release and runs every static check ([testing.md](testing.md#static-what-install-checks)), then shows the reader the adapter's name, version, roles, the hosts it may reach, the permissions it asks for and its limits (the kept memory's bound among them), and writes nothing. Only *Install* installs, held to the hash of what was shown, so a release that moved in between is refused. knobas stores the component in the profile under its hash, records the repository, the tag and the hash, and re-hashes the stored file at every start: the code that holds a credential is the code the reader installed, or none. Install refuses a kind a built-in or an installed adapter already has.

**Update.** knobas checks for a newer release and says one exists; it never switches on its own. Updating shows the new release beside the installed one, runs every static check on it, and is held to what was shown. A refused update leaves the installed adapter as it was. Loading at start runs none of the static checks: an adapter that breaks a rule a later knobas added keeps loading, and Settings names the rule on its row.

**Uninstall** asks, for each source of the adapter, what *Remove source and its items* asks: purge its items, or keep them, disabled.

**Restore.** A backup records each external adapter as repository, tag and hash, with the permissions its manifest asked for and which of them it held, never as the `.wasm`. The restored adapter holds what the backed-up one held. Restoring fetches each release at its recorded tag and refuses an artifact whose hash changed. So **never move a tag or replace a release's assets**: every reader's backup names them. Publish a new version instead.

## A release workflow

The XWiki adapter's [`.github/workflows/release.yml`](https://github.com/BFoerschner/knobas-adapter-xwiki/blob/main/.github/workflows/release.yml), on a pushed tag `v<version>`:

1. fails unless the tag is the crate's version;
2. runs the tests;
3. builds the component and writes the manifest;
4. runs install's static checks on both;
5. publishes `knobas-adapter.json` and the `.wasm` as the release's assets.

The live checks need an instance of the product, so they run on the author's machine before the tag ([testing.md](testing.md)).

When a release changes what a payload holds or how the cursor reads, bump the cursor's version. An adapter reads a cursor of another version as none and walks the source from the top, so every item is rewritten in the new shape on the first run after the update. Remember that the engine does not sweep after that walk ([sync.md](sync.md#deletions)).
