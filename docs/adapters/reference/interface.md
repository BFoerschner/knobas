# The `knobas:adapter` interface, 1.22.0

An external adapter is one WebAssembly component that knobas runs under wasmtime as one more source. Elsewhere this is called a WASM plugin; knobas does not use that word. The component is built against the WIT package `knobas:adapter`, and this page is the reference for its version 1.22.0: every interface, every function, which Rust type each JSON string is, when the host calls it and what the host does with the answer.

What an adapter says about itself is on its own page, [descriptor.md](descriptor.md). How to start is in [quickstart.md](../quickstart.md).

Source: `crates/knobas-wasm-host/wit/`, the one copy of the current WIT: `adapter.wit`, and from 1.8.0 one file per family of functions. The frozen older worlds are `crates/knobas-adapter-sdk/wit-1.0.0/`, `wit-1.3.0/`, `wit-1.5.0/`, `wit-1.6.0/`, `wit-1.7.0/`, `wit-1.8.0/`, `wit-1.9.0/`, `wit-1.10.0/`, `wit-1.11.0/`, `wit-1.12.0/`, `wit-1.13.0/`, `wit-1.14.0/`, `wit-1.15.0/`, `wit-1.16.0/`, `wit-1.17.0/`, `wit-1.18.0/`, `wit-1.19.0/`, `wit-1.20.0/` and `wit-1.21.0/`, each holding its `adapter.wit` (and from 1.8.0 its family files). Decision: [ADR-0028](../../adr/0028-an-external-adapter-is-a-sandboxed-wasm-component-installed-from-a-release.md).

## Package and worlds

```wit
package knobas:adapter@1.22.0;

world hosted {
    import sink;
    import log;
    import download-sink;
    export source;

    include refusals-imports;
    include sink-notes-imports;
    include byte-reads-imports;  // import byte-sink;
    include code-reads-imports;  // import held-trees;
    include passwords-imports;
    include credentials-imports; // import permissions; import credential;
    include memory-imports;      // import memory;
    include follow-up-imports;   // import follow-up-notes;
    include pages-imports;
    include payloads-imports;
}

world adapter {
    include hosted;
    export downloads;
    export query;
    export refresh;
    export docs;
    export tickets;

    include refusals-exports;   // export refusals;
    include sink-notes-exports;
    include byte-reads-exports; // export bytes; export loose-files;
    include code-reads-exports; // export mirrors; export views; export trees; export tree-views; export walks;
    include passwords-exports;  // export passwords;
    include credentials-exports;
    include memory-exports;
    include follow-up-exports;  // export follow-up;
    include pages-exports;
    include payloads-exports;    // export payload-refresh; export payload-views; export backfill; export payload-items;
}
```

From 1.8.0 each family of functions has its own WIT file, `wit/<family>.wit`, with a `<family>-imports` world that `hosted` includes and a `<family>-exports` world that `adapter` includes. A world with no function yet is empty, as `pages-imports` and `payloads-imports` are: neither family imports anything.

`adapter` is the world an external adapter is built against. The Rust SDK generates its bindings from it.

`hosted` is the part the host binds statically. Its one export, `source`, is the only export a component must have. The host looks up `downloads`, `query`, `refresh`, `docs`, `tickets`, `refusals`, `bytes`, `loose-files`, `views`, `trees`, `tree-views`, `mirrors`, `walks`, `passwords`, `follow-up`, `payload-refresh`, `payload-views` and `payload-items` one by one at load, so a component that leaves any of them out still links and gets that read's default. The host provides `sink`, `log`, `download-sink`, `byte-sink`, `held-trees`, `permissions`, `credential`, `memory` and `follow-up-notes` to every component, and a component imports only the ones it uses.

The host reads the component's interface version from the name of its `knobas:adapter/source@<version>` export. A component that exports no `knobas:adapter/source` is refused with `the component exports no knobas:adapter/source, so it is not a knobas adapter`.

Source: `interface_version`, `optional_export` and `WasmAdapter::from_bytes` in `crates/knobas-wasm-host/src/lib.rs`.

## How the SPI's types cross

knobas' adapter SPI is the `Source` trait in `crates/knobas-source/src/lib.rs`. The WIT is a transcription of it. Two kinds of type cross:

- WIT records and variants, for the types the host branches on: the instance, a sync item, the connection info, a write receipt, a run-chain step, the error and the refresh answer.
- `type json = string`, for every other SPI type. The string is exactly what `serde_json` writes for the named Rust type in `knobas-source`, and the host decodes it with that type's own `Deserialize`. Each `json` parameter or result below names its type.

A `json` answer that does not decode fails the call with `SourceError::Protocol` and the message `the adapter's <what> does not decode: <serde error>`, where `<what>` is `descriptor`, `view`, `pipeline settings`, `run log`, `run tests`, `test history`, `run artifacts`, `artifact preview` or `query translation`. A `tickets` or `refusals` answer fails the same way, with the adapter kind in front: `<kind> adapter: the adapter's ticket fields does not decode: <serde error>`, or `field options`, or `refused writes`. A docs projection that does not decode is logged and drawn as the source's failure instead.

| Where | Direction | Rust type of the JSON |
|---|---|---|
| `instance.config` | to the component | the object `config_schema` describes, as stored in `source_config.config` |
| `sync-item.payload` | from the component | `serde_json::Value`, the raw source record |
| `adapter.descriptor` result | from | `knobas_source::SourceDescriptor` |
| `adapter.write` parameter `op` | to | `knobas_source::WriteOp` |
| `adapter.view` result | from | `knobas_source::view::SourceView` |
| `adapter.pipeline-settings` result | from | `knobas_source::pipeline::PipelineSettings` |
| `adapter.run-log` result | from | `knobas_source::run::RunLog` |
| `adapter.run-tests` result | from | `knobas_source::run::RunTests` |
| `adapter.test-history` result | from | a list of `knobas_source::run::TestOutcome` |
| `adapter.run-artifacts` result | from | a list of `knobas_source::run::ArtifactEntry` |
| `adapter.artifact-preview` result | from | `knobas_source::run::ArtifactPreview` |
| `downloads.download` parameter `target` | to | `knobas_source::run::DownloadTarget` |
| `query.translate-query` parameter `saved-view` | to | the saved view's payload as this adapter emitted it |
| `query.translate-query` result | from | `knobas_source::query::Translation` |
| `docs.project` parameter `payload` | to | a record's payload as this adapter emitted it |
| `docs.project` result | from | `knobas_source::docs::DocContent` |
| `docs.edit-section` parameter `payload` | to | a record's payload as this adapter emitted it |
| `tickets.ticket-fields` result | from | `knobas_source::ticket::TicketFields` |
| `tickets.field-options` result | from | `knobas_source::ticket::FieldOptions` |
| `page-views.page-view` parameter `address` | to | `knobas_source::page::PageAddress`: `{"page", "path", "state"}`, `state` a map from a key to a list of values |
| `page-views.page-view` result | from | an optional `knobas_source::view::SourceView` |
| `page-views.page-rail` result | from | an optional `knobas_source::page::PageRail` |
| `page-views.page-older` parameter `address` | to | `knobas_source::page::PageAddress`, as `page-view`'s |
| `page-views.page-rows` parameter `address` | to | `knobas_source::page::PageAddress`, as `page-view`'s |
| `page-views.page-rows` result | from | an optional list of `knobas_source::table::TableRow`, as one JSON array |
| `page-branches.page-branch` parameter `address` | to | `knobas_source::page::PageAddress`, as `page-view`'s |
| `page-branches.page-branch` result | from | an optional list of `knobas_source::call_tree::CallRow`, as one JSON array |
| `page-draws.page-draw` parameter `records` | to | a list of `knobas_source::page::PageRecord`: `{"id", "kind", "payload"}`, the payload as this adapter emitted it |
| `page-draws.page-draw` result | from | an optional `knobas_source::view::SourceView` |
| `page-draws.rail-draw` parameter `records` | to | a list of `knobas_source::page::PageRecord`, as `page-draw`'s |
| `page-draws.rail-draw` result | from | an optional `knobas_source::page::PageRail` |
| `rail-counts.rail-draw-with-counts` parameter `records` | to | a list of `knobas_source::page::PageRecord`, as `page-draw`'s |
| `rail-counts.rail-draw-with-counts` parameter `counts` | to | a list of `knobas_source::page::RecordCount`: `{"kind", "parent"?, "tone"?, "count"}` |
| `rail-counts.rail-draw-with-counts` result | from | an optional `knobas_source::page::PageRail` |
| `page-counts.page-draw-with-counts` parameter `address` | to | `knobas_source::page::PageAddress`, as `page-draw`'s |
| `page-counts.page-draw-with-counts` parameter `records` | to | a list of `knobas_source::page::PageRecord`, as `page-draw`'s |
| `page-counts.page-draw-with-counts` parameter `counts` | to | a list of `knobas_source::page::RecordCount`, as `rail-draw-with-counts`'s |
| `page-counts.page-draw-with-counts` result | from | an optional `knobas_source::view::SourceView` |
| `refusals.refused-writes` parameter `asks` | to | a list of `knobas_source::grants::WriteAsk` |
| `refusals.refused-writes` result | from | `knobas_source::view::WithStanding` of a list of `knobas_source::grants::RefusedWrite` |
| `bytes.file-bytes` result | from | `knobas_source::view::WithStanding` of `"read"`, `{"too_large": {"size": N}}` or `null`; the bytes themselves cross through `byte-sink` |
| `views.view-with-standing` result | from | `knobas_source::view::WithStanding` of an optional `knobas_source::view::SourceView` |
| `views.view-at-tip` result | from | an optional `knobas_source::view::SourceView` |
| `tree-views.tree-ask` result | from | an optional `knobas_source::tree::TreeAsk`: `{"branch", "commit", "place"}`, `place` one of `{"dir": path}`, `"every"`, `{"file": path}` |
| `tree-views.tree-view` `tree` | to | `knobas_source::tree::StoredTree`: `commit`, `root`, `levels` (sha to entries), `repository_url`, `blobs` (sha to an array of bytes) |
| `tree-views.tree-view` result | from | an optional `knobas_source::view::SourceView` |
| `trees.read-tree` result | from | an optional `knobas_source::tree::TreeRead`: `{"read": {"root", "levels"}}` or `{"too_large": {"entries"}}`; `requests` may be left out, the host counts them |
| `trees.read-blob` and `trees.read-archive` results | from | a byte read's answer, `{"answer": "read" \| {"too_large": {"size": N}} \| null}`; the bytes themselves cross through `byte-sink` |
| `mirrors.mirror-view` and `mirrors.mirror-listing` parameters `payload` and `under` | to | records' payloads as this adapter emitted them and the mirror holds them |
| `mirrors.mirror-view` and `mirrors.mirror-listing` results | from | `knobas_source::view::SourceView` |

Source: `crates/knobas-wasm-host/src/convert.rs`, `crates/knobas-wasm-host/src/source.rs`.

## What each call runs in

The host instantiates the component afresh for every call, constructs its `adapter` resource from the instance, calls one function and drops the store. Nothing the component holds in its own memory outlives the call. An adapter carries state from one call to the next in its cursor and, from 1.8.0, in the source's kept memory ([`memory`](#interface-memory-imported-since-180)). A component that trapped leaves nothing behind but what it put there.

Every call has a deadline and a memory cap. The deadline counts the component's running time: instantiation, its own work and a timer it waits on. A request in flight (its wait on the quota and on each piece of its body included) and a wait on the sink or the download sink do not count; each request has its own timeouts instead ([http.md](../http.md#pacing-and-time)). A `docs`, `mirrors` or `tree-views` call's deadline is wall time. The memory cap bounds the linear memories and tables of one call's store together, and it also bounds an outgoing request body, which the host buffers whole.

| Limit | Default | Most a manifest may ask for |
|---|---|---|
| Deadline per call | 600 s | 3600 s |
| Memory per call | 256 MiB | 1024 MiB |
| Kept memory per source, every name and value together (`kept_kib`, since 1.8.0) | 1024 KiB | 65536 KiB |
| Deadline of a `docs`, `mirrors` or `tree-views` call | the adapter's deadline, held to at most 5 s | |
| One log line | cut to 4 KiB | |
| Log lines per call | 100, then one per second; the rest dropped and counted | |

A call that passes the deadline or the cap fails with `SourceError::Protocol` and `the external adapter "<kind>" was stopped at <limit>`. A trap fails with `SourceError::Protocol` and `the external adapter "<kind>" failed: <trap>`. When the call is a sync, its run ends failed. The manifest's `limits` field is described in [release.md](../release.md).

Source: the module docs of `crates/knobas-wasm-host/src/lib.rs`, `crates/knobas-wasm-host/src/limits.rs`, and `failed` in `crates/knobas-wasm-host/src/source.rs`.

## What the component may reach

The host links all of WASI 0.2 and gives it an empty context: no preopened directory, no environment variable, no argument, stdio that goes nowhere, and a socket and name-lookup policy that refuses every address. Anything a component prints to stdout or stderr is lost; write to `log` instead. The wasip2 clocks work, and the fixture component waits on `wasi:clocks/monotonic-clock`.

The only way out is `wasi:http` 0.2's outgoing handler. The host lets a request leave only for a host the adapter's manifest declares, attaches the source's credential itself to requests for the source's own address, redacts the secret out of responses from that address, and paces them on the instance's quota. Without the [`credential`](#interface-credential-imported-since-180) permission, the component never sees the secret. [http.md](../http.md) covers this in full.

Some calls get no way out at all. Their policy allows no host, so every request is refused before a socket opens, whatever the manifest declares:

- every `docs` call;
- every `mirrors` and `tree-views` call, which draw from what knobas already holds;
- the two `descriptor` calls at load, before any source exists.

A component that imports anything the host does not provide fails to link and is refused at load with `the component cannot be linked: ...`.

Source: `HostState::new` and `from_bytes` in `crates/knobas-wasm-host/src/lib.rs`, the module docs of `crates/knobas-wasm-host/src/net.rs`, `docs_store` and `probe_store` in `crates/knobas-wasm-host/src/source.rs`, and the fixture's `descriptor` in `crates/knobas-wasm-fixture/src/lib.rs`.

## Interface `types`

```wit
type json = string;
type cursor = string;
record fault { status: option<u16>, message: string }
record moved { base: string, current: string }
variant source-error {
    unauthorized(option<u16>),
    unreachable(string),
    unconfirmed(fault),
    protocol(fault),
    sink(string),
    moved(moved),
}
record instance { id: string, kind: string, display-name: string, base-url: string, config: json }
record sync-item {
    entity: string, kind: string, title: string, body-text: string,
    author: option<string>, updated-at: option<string>, payload: json,
    web-url: option<string>, deleted: bool,
}
record connection-info {
    account: option<string>, server-version: option<string>,
    secret-expires-at: option<string>, detail: option<string>,
    discovered: list<tuple<string, string>>,
}
record run-chain-step { pipeline: string, name: string, run: option<sync-item> }
record write-receipt { remote-id: option<string> }
```

`cursor` is `knobas_source::Cursor`, an opaque position the adapter defines. knobas stores it and hands it back.

`source-error` is `knobas_source::SourceError`, variant for variant. Which variant to raise when is in [descriptor.md](descriptor.md#sourceerror). It crosses as this WIT variant, not as JSON. For comparison, the Rust type's serde form, which a test or a log may show, is `{"Unauthorized":{"status":401}}`, `{"Unreachable":"connection refused"}`, `{"Protocol":{"status":422,"message":"no such space"}}` or `{"Protocol":{"status":null,"message":"page 4711 has no version"}}`.

`instance` is `knobas_source::instance::SourceInstance` without its auth method, secret and account. `id` is the instance id the person chose, and the namespace of every entity the source emits. `kind` is the adapter kind. `config` is JSON text; the SDK reads text that is not JSON as `null`.

`sync-item` is `knobas_source::SyncItem`. The host converts each one and fails the call with `SourceError::Protocol` when:

- `entity` does not parse as an `EntityRef`: `item entity "<text>" is not an entity id: <why>`;
- `payload` is not JSON: `item <entity> payload is not JSON: <why>`;
- `updated-at` is not RFC 3339: `item updated-at "<text>" is not RFC 3339: <why>`.

An `EntityRef` is `<namespace>:<key>`, split on the first `:`, both halves holding something other than whitespace. The key may hold further `:` and `#`. The namespace must be the instance id; the contract battery checks that, not the host. The host does not check that `kind` is a declared entity kind either; the battery does. See [sync.md](../sync.md).

A sync item as it crosses, for a wiki page:

| Field | Value |
|---|---|
| `entity` | `"tidewiki:4711"` |
| `kind` | `"page"` |
| `title` | `"Spring tides"` |
| `body-text` | `"Spring tides"` |
| `author` | `some("hal")` |
| `updated-at` | `some("2026-11-12T09:30:00Z")` |
| `payload` | `"{\"id\":\"4711\",\"title\":\"Spring tides\",\"space\":{\"key\":\"OPS\",\"name\":\"Operations\"},\"ancestors\":[]}"` |
| `web-url` | `some("https://wiki.example.org/page/4711")` |
| `deleted` | `false` |

`connection-info` is `knobas_source::ConnectionInfo`. `secret-expires-at` must be RFC 3339 or `test-connection` fails with `SourceError::Protocol`. `discovered` becomes a map keyed by `config_schema` property, described under [`config_schema`](descriptor.md#config_schema).

`run-chain-step` is `knobas_source::pipeline::RunChainStep`: `pipeline` is the step's pipeline as an `EntityRef` string, and `run` its run, which converts as a sync item does. `write-receipt` is `knobas_source::WriteReceipt`; [writes.md](../writes.md) says when `remote-id` is set.

Source: `crates/knobas-wasm-host/wit/adapter.wit`, `crates/knobas-wasm-host/src/convert.rs`, `crates/knobas-spi-types/src/entity.rs`, `crates/knobas-adapter-sdk/src/convert.rs`.

## Interface `memory`, imported, since 1.8.0

The source's kept memory ([ADR-0065](../../adr/0065-an-external-adapter-does-what-a-built-in-can-under-permissions-the-reader-grants.md), *The kept memory*): named values the host keeps for one source between calls. Each call still runs in a fresh instance. What a call keeps, every later call of the same source reads, whichever of the app's builds of the source it runs in (a sync, a write and a refresh each build one), and two calls running at once see each other's writes. No permission is needed. [memory.md](../memory.md) says what to keep and for how long.

The store is the host's memory and nothing else. It is dropped when the source is built again with another base URL, config, credential or permission, when the adapter is updated or removed, and when knobas quits. It is never written to disk or to a backup. Its bound is the manifest's `limits.kept_kib`, counted over the bytes of every name and value together.

### `get: func(name: string) -> option<list<u8>>`

The value kept under `name`, or `none`. A call that runs for no source (the docs projection, a check at load) has no kept memory and gets `none`.

### `set: func(name: string, value: list<u8>) -> result<_, string>`

Keeps `value` under `name`, in place of what was there. The error, a sentence naming why, comes back when the store would pass its bound with the value (replacing a value frees what it held first), when the call runs for no source, or when the source was built again since the call began. Nothing is kept then.

### `remove: func(name: string)`

Forgets what is kept under `name`, if anything is.

The SDK wraps all three as `knobas_adapter_sdk::memory::{get, get_text, set, set_text, remove}`. A component built against 1.7.0 or earlier does not import the interface.

Source: `memory::Host` and `Slots` in `crates/knobas-wasm-host/src/family/memory.rs`, `WasmAdapter::build` in `crates/knobas-wasm-host/src/lib.rs`, `crates/knobas-wasm-host/wit/memory.wit`.

## Interface `follow-up-notes`, imported, since 1.8.0

Work that outlives a call ([ADR-0065](../../adr/0065-an-external-adapter-does-what-a-built-in-can-under-permissions-the-reader-grants.md), *Follow-up calls*). [memory.md](../memory.md#finishing-work-behind-an-answer) shows the pattern.

### `leave: func(note: string) -> bool`

Leaves `note` for a follow-up call. Once the call has returned, the host calls the [`follow-up`](#interface-follow-up-exported-optional-since-180) export with it, in a fresh instance of the same source, and nobody waits on it. `true` when the host will make the call. `false` when it dropped the note, and the source's log says why, once per call and reason:

| Dropped when | Log reason |
|---|---|
| the component exports no `follow-up` | `the component exports no follow-up` |
| the call runs for no source (the docs projection, a check at load) | `the call runs for no source` |
| the note is longer than 64 KiB | `the note is longer than 64 KiB` |
| the call is itself a follow-up three deep | `follow-ups go at most three deep` |
| one call of the source already led to 16 follow-ups, its follow-ups' own notes counted | `one call leads to at most 16 follow-ups` |

A call's notes are handed on when its store goes, however the call ended: a call that failed or was stopped at its deadline still has the notes it left made.

## Interface `follow-up`, exported, optional, since 1.8.0

### `follow-up: func(instance: instance, note: string) -> result<_, source-error>`

The work a note names. It runs under the adapter's deadline and memory cap like any call, its requests wait in the background lane behind a person's, and it reads and writes the source's kept memory: that is where its result goes, for the next call to read. It may leave notes of its own, up to the caps above. An error is logged for the source (`the external adapter's follow-up failed: …`) and fails no read. When the source is built again with another config, credential or permission, or the adapter is updated or removed, its follow-ups still pending or running are dropped.

The SDK exports it for every component and calls `Adapter::follow_up(&self, note)`, which does nothing by default; `knobas_adapter_sdk::follow_up::leave` wraps the import. A component built against 1.7.0 or earlier neither imports `follow-up-notes` nor exports `follow-up`, and runs nothing after a call.

Source: `crates/knobas-wasm-host/src/family/follow_up.rs`, `crates/knobas-wasm-host/wit/follow-up.wit`.

## Interface `page-views`, exported, optional, since 1.9.0

### `page-view: func(instance: instance, address: json) -> result<option<json>, source-error>`

`Source::page_view`: the view of one address on the page a custom role's claim declares ([descriptor.md](descriptor.md#a-custom-roles-page)), read from the source. An address is the page (the custom role), a path the adapter owns and the view state knobas keeps in the address; the source is the instance. The answer is a source view, a page head block first:

```json
{"page": "wasm-fixture:survey-desk", "path": "", "state": {}}
```

The view state is by key the values the reader set, `{"tab": ["lanes"], "state": ["failed", "waiting"]}`. The component is handed only the keys its page names in `state_keys` ([descriptor.md](descriptor.md#a-custom-roles-page)), each value not empty and at most 256 characters, a key's values sorted and once each. A page head's `tabs`, `[{"name": string, "key": string, "value": string or null}]`, are addresses: each sets `key` to `value`, or unsets it for null, and keeps the other keys. A page head's `pace` (optional, since spec #2719's #2743) is a pace of the view's own, `"2s"`, `"5s"`, `"15s"`, `"1m"` or `"press"`: while that view is shown knobas reads it again at that pace, over the reader's choice and the page's default ([descriptor.md](descriptor.md#a-custom-roles-page)). Name `"2s"` where a running thing is followed closely, and `"1m"` or `"press"` for a form.

The empty path is the page's first address, which its nav entry opens. A path the component does not know is its own view of it, a head saying so, never none. None is no page: another role's, or a component that brings none. A failed read is an error, and the page draws a line naming it under the page's crumbs. It has the adapter's HTTP allowance, under its deadline and memory cap. The page's name and the source's lead the crumbs, so a page head names neither.

The SDK exports it for every component and calls `Adapter::page_view(&self, address)`, which answers none by default. A component built against 1.8.0 or earlier has no such export, and its sources have no page.

A view may arrange its blocks (#2731): `columns`, each column one block on a typed track, a `stack` of blocks under each other, and a `side_panel` whose `panel` stays in view beside its `main`; and a `note`, a line with a `tone` and `actions`. [pages.md](../pages.md#the-blocks) has an example of every block a page draws. A view may hold a filters block (#2734): `{"type": "filters", "pills": [...], "search": {...}, "range": {...}, "note": string or null}`, each part bound to a key of the view state. A pill is `{"label", "key", "value", "count": number or null, "tone": tone or null}`: a press adds its value to the key's values or takes it away, so several can be on. The search is `{"key", "label"}`: its words are the key's one value. The range is `{"key", "label", "options": [{"label", "value": string or null}]}`: the option whose value is null is the key unset. Answer the narrowed view for the state you are handed, and give the table a `no_match` line while a filter is set, saying what you searched.

A table's row may name its item and carry actions (#2748): `"entity"`, the item's id as your sync emits it (`"<source>:<key>"`), and `"actions"`, the row's source actions, each a view action as a page head's toolbar holds (`write_op` `"source_action"`, the action's `id` among its fixed `values`, declared in `source_actions`). An action targets the item it names in its own `entity`, else the row's; the write goes through knobas' write queue, as every write does, and reaches your `write` as `source_action { entity, id, fields }`. Draw an action the row cannot take now with its `disabled` reason, and leave out one that can never apply to it. One with fields, a `confirm` sentence or `danger` asks in its dialog first; one with none goes when pressed. After the write lands knobas reads the item back by `refresh` and reads the page again every 2 s for 20 s, so answer both with the state the write set: the row's echo, *queued* then *sent*, goes once a read shows it.

An action that names no item, on a page head or on a row with no `entity`, targets the address it is pressed on (#2749): a channel, a check, the page itself, which you need not sync to hang a button on. Your `write` gets `source_action { entity, id, fields }`, where `fields` carry the page address beside the dialog's answers, under the key `"knobas:address"` (`ADDRESS_FIELD`), as the JSON of the address a read of it is handed (`{"page", "path", "state"}`, only your page's `state_keys`), and `entity` is knobas' target for it, `"<source>:<page>/<path>"`, which the queue orders by. Read the address with `WriteOp::address()`, not from the entity, and pass on no field whose name starts `knobas:` to your tool; never name a dialog's field so. Such a write is never held because something changed, since knobas holds no record of an address, and no item is read back after it: the page reads the address again every 2 s for 20 s.

### `page-rail: func(instance: instance, page: string) -> result<option<json>, source-error>`

`Source::page_rail`: the rail of the source's page `page` (the custom role), read from the source (#2735). knobas stacks every source that fills the role into one tree, each a top row it names as the reader named the source in Settings, and asks each source's component for its own rows alone: a component is never told of its sibling sources.

```json
{"rows": [{"key": "lanes", "label": "Lanes", "tone": "err", "path": "", "state": {"tab": ["lanes"]}, "folded": false, "rows": [
  {"key": "reefer", "label": "Reefer lane", "tone": "info", "path": "", "state": {"scope": ["reefer"]}}
]}]}
```

A row is a scope of the page: `key` is its identity among its siblings, which knobas remembers its fold by; `tone`, optional, is its mark; `path` and `state` are the address it opens on the same page and source, and the row whose address the page stands on is drawn as picked, so name the scope as a key of the view state (`state_keys`) and answer the view's table for it. `rows`, optional, fold under it, and `folded`, optional, starts the fold shut. `counts`, optional, on a row and on the rail itself for the source's own row, are up to three `{"tone", "count", "title", "path", "state"}`, drawn as bubbles in fixed columns by their place in the list (keep a column's tone the same down the rail, and give a zero rather than leave one out): `title` says what it counts, and `path` and `state` are the address a press opens, the row's scope with that state's pill on. knobas sums nothing: a group's counts are yours. `entity`, optional (#2753), is the entity id of the item a row is a scope of, `<source>:<key>`: where that item is the parent of a kind whose items expire ([descriptor.md](descriptor.md#a-kind-whose-items-expire)), the row's menu offers *Keep finished…*, where the reader keeps the parent's and its groups' finished items for times of their own, which your adapter never sees. None is no rail: the source's row stands alone. A failed read is an error, which the rail says under the source's row. It has the adapter's HTTP allowance, under its deadline and memory cap.

The SDK exports it for every component and calls `Adapter::page_rail(&self, page)`, which answers none by default. A component built against 1.8.0 or earlier has no such export.

### `page-older: func(instance: instance, address: json, table: string, before: string, count: u32) -> result<option<list<sync-item>>, source-error>`

`Source::page_older`: the rows of `address`'s table `table` past what the mirror keeps, read from the source (#2747), as `older-runs` reads Builds' runs past the sync's window. Give the table block an `older`, `{"more": "Older transfers", "start": "The start of the yard's log."}`, and knobas asks as the reader nears the table's end or presses `more`: `table` is the table's `id`, empty for the view's table that names none (#2773), `before` is the key of that table's last row (empty for a table with no row, and then answer the items past what your table's answer lists), `count` how many, at most 200. Answer the items before it, newest first, narrowed by the view state as your table is (a search or a range reaching past the mirror is answered here), each the `sync-item` your sync would have emitted. knobas draws them with your `page-draw` and joins the rows of the drawn table with the same `id` under the table's, so draw a record you are handed here as you draw one from the mirror; it stores nothing, and such an item is in the launcher only once a refresh or a run brings it. Fewer than `count` is the start of the history, and the table says `start`; so is an answer that draws no row past the table's last. knobas asks nothing past a table drawn from the mirror, only once your `page-view` has answered. None is no older rows. It has the adapter's HTTP allowance; a failed read is an error, which the table says under its rows with *Try again*.

The SDK exports it for every component and calls `Adapter::page_older(&self, address, table, before, count)`, which answers none by default. A component built against 1.8.0 or earlier has no such export.

### `page-rows: func(instance: instance, address: json, table: string, keys: list<string>) -> result<option<json>, source-error>`

`Source::page_rows`: the rows of `address`'s table `table` keyed `keys`, read from the source whatever the address's view state narrows (#2766, ADR-0067). `table` is the table's `id`, empty for the view's table that names none (#2773): each table of a view is asked for its own rows, one call a table. A watched table keeps a row where the reader had it when a later answer of its address leaves the row out, because it stopped matching the reader's filter (a running transfer under the pill *running* that finished), until the reader filters again. After each read of the address that answered, knobas asks for those keys, at most 200 a call (one call out at a time, those asked least lately first, so a longer list is read over the next reads), in the background lane and within the source's four page reads in flight, and draws each row you answer in its new state where it stood. Answer a JSON array of `TableRow`s, each as the table `table` names draws it, with its columns, in any order; leave out a key you no longer know, and knobas keeps that row muted as last answered. None is no rows by key, and every such row stays muted. It has the adapter's HTTP allowance; a failed read is an error, which the page says nowhere: the rows stay as drawn.

The SDK exports it for every component and calls `Adapter::page_rows(&self, address, table, keys)`, which answers none by default. A component built against 1.8.0 or earlier has no such export.

Source: `crates/knobas-wasm-host/src/family/pages.rs`, `crates/knobas-wasm-host/wit/pages.wit`, `crates/knobas-source/src/page.rs`, `crates/knobas-source/src/filters.rs`, `page_view` and `page_rail` in `crates/knobas-app/src/sources/crud.rs`; `crates/knobas-wasm-host/tests/it/pages.rs`.

## Interface `page-draws`, exported, optional, since 1.9.0

### `page-draw: func(instance: instance, address: json, records: list<json>) -> option<json>`

`Source::page_draw`: the view of `address` as far as the mirror's records draw it, before the source answers (#2738, ADR-0042). `records` are the live items of the kinds your page names in `draws` ([descriptor.md](descriptor.md#a-custom-roles-page)), newest first, at most 1,000 of each kind, each `{"id": entity id, "kind": kind, "payload": json}` as your sync emitted it; an address that shows an item is handed that item, its parent and its children first and none of the item's own kind besides them ([pages.md](../pages.md#items-handed-beside-an-address)); `address` carries the view state, so a filter is drawn from the mirror too. Draw them with the blocks `page-view` draws, so where nothing moved since the sync the source's answer lands on the same view. knobas says the view is as of the last sync and draws its actions disabled until the source has answered. None draws nothing, and the page waits for the source: answer none for an address the records cannot draw, such as an item the mirror does not hold.

A pure call, as `mirrors.mirror-view` is: the host grants it no HTTP, the docs projection's deadline and no kept memory, and a call that fails draws nothing. It is drawn for an address never read, and for one whose held read is older than the last change in the mirror to what it draws: the item it shows and its children, else any item of the source.

The SDK exports it for every component and calls `Adapter::page_draw(&self, address, records)`, which draws nothing by default. A component built against 1.8.0 or earlier has no such export.

### `rail-draw: func(instance: instance, page: string, records: list<json>) -> option<json>`

`Source::rail_draw`: the rail of the source's page `page` as far as the mirror's records draw it (#2739), handed the records `page-draw` is. Draw the rows and counts `page-rail` answers. knobas draws it for every source when the page opens, so after a restart the whole tree stands before any source answers, and for a source the reader shut, which it reads nothing of and whose top row then shows the counts of its last sync. None draws nothing, and the source's row stands alone until it answers; knobas asks none of a source that never synced. A pure call, as `page-draw` is; the SDK calls `Adapter::rail_draw(&self, page, records)`, which draws nothing by default.

Source: `crates/knobas-wasm-host/src/family/pages.rs`, `crates/knobas-wasm-host/wit/pages.wit`, `crates/knobas-app/src/sources/page_draw.rs`, `page_held` in `crates/knobas-app/src/sources/crud.rs`; `crates/knobas-wasm-host/tests/it/page_draws.rs`.

## Interface `rail-counts`, exported, optional, since 1.12.0

```wit
// wit/pages.wit
rail-draw-with-counts: func(instance: instance, page: string, records: list<json>, counts: list<json>) -> option<json>;
```

`Source::rail_draw_with_counts`: `rail-draw` handed the mirror's counts beside its records (#2826). The records are `rail-draw`'s, at most 1,000 of each kind, so past that many a kind's records are its newest and not every one. The counts are every one: each `{"kind": "transfer", "parent": "yard:lane-reefer", "tone": "err", "count": 1203}` says how many live items of a kind your page `draws` name that parent and draw their state chip in that tone. `parent` is the parent's entity id, its key read as the kind's `parent` declaration reads it (the first candidate whose parent carries a key; of a chain, the last), and `tone` the chip's as the kind's `state` map draws it with the reader's own tone for a word over it, as the nav counts it. Each is left out for items that name no parent key or draw no tone. A parent and tone no item stands in has no count. Count your rail from the counts, and draw the rows and counts `page-rail` answers, as `rail-draw` does. The contract battery's clause 42 hands it the full sync's live records and the counts of exactly those, and holds that it draws what `rail-draw` draws from the records.

knobas asks it in place of `rail-draw`, a pure call as that is, with the counts read beside the records. knobas keeps the counts per source and kind as the mirror changes (`sync.kind_count`, #2828), so the read takes a few stored rows a kind, never every payload. Where they cannot be read it asks `rail-draw`. A component that does not export it, any built against 1.11.0 or earlier, is asked `rail-draw` with the records alone. The Rust SDK's `Adapter::rail_draw_with_counts` defaults to `rail_draw`.

Source: `family::pages` and `WasmSource::rail_draw_with_counts` in `crates/knobas-wasm-host/src/`, `Source::rail_draw_with_counts` and `RecordCount` in `crates/knobas-source/src/`, `counts` and `rail` in `crates/knobas-app/src/sources/page_draw.rs`, `crates/knobas-sync/src/kind_count.rs`, #2826, #2828.

## Interface `page-counts`, exported, optional, since 1.20.0

```wit
// wit/pages.wit
page-draw-with-counts: func(instance: instance, address: json, records: list<json>, counts: list<json>) -> option<json>;
```

`Source::page_draw_with_counts`: `page-draw` of a list address handed the mirror's counts beside its records (#3060). A list is an address that names no item of the page. The counts are `rail-draw-with-counts`'s: every live item of a kind your page `draws`, by parent and by the tone of its state chip, however many the mirror holds. Count a pill from them where they say what it counts. Where the view state narrows further (a search, a range, two state words of one tone), count from the records as `page-draw` does. The contract battery's clause 55 hands the page's own address the full sync's live records and the counts of exactly those, and holds that it draws what `page-draw` draws from the records.

knobas asks it in place of `page-draw` for a list, a pure call as that is, with the counts read beside the records. An address that names an item is asked `page-draw` and no counts are read for it. When the rail and a list are drawn at the same moment, as on a page's first paint, one read of the counts serves both. Where the counts cannot be read knobas asks `page-draw`. A component that does not export it, any built against 1.19.0 or earlier, is asked `page-draw` with the records alone. The Rust SDK's `Adapter::page_draw_with_counts` defaults to `page_draw`.

Source: `family::pages` and `WasmSource::page_draw_with_counts` in `crates/knobas-wasm-host/src/`, `Source::page_draw_with_counts` in `crates/knobas-source/src/`, `DrawReads` and `draw` in `crates/knobas-app/src/sources/page_draw.rs`; `crates/knobas-wasm-host/tests/it/page_draws.rs` and `crates/knobas-app/tests/it/page_draw_handed.rs`, #3060.

## Interface `direct-actions`, exported, optional, since 1.15.0

```wit
// wit/pages.wit
direct-action: func(instance: instance, action: json) -> result<json, source-error>;
```

`Source::direct_action`: a source action sent **directly**, at once and never queued (spec #2870, #2874). A form's *Test* is one, a **check** that changes nothing at the source, and a *Save* that changes a secret field another. `action` is a `DirectAction`: `{"id": "test_lane_settings", "entity": "yard:lane-reefer", "address"?: {...}, "fields": [...]}`, the target an item or, with `address`, the page address the form stands on, and every field of the form, each `{"kind": "plain", "id", "read", "edited"}` or `{"kind": "secret", "id", "set", "edited": string|null}`, a secret's value the reader's, in the clear, and `null` where none was typed. Answer a `DirectAnswer`: `{"answer": "done", "line"?: {"tone": "ok", "text": "..."}}`, the line drawn in the form's foot in its tone, or `{"answer": "refused", "reason": "..."}`. A failure is an error, as a write's; a call that went out and got no answer is `source-error.unconfirmed`, and knobas never sends it again. knobas compares nothing for it, so check inside the action that its target has not moved.

**Declare it.** The descriptor's `direct_actions` lists each source action that may be sent this way, `{"id": "test_lane_settings", "check": true}`, each one of your `source_actions`, named once; a form's `test` must be one declared as a check, and on a form with a `secret` field its `save` one declared without `check` (clauses 46 and 47; install refuses a list that is not your source actions, each once). knobas calls `direct-action` only for one declared, and refuses any other by name without a call; refuse one yourself by name too (clause 47 sends you every source action you do not declare direct, and expects `protocol` with no status).

**How the host holds it.** As it holds `passwords-write`, with no permission: every log line you write during the call is dropped, none of its requests is sent a second time, and every secret value the action carried is redacted from the error you answer and from a `done` answer's `line` and a `refused` answer's `reason`. A check is followed by no read; after a direct write that is done, knobas reads the target again (#2875).

A component that does not export it, any built against 1.14.0 or earlier, has its `direct_actions` dropped, so it declares none. The Rust SDK's `Adapter::direct_action` refuses every action by name.

Source: `family::pages::direct_action` and `WasmSource::direct_action` in `crates/knobas-wasm-host/src/`, `Source::direct_action` and `direct` in `crates/knobas-source/src/`, `crud::direct_action` in `crates/knobas-app/src/sources/`, #2874.

## Interface `page-branches`, exported, optional, since 1.17.0

```wit
// wit/pages.wit
page-branch: func(instance: instance, address: json, key: string) -> result<option<json>, source-error>;
```

`Source::page_branch`: the children of row `key` of `address`'s call tree, read from the source when the reader opens a row the tree sent with `unsent` (#2982, [pages.md](../pages.md#call-tree)). Answer a JSON array of `CallRow`s as the tree's rows are drawn: each keyed apart from every other row of the tree, its own children sent in `rows` or said `unsent`, none `here`. knobas asks in the person's lane and stores nothing; a branch the reader opened stays as read until they fold it and open it again. None is no branch read, and the row says its children can't be read; the battery refuses it for a row the tree sent `unsent`. An empty array is a branch whose children went since the tree was sent. It has the adapter's HTTP allowance; a failed read is an error, which the row says in place of its children. The battery's clause 51 reads each unsent row of the trees it reads once and holds the answer.

A component that does not export it, any built against 1.16.0 or earlier, answers none. The Rust SDK's `Adapter::page_branch` answers none by default.

Source: `family::pages::page_branch` and `WasmSource::page_branch` in `crates/knobas-wasm-host/src/`, `Source::page_branch` and `call_tree` in `crates/knobas-source/src/`, `crud::page_branch` in `crates/knobas-app/src/sources/`, #2982.

## Interface `sink`, imported

Where a syncing adapter hands its items. It is `knobas_source::Sink`, owned by the host.

### `item: func(item: sync-item) -> result<_, source-error>`

Hands one item to the sync and waits until the engine has answered it, so one item is in flight at a time. Called only during `sync`; outside one it answers `protocol` with `sink.item was called outside a sync`.

The host converts the item first. A `page` item, when the component exports `docs`, gets its search text rebuilt from the projection before the engine sees it, as [`docs`](#interface-docs-exported-optional-since-150) says.

An error here is the sink's, and the adapter returns it from `sync` unchanged. The host also remembers the first error, whether the engine refused the item or the item did not convert: from then on every `item` call answers that error, and the sync fails with it whatever `sync` returns. A component that swallows the error and returns a cursor still fails the run.

### `walked: func(done: u64, of: option<u64>, unit: string)`

Since 1.3.0. How far the run's outer walk has got: `done` units of `of`, with `none` when the adapter cannot know the total. `unit` is a plural noun the UI prints as it is, such as `"repositories"`. Call it before each unit and once after the last, so a run that hands no item still moves a progress bar. It returns nothing and cannot fail the sync. The host ignores it outside a sync and after the sink has failed. A component built against 1.0.0 to 1.2.0 does not import it and reports nothing.

### `otp-key: func(entity: string, key: json)`

Since 1.8.0. The one-time-code key of the password entry `entity` (`Sink::otp_key`, [ADR-0056](../../adr/0056-passwords-are-a-role-and-a-secret-never-rests.md)): the one way a code key leaves an adapter. Hand it right after the entry's item, and never put it in the item: the battery's clause 17 fails a key found in any title, search text or payload, and an entry whose record says it has a readable code key exactly when a key was handed for it. `key` is an `OtpKey`:

```json
{"secret": "JBSWY3DPEHPK3PXP", "digits": 6, "period": 30, "algorithm": "SHA1"}
```

`secret` is Base32, upper case, without padding; `algorithm` is `"SHA1"`, `"SHA256"` or `"SHA512"`. The host clears the key's text once decoded and keeps the key in the OS keychain once the run commits: a run that walked every entry replaces the stored keys, any other adds to them. It writes the key to no table, file or log line. A key from a source that does not fill the passwords role under its permission, for an entity of another source, or one that does not decode is dropped, and the host's log says only that one was. It returns nothing and cannot fail the sync. The SDK wraps it as `Sink::otp_key`. A component built against 1.7.0 or earlier does not import it and hands no key.

### `walked-whole: func(kind: string)`

Since 1.8.0. This run handed every item of `kind` the source's current scope holds, as a run handed no cursor would (`Sink::walked_whole`). Say it on a run handed a cursor that walked the kind whole anyway, because the scope changed and the position no longer applied. The engine then sweeps that kind as after a run without a cursor, and retires what the run did not hand. The other conditions still hold: the descriptor declares the kind `full_sync_exhaustive`, the run handed at least one item of it, the run is no backfill, and `sync` returns ok. Call it once the walk has ended: said of a walk that stopped early, it retires what the walk never reached. On a source that fills the passwords role, saying it of `password_entry` also has the run's code keys replace the stored ones ([`otp-key`](#otp-key-funcentity-string-key-json)), and that replacement does not wait for the run to have handed an entry. It returns nothing and cannot fail the sync. The host ignores it outside a sync and after the sink has failed. The SDK wraps it as `Sink::walked_whole`. A component built against 1.7.0 or earlier does not import it, and its runs handed a cursor sweep nothing.

### `left-out: func(why: string)`

Since 1.8.0. This run left part of the source out because the source would not serve it, and why, in one line the source's row shows beside its last sync (`Sink::left_out`), such as *boards unavailable: the licence does not cover them (403)*. Use it for an optional read that the source's licence or the account's access does not cover, while the reads the run stands on answered. A credential the source refused is still `unauthorized` and fails the run. The engine keeps the last line a run said. A run that says none clears the line, and a run that fails leaves it as it was. The host takes any spelling of the source's secret out of the line before the engine sees it. It returns nothing and cannot fail the sync, and the host ignores it outside a sync and after the sink has failed. The SDK wraps it as `Sink::left_out`. A component built against 1.7.0 or earlier does not import it and shows no line.

### `position-refused: func(why: string)`

Since 1.22.0 (#3145, [ADR-0074](../../adr/0074-an-adapter-says-when-it-cannot-go-on-from-its-position.md)). The cursor this `sync` was handed is one you cannot go on from, and why, in one line for the reader (`Sink::position_refused`), such as *the server no longer has journal 4711*. Say it for a cursor the server no longer has, one too far behind to catch up from, or one this build cannot read and will not walk without. Then return the error you would return without it, in the same fault class.

With no removal held back on the source, the run fails with that error and nothing else follows: the reader's *Backfill* is the way on. While knobas [holds a removal back](../sync.md#deletions), a backfill is refused. Then knobas drops what this walk handed and asks [`backfill.sync-anew`](#interface-backfill-exported-optional-since-1120) in the same run, handed the refused cursor, or `sync` with none where you don't export it. That walk sweeps, and nothing goes that the reader didn't accept.

It counts only on a `sync` that was handed a cursor and fails. The last line said wins. The host takes any spelling of the source's secret out of it. It returns nothing and cannot fail the sync, and the host ignores it outside a sync and after the sink has failed. The SDK wraps it as `Sink::position_refused`. A component built against 1.21.0 or earlier does not import it, and its run fails as before.

Source: `sink::Host` and `WasmSource::sync` in `crates/knobas-wasm-host/src/source.rs`, `Sink` in `crates/knobas-source/src/lib.rs`, `otp_key` in `crates/knobas-wasm-host/src/family/passwords.rs`, the SDK's `walked_whole`, `left_out` and `position_refused` in `crates/knobas-adapter-sdk/src/family/sink_notes.rs`.

## Interface `download-sink`, imported, since 1.1.0

Where a download's bytes go: `knobas_source::run::DownloadSink`, owned by the host, which writes each chunk to the file as it arrives. The adapter streams into it, so neither side holds a download whole.

### `start: func(file-name: string) -> result<_, source-error>`

Once, before the first byte: the file name the source suggests. The host does not trust it as a path.

### `write: func(bytes: list<u8>) -> result<_, source-error>`

The next bytes, in order. Each call waits until the host has written them.

Called only during `downloads.download`; outside one, either function answers `protocol` with `download-sink was called outside a download`. A second `start` or a `write` before `start` fails the download with `protocol`. As with `sink.item`, the first error is remembered and the download fails with it whatever `download` returns.

Source: `DownloadSlot` in `crates/knobas-wasm-host/src/source.rs`.

## Interface `byte-sink`, imported, since 1.8.0

Where a byte read's bytes go (`bytes.file-bytes`, `trees.read-blob`, `trees.read-archive`, and every later byte read): owned by the host, which keeps them in its own memory (an archive in an anonymous temporary file of its own) and holds the read's cap. Bytes never cross as JSON. Write each chunk as you read it, so the component never holds the file whole and is not stopped at its memory cap for a large one.

### `write: func(bytes: list<u8>) -> result<_, source-error>`

The next bytes of the answer, in order. A write that takes what the read has written past its cap is refused with `sink`, and so is every later one. The host keeps none of it and answers the read as too large, with the bytes offered as its size, whatever the function then returns: return the error as it came. A component that traps instead, say on an unwrapped refusal, fails the read as any trap does, and is not answered as too large. Called outside a byte read, it answers `sink` with `byte-sink was called outside a byte read`.

The Rust SDK wraps it as `ByteSink`, which also tells the adapter the read's cap (`ByteSink::cap`).

Source: `ByteSlot` in `crates/knobas-wasm-host/src/family/byte_reads.rs`; `ByteSink` in `crates/knobas-adapter-sdk/src/family/byte_reads.rs`.

## Interface `held-trees`, imported, since 1.8.0

Which trees knobas already holds, asked during `trees.read-tree`: what stands in for the `HeldTrees` a built-in's read is handed. The SDK hands it to `Adapter::read_tree` as `knobas_adapter_sdk::HeldTrees`. Outside a tree read both functions answer none.

### `held: func(sha: string) -> option<u64>`

The entries of the tree `sha` and of every level below it, where knobas holds its level. A level it holds is not read again, nor anything under it.

### `estimate: func() -> option<u64>`

How many entries a tree of this repository held last, where knobas holds any of its levels yet: what to weigh a level-by-level walk against reading the whole tree by, as knobas' Gitea adapter does.

Each answer comes from the tree pass's own task; the wait for it is not counted against the call's deadline.

Source: `crates/knobas-wasm-host/wit/code-reads.wit`; `HeldSlot` and `read_tree` in `crates/knobas-wasm-host/src/family/code_reads.rs`; `HeldTrees` in `crates/knobas-adapter-sdk/src/family/code_reads.rs`.

## Interface `log`, imported

### `log: func(level: level, message: string)`

`level` is one of `trace`, `debug`, `info`, `warn`, `error`. The line goes into knobas' own log, tagged with the source id, or with the adapter kind for a call that has no source, such as a `docs` call. It is cut to 4 KiB, and a call writes 100 lines and then one per second; the host drops the rest and logs how many it dropped.

Source: `log::Host` in `crates/knobas-wasm-host/src/source.rs`, `LogBudget` in `crates/knobas-wasm-host/src/limits.rs`.

## Interface `permissions`, imported, since 1.8.0

In `wit/credentials.wit`. Which of the permissions the manifest asks for the reader granted ([release.md](../release.md#permissions), ADR-0065).

### `held: func() -> list<string>`

The ids the adapter holds, `credential` or `passwords`, in no set order. The answer is the same for every call and every source of the adapter, until the reader changes a choice and the sources are rebuilt. Ask before offering what a permission gates, so a denied one offers less. The host enforces a denial whatever the component does. The ids are strings, not an enum, so a later host's new id still links against a component built before it. The SDK wraps it as `knobas_adapter_sdk::permissions::{held, holds}`, with the ids as `CREDENTIAL` and `PASSWORDS`. A component built against 1.7.0 or earlier does not import it.

Source: `permissions::Host` in `crates/knobas-wasm-host/src/family/credentials.rs`, `crates/knobas-wasm-host/src/permission.rs`.

## Interface `credential`, imported, since 1.8.0

In `wit/credentials.wit`. What the reader set for the source's credential (#2663), and with the `credential` permission the credential itself (#2664). Every call of a source asks the same, its `descriptor` included; a call that runs for no source (the descriptor probes at load, the docs projection) has nothing set. The SDK wraps it as `knobas_adapter_sdk::credential::{facts, reveal}`. A component built against 1.7.0 or earlier does not import it.

### `facts: func() -> credential-facts`

`{method: option<string>, secret: bool, account: bool}`: the auth method as `auth_methods` spells it (`Pat`, `ApiToken`, `UserPassword`, `OAuth`), none when the source has none, and whether a secret and an account are set. It reveals no part of a secret, a username or a password, and needs no permission. Ask it in `descriptor` to declare a write only when the account it needs is set, and give the reason in [`undeclared_reasons`](descriptor.md#undeclared_reasons) when it is not.

### `reveal: func() -> result<credential-handed, string>`

`{secret: option<string>, account: option<account>}`, `account` being `{username, password}`, when the adapter holds the `credential` permission. Without it, the error `this adapter does not hold the "credential" permission, so the host hands it no credential; ...`, which the component can show: never an empty credential in its place. With the permission, the host leaves an `Authorization` the component set on a request for the source's own address in place, and attaches nothing of its own to that request; a request without one gets the host's credential as before. The manifest's hosts still decide where any request may go, and the host still takes every spelling of the secret, and the account's password, out of what the source's address answers, the component's log lines and its errors. How a component signs in with it is [signing-in.md](../signing-in.md).

Source: `credential::Host` in `crates/knobas-wasm-host/src/family/credentials.rs`; `Held` and `attach` in `crates/knobas-wasm-host/src/net.rs`; `crates/knobas-wasm-host/tests/it/credentials.rs`.

## Interface `source`, exported, required

`knobas_source::Source`, one function per trait method that crosses, in the trait's order. Everything is on one resource:

```wit
resource adapter {
    constructor(instance: instance);
    descriptor: func() -> json;
    test-connection: func() -> result<connection-info, source-error>;
    sync: func(cursor: option<cursor>) -> result<cursor, source-error>;
    write: func(op: json) -> result<write-receipt, source-error>;
    reachable-transitions: func(entity: string) -> result<list<string>, source-error>;
    view: func(entity: string, section: option<string>) -> result<option<json>, source-error>;
    pipeline-settings: func(entity: string) -> result<option<json>, source-error>;
    older-runs: func(entity: string, before: string, count: u32) -> result<option<list<sync-item>>, source-error>;
    run-chain: func(run: string) -> result<option<list<run-chain-step>>, source-error>;
    run-log: func(entity: string, %from: option<u64>, count: u32) -> result<option<json>, source-error>;
    run-tests: func(entity: string) -> result<option<json>, source-error>;
    test-history: func(entity: string, test: string) -> result<option<json>, source-error>;
    run-artifacts: func(entity: string, path: string) -> result<option<json>, source-error>;
    artifact-preview: func(entity: string, path: string) -> result<option<json>, source-error>;
}
```

The host binds this interface statically, so a component must export every one of these functions. The ones that are optional reads answer `none` when the adapter has nothing to say; the Rust SDK gives them that default. Every `entity` parameter is an `EntityRef` in string form, in the instance's namespace.

| Function | In the Rust SDK's `Adapter` |
|---|---|
| `constructor` | `new`, which you write |
| `descriptor` | you write it |
| `test-connection` | you write it |
| `sync` | you write it |
| `write` | you write it |
| `reachable-transitions` | you write it |
| `view` | you write it; `Ok(None)` for every kind is a valid answer |
| `pipeline-settings` | defaults to `Ok(None)` |
| `older-runs` | defaults to `Ok(None)` |
| `run-chain` | defaults to `Ok(None)` |
| `run-log` | defaults to `Ok(None)` |
| `run-tests` | defaults to `Ok(None)` |
| `test-history` | defaults to `Ok(None)` |
| `run-artifacts` | defaults to `Ok(None)` |
| `artifact-preview` | defaults to `Ok(None)` |

### `constructor(instance: instance)`

Called at the start of every call on the resource. The resource lives for that one call.

### `descriptor: func() -> json`

The `SourceDescriptor` as JSON, described in [descriptor.md](descriptor.md).

The host calls it at load, twice, with no network: first with an instance whose `id` and `kind` are both `wasm-probe`, then with `id` and `kind` both set to the `adapter_kind` the first answer named. Both probes carry an empty `base-url` and `config` `{}`. The second answer is the adapter's template: the descriptor the install checks read, and the one whose `config_schema` the host resolves a source's allowed hosts over. The host calls it again each time it builds a source from a configured instance, with that instance and the source's network policy, and refuses the build with `protocol` when the answer's `id` is not the instance's id or its `adapter_kind` is not the instance's kind.

When the component exports no `refresh`, the host removes `Refresh` from the descriptor's capabilities whatever the JSON says. A descriptor that does not decode refuses the load with `the component's descriptor is refused: ...`.

Since 1.7.0 the host reads two optional keys of the descriptor that it dropped before:

- `web_sign_in`, where the source's own website shows its sign-in form, so a web sign-in saved in Settings is typed into it by itself, and `uses_credential` fills that form with the source's own username and password;
- `web_links`, where the website shows one item of a kind, and its front page.

Their shapes and rules are under [`web_sign_in`](descriptor.md#web_sign_in) and [`web_links`](descriptor.md#web_links) in descriptor.md. The host checks the template's keys at load and refuses one that breaks a rule with `the component's descriptor is refused: web_sign_in: <why>` or `... web_links: <why>`. From a component built against 1.6.0 or earlier the host drops both keys from every descriptor it reads, whatever the JSON says, before any check: such a source's site offers *Fill sign-in* alone and opens at its base URL.

Since 1.8.0 the host reads two more constants of the descriptor, so knobas never starts the component to ask for them:

- the `page` kind's `editor_name` under `payload_paths`, where a page's record names its last editor, which the Docs search reads instead of drawing the page ([descriptor.md](descriptor.md#the-pages-editor-name));
- `search_aliases`, the short names `in:` takes for the adapter's sources ([descriptor.md](descriptor.md#search_aliases)).

Install refuses a malformed one; the host does not check them at load. From a component built against 1.7.0 or earlier it drops both from every descriptor it reads: its Docs search draws each hit to name the editor, and `in:` takes no alias of it.

At load the host also holds the `edit_ticket` write to the `tickets` export: a template that declares the write from a component without the export is refused with `the component cannot be linked: it declares the "edit_ticket" write and exports no knobas:adapter/tickets, which a ticket's fields are read through`. See [`tickets`](#interface-tickets-exported-optional-since-160).

### `test-connection: func() -> result<connection-info, source-error>`

Reach the source with the configured credential and say what answered. Called when a source is added, when its secret is re-entered, and by the credential-health poll. Classify failures as `sync` does.

### `sync: func(cursor: option<cursor>) -> result<cursor, source-error>`

Push every item changed since `cursor` through `sink.item`, then return the new cursor. `none` is a full sync. A sync that emitted nothing returns the cursor it was given, unchanged. The deadline holds the whole sync; the time the engine takes over each item is a wait on the sink and does not count. What a full sync must emit and how cursors behave is in [sync.md](../sync.md).

### `write: func(op: json) -> result<write-receipt, source-error>`

Perform one write. `op` is a `WriteOp` as JSON, externally tagged, so the variant name is the object's one key:

```json
{"UpdatePage":{"entity":"tidewiki:4711","base_version":7,"body":"<h2>Tides</h2><p>Spring tides run high.</p>"}}
```

```json
{"Comment":{"entity":"tidewiki:4711","body":"Checked against the 2026 tables."}}
```

Before the call crosses, the host checks the op against the descriptor the source was built with. An op whose identifier is not in `write_ops`, or a source action whose id is not in `source_actions`, is refused with `protocol` and never reaches the component: `source "<id>" does not declare the write "<identifier>", so it was not sent`. Every variant and its fields are in [descriptor.md](descriptor.md#write_ops); how to perform them is in [writes.md](../writes.md).

### `reachable-transitions: func(entity: string) -> result<list<string>, source-error>`

The statuses the entity's workflow offers from where it stands now, in the source's own spelling. Read when a detail opens; nothing stores it. It has no default on purpose: an adapter without a workflow refuses it with `protocol`, naming itself. The contract battery holds a source that does not declare `transition` to that refusal, and the ticket-system role requires the read.

### `view: func(entity: string, section: option<string>) -> result<option<json>, source-error>`

The source view of one of the adapter's entities, as a `view::SourceView`: sections of typed blocks from the fixed vocabulary in `crates/knobas-source/src/view.rs`. Read live when a detail opens. `section: none` asks for the whole view, where a deferred section comes with its id, title and count and no blocks. `section: some(id)` asks for that one section, answered as a view holding exactly it; an id the kind's view does not have is refused with `protocol`. `none` means the adapter draws no view for this kind, and the detail draws the generic payload projection. A failed read must be an error, never `none`.

### `pipeline-settings: func(entity: string) -> result<option<json>, source-error>`

A pipeline's settings, as a `pipeline::PipelineSettings`: the repositories it builds, its triggers and its parameters, scrubbed of credentials. `none` means the adapter keeps no pipelines. CI role, optional read `pipeline_settings`.

### `older-runs: func(entity: string, before: string, count: u32) -> result<option<list<sync-item>>, source-error>`

Runs of the pipeline `entity` older than the run `before`, newest first, at most `count`, capped at `pipeline::OLDER_RUNS_MAX`, 100. Each run is the sync item the sync would emit for it; nothing is stored. `before` is not itself in the answer, and an empty list is the start of the history. Asked when the reader scrolls past the window the sync keeps. CI role, optional read `older_runs`.

### `run-chain: func(run: string) -> result<option<list<run-chain-step>>, source-error>`

The chain the run is in: one step per step of its pipeline's chain, in order, each with its run on the run's branch. Empty for a run in no chain. CI role, optional read `run_chain`.

### `run-log: func(entity: string, %from: option<u64>, count: u32) -> result<option<json>, source-error>`

A range of the run's log and its steps, as a `run::RunLog`: `count` lines, capped at `run::LOG_LINES_MAX`, 20,000, from line `from`, counted from 1, or the last `count` lines when `from` is `none`. Stream the log and keep only the range. CI role, required read `run_log`.

### `run-tests: func(entity: string) -> result<option<json>, source-error>`

The run's tests, failed first, as a `run::RunTests`. CI role, optional read `run_tests`.

### `test-history: func(entity: string, test: string) -> result<option<json>, source-error>`

How the test `test`, a `run::RunTest` id, came out in the last 10 runs of the run's pipeline, newest first, as a list of `run::TestOutcome`. CI role, optional read `test_history`.

### `run-artifacts: func(entity: string, path: string) -> result<option<json>, source-error>`

The entries of one folder of the run's artifacts, `""` for the root, as a list of `run::ArtifactEntry`. CI role, optional read `run_artifacts`.

### `artifact-preview: func(entity: string, path: string) -> result<option<json>, source-error>`

The head of one artifact file, for *Preview*, as a `run::ArtifactPreview`. CI role, optional read `artifact_preview`.

Source: `WasmSource` and `descriptor` in `crates/knobas-wasm-host/src/source.rs`; `from_bytes`, `build` and `describe` in `crates/knobas-wasm-host/src/lib.rs`; `Source` and `SourceDescriptor::declares` in `crates/knobas-source/src/lib.rs`; `crates/knobas-source/src/pipeline.rs`; `crates/knobas-source/src/run.rs`; `Adapter` in `crates/knobas-adapter-sdk/src/lib.rs`.

## Interface `downloads`, exported, optional, since 1.1.0

```wit
download: func(instance: instance, entity: string, target: json) -> result<bool, source-error>;
```

`Source::download`: stream `target` of run `entity` into `download-sink`, reading from the source and writing nothing to it. `target` is a `run::DownloadTarget`, tagged on `kind`:

```json
{"kind":"log"}
{"kind":"file","path":"reports/junit.xml"}
{"kind":"folder","path":"reports"}
{"kind":"all"}
```

`false` means the adapter keeps no runs. A free function, not a method of `adapter`: it takes the instance as its first parameter. A component that does not export it is never called, and its source answers `false`. CI role, optional read `download`.

**An attachment** (since 1.8.0, #2673) is one more target, *Save* on a ticket's or a password entry's attachment (`Source::download_attachment`):

```json
{"kind":"attachment","url":"attachments/BERTH-1/berth-manual.pdf","name":"berth-manual.pdf"}
```

`entity` is the ticket or the entry, `url` its attachment's address as for [`attachment-bytes`](#attachment-bytes), refused the same way before any call, and `name` the name the mirror lists it under, which you pass to `download-sink.start`. `false` is "this adapter reads no attachments". For a source that fills the passwords role it is a secret call, as the read is. The host sends this target only to a component built against 1.8.0 or later, so one built earlier keeps its run downloads and saves no attachment. The Rust SDK routes it to `Adapter::download_attachment`, whose default answers `false`, and every other target to `Adapter::download`.

Source: `WasmSource::download` in `crates/knobas-wasm-host/src/source.rs`, `DownloadTarget` in `crates/knobas-source/src/run.rs`.

## Interface `query`, exported, optional, since 1.2.0

```wit
translate-query: func(instance: instance, saved-view: json) -> result<option<json>, source-error>;
```

`Source::translate_query`: a saved view's query read into knobas' search grammar, for *Make an editable copy*. `saved-view` is the payload this adapter emitted for a kind that declares the `saved_view` frame. The answer is a `query::Translation`:

```json
{"conditions":[{"key":"under","negated":true,"values":["PAY-12"]}],"kept":1,"left_out":[{"clause":"fixVersion is EMPTY","reason":"knobas does not sync fix versions"}]}
```

`key` is one of `project`, `status`, `issuetype`, `priority`, `assignee`, `under`, `label`, `sprint`, `has`, `updated`, `assigned`. `none` means the adapter does not translate this view's query, and the view still shows without an editable copy. The trait documents it as pure: it reads nothing from the source. A component that does not export it translates nothing. Ticket-system role, optional read `translate_query`.

Source: `WasmSource::translate_query` in `crates/knobas-wasm-host/src/source.rs`, `crates/knobas-source/src/query.rs`.

## Interface `refresh`, exported, optional, since 1.4.0

```wit
variant refresh-answer {
    item(sync-item),
    gone,
    not-offered,
}
refresh: func(instance: instance, entity: string) -> result<refresh-answer, source-error>;
```

`Source::refresh`: read one item by id. `entity` is an `EntityRef` string in the instance's namespace. knobas calls it after a write lands, on the item the write's receipt names or else the write's target, before it runs the source for what the write changed elsewhere. It also calls it when the reader presses *Refresh* on an item's detail. Neither overlaps a run of the same source. A run asks it too, once your `sync` has returned: for the items a refresh brought into the mirror and no run has handed yet, at most eight a run and none after the first that fails (#3183); a backfill asks for none, and neither does the read from the top that follows [a position you refused](#position-refused-funcwhy-string), whether knobas calls your `sync-anew` for them or, where you export none, your `sync` (#3205), nor a first run over items a removed source left ([sync.md](../sync.md#deletions), #3232). There `gone` retires the item and every other answer changes nothing.

- `item` is the item as the source holds it now, in the shape `sync` hands to `sink.item`: same entity, kind, title and declared paths. The host converts it as a sync item, rebuilding a page's search text, and writes it through the run's own item write.
- `gone` means the source no longer has the item; the engine tombstones it.
- `not-offered` means the adapter does not read this item's kind by id; knobas runs the source instead.

A failed read is an error with `sync`'s fault classification, never `gone`. An adapter that answers anything but `not-offered` for some kind declares `Capability::Refresh`. A component that does not export `refresh` is never called: its source answers `not-offered` for every id, its descriptor loses `Refresh`, and its item details offer *Sync now*. See [descriptor.md](descriptor.md#capabilities) for the per-kind flag.

Where knobas holds the item live, it asks [`payload-refresh.refresh-with-payload`](#interface-payload-refresh-exported-optional-since-1100) instead, when the component exports it.

Source: `WasmSource::refresh` and `descriptor` in `crates/knobas-wasm-host/src/source.rs`, `Source::refresh` and `RefreshAnswer` in `crates/knobas-source/src/lib.rs`, [ADR-0031](../../adr/0031-refresh-is-an-optional-read-of-one-item-serialized-behind-the-run.md).

## Interface `payload-refresh`, exported, optional, since 1.10.0

```wit
// wit/payloads.wit
use refresh.{refresh-answer};
refresh-with-payload: func(instance: instance, entity: string, payload: json) -> result<refresh-answer, source-error>;
```

`Source::refresh_with_payload`: `refresh` of an item knobas holds live, handed `payload`, the item's payload as your last sync or refresh handed it over, as JSON. knobas asks this in place of `refresh` whenever it holds such a payload, under the same lock, and asks `refresh` for an id it holds no live item of: one it never held, one it tombstoned, one that expired.

It is for a source that drops an item knobas is to keep. An integration server's housekeeping removes an ended process after some hours, and the mirror is then the only place the process can still be read. `refresh` cannot answer it: it is handed the id alone, and the source answers nothing for it. Here the adapter answers `item`, rebuilt from `payload` with its state changed to say the source dropped it, and the item stays in every view. Only the payload is handed: build the title, body text and web address from it as `sync` builds them. Answering `gone` takes it out of every view, as for `refresh`. Declare that state in the kind's `state` paths with the tone it draws in, `muted` for an item that can no longer be acted on, and a keep time for it if the kind expires ([descriptor.md](descriptor.md)): then the reader's keep time is what removes it.

An item the source still has is answered as `refresh` answers it. The contract battery's clause 13 asks this of every live item it asks `refresh` of, handed the payload the sync emitted, and holds the answer to the sync; it cannot see an item the source dropped. A run that meets the dropped item should hand it the same way, from what its cursor keeps: a run is not handed the mirror's payloads.

A component that does not export it, any built against 1.9.0 or earlier, is asked `refresh` and never sees the payload. The Rust SDK's `Adapter::refresh_with_payload` defaults to `refresh`.

Source: `family::payloads` and `WasmSource::refresh_with_payload` in `crates/knobas-wasm-host/src/`, `Source::refresh_with_payload` in `crates/knobas-source/src/lib.rs`, `refresh_locked` in `crates/knobas-sync/src/refresh.rs`, [ADR-0031](../../adr/0031-refresh-is-an-optional-read-of-one-item-serialized-behind-the-run.md) (amended 2026-12-04), #2778.

## Interface `payload-views`, exported, optional, since 1.11.0

```wit
// wit/payloads.wit
view-with-payload: func(instance: instance, entity: string, section: option<string>, payload: json) -> result<option<json>, source-error>;
view-with-standing-and-payload: func(instance: instance, entity: string, section: option<string>, payload: json) -> result<json, source-error>;
page-view-with-payload: func(instance: instance, address: json, payload: json) -> result<option<json>, source-error>;
```

The views handed the payload knobas holds live for an item, as `payload-refresh` is the refresh handed it: `Source::view_with_payload`, `Source::view_with_standing_and_payload` and `Source::page_view_with_payload`. Each is `source.view`, `views.view-with-standing` or `page-views.page-view` with one more argument, `payload`, the item's payload as your last sync or refresh handed it over, as JSON, and each answers as that call does. knobas asks one in place of its counterpart whenever it holds the item live, and the counterpart for an id it holds nothing live of: one it never held, one it tombstoned, one that expired.

- An entity view is asked with the payload of the entity it is of. knobas' kept reads, a read now and a read behind alike, ask `view-with-standing-and-payload`.
- A page address shows an item where its path is the one the item's kind opens at, the descriptor's `opens_at` on that kind with the item's key in place of `{key}` ([descriptor.md](descriptor.md)). Such an address is asked `page-view-with-payload` with that item's payload. An address that shows no item is asked `page-view`.

They are for a source that drops an item knobas is to keep, as an integration server's housekeeping removes an ended process. A view handed the id alone can only say the source no longer has the item. Handed the payload, it draws what the payload holds, and says the source no longer has it. An item the source still has is drawn as the counterpart draws it: the contract battery's clause 34 asks all three of every live item the sync emitted, and of the address clause 31 opens for it, and holds each answer to its counterpart's sections and standing. It cannot see an item the source dropped. The source's own read still lands over a view drawn from the mirror (`mirrors.mirror-view`), as before.

A component that does not export them, any built against 1.10.0 or earlier, is asked the counterparts and never sees the payload. The Rust SDK answers both entity views from one method, `Adapter::view_with_payload`, which answers with a standing as `view_with_standing` does and defaults to it, and the page's from `Adapter::page_view_with_payload`, which defaults to `page_view`.

Source: `family::payloads` and `WasmSource::view_with_payload`, `view_with_standing_and_payload` and `page_view_with_payload` in `crates/knobas-wasm-host/src/`, the same methods of `Source` in `crates/knobas-source/src/lib.rs`, `LiveSources::read_view` in `crates/knobas-app/src/sources/live.rs`, `page_draw::shown` in `crates/knobas-app/src/sources/page_draw.rs`, #2808.

## Interface `payload-items`, exported, optional, since 1.16.0

```wit
// wit/payloads.wit
page-view-with-items: func(instance: instance, address: json, payload: json, children: list<json>) -> result<option<json>, source-error>;
```

`Source::page_view_with_items`: `payload-views.page-view-with-payload` of `address`, handed beside the shown item's `payload` its `children`: the live items knobas holds under that item, of the kinds its kind's `opens_at` names in `with` ([descriptor.md](descriptor.md#where-a-kinds-items-open)). Each child is a `PageRecord`'s JSON, `{"id", "kind", "payload"}`, as `page-draws.page-draw` is handed records, newest first, at most 16 (`page::SHOWN_CHILDREN`). The answer is a `SourceView`'s JSON, or none for no page, and is held to the rules `page-view`'s is.

- knobas asks it in place of `page-view-with-payload` for an address that shows an item live whose kind names any kind in `with`, or from 1.20.0 any item in `beside`. Where the mirror holds no such child, `children` is empty. An address whose kind names none is asked `page-view-with-payload` as before.
- From 1.20.0, `children` ends with the items the kind's `opens_at.beside` names: each the live item whose key the shown item's payload builds, where the mirror holds one (#3066, [pages.md](../pages.md#an-item-beside-it-by-a-key)). Tell them apart by `kind`.
- A child is an item whose kind's first `parent` declaration names the shown item's kind, with `names` the shown item answers to at the same paths and `key` its key. knobas finds it by those names, as `under:` does, and keeps only one whose key is the shown item's, before the bound.
- The draw of the same address is handed the shown item's record and the same children first, whatever the cap of 1,000 and whether their kinds are among the page's `draws`, then the newest records of the page's kinds, each once ([pages.md](../pages.md#items-handed-beside-an-address)). The read and the draw are handed the same picture.

Draw from `children` what the mirror holds and your server can no longer change, such as a process's kept trace once it ended: the address then opens with no read of the server, and draws while the server is down. A component that does not export it, any built against 1.15.0 or earlier, is asked `page-view-with-payload` and never sees the children, and has `with` dropped from its descriptor. The Rust SDK's `Adapter::page_view_with_items` defaults to `page_view_with_payload`.

Source: `family::payloads` and `WasmSource::page_view_with_items` in `crates/knobas-wasm-host/src/`, `Source::page_view_with_items` in `crates/knobas-source/src/lib.rs`, `page_draw::shown`, `page_draw::children` and `page_draw::draw` in `crates/knobas-app/src/sources/page_draw.rs`, #2937.

## Interface `backfill`, exported, optional, since 1.12.0

```wit
// wit/payloads.wit
sync-anew: func(instance: instance, discarded: cursor) -> result<cursor, source-error>;
```

A backfill's walk from the top, handed `discarded`, the cursor your last run returned, which the backfill does not resume from: `Source::sync_anew`. A backfill is a full sync a reader starts by hand ([sync.md](../sync.md#a-backfill-and-the-cursor-it-discards)). When knobas has a cursor stored for the source, it asks `sync-anew` in place of `source.sync` with no cursor; with none stored, it asks `source.sync`. From 1.22.0 it asks it of one run that is no backfill too, where a removal is held back and `sync` said [`position-refused`](#position-refused-funcwhy-string); that run sweeps, so an item of a `full_sync_exhaustive` kind that you do not hand is taken for gone, also one the cursor you return still names, and goes once the reader accepts it. It is a run like `sync`: the same `sink`, the same deadline, the same fault classification, and the cursor it returns is stored.

Hand what the walk from the top lists, as `sync` with no cursor does. It is for a cursor that follows items, as an integration server's holds every process that has not ended. A backfill sweeps nothing, so an item that cursor followed and the walk no longer lists (the process ended, or the server let it go) would stay in the mirror as your last run left it, for good. Hand each such item as it stands now, from what `discarded` keeps of it where the source dropped it, as a run from that cursor would have. A `discarded` you cannot read is no reason to fail: a backfill is also how a reader gets past a cursor `sync` refuses, so walk without it. Where a run from `discarded` would have walked a kind whole, as after a change of the scope your cursor records, return a cursor a run would walk it whole from too, or what left the scope stays in the mirror (#3142). Where a run from `discarded` would have found a record gone by comparing it with the source, return a cursor the next run still finds it from (#3144, [sync.md](../sync.md#a-backfill-and-the-cursor-it-discards)). Hand an item gone only where a run from `discarded` would do so at once, and keep the rest in the cursor you return. The contract battery's clause 40 hands it the cursor of the full sync it just ran, on a source nothing changed, and holds that it hands every item that sync handed, none tombstoned, and that a run from the cursor it returns hands nothing.

A component that does not export it, any built against 1.11.0 or earlier, is asked `source.sync` with no cursor and never sees the cursor it discards. The Rust SDK's `Adapter::sync_anew` defaults to `sync(None, sink)`, and an SDK built against 1.11.0 or earlier has no such method to override.

Source: `family::payloads` and `WasmSource::sync_anew` in `crates/knobas-wasm-host/src/`, `Source::sync_anew` in `crates/knobas-source/src/lib.rs`, `run_backfill` in `crates/knobas-sync/src/lib.rs`, #2821.

## Interface `docs`, exported, optional, since 1.5.0

The docs projection and the docs writes. All three are free functions with no instance, called with no HTTP capability under a deadline of at most 5 s. A component that exports `docs` must export all three; one that exports the interface without one of them is refused at load with `the component cannot be linked: knobas:adapter/docs exports no <function>`. Install refuses a descriptor that claims the `wiki` role from a component without `docs`. A component built against 1.4.0 or earlier draws no page. The guide is [docs-sources.md](../docs-sources.md).

### `project: func(kind: string, payload: json) -> option<json>`

One mirrored record drawn as a docs page. `payload` is the record's payload as this adapter emitted it, of entity kind `kind`. The answer is a `docs::DocContent`, the docs block vocabulary in its serde form. `none` is a kind the adapter draws no page for, or a payload it cannot read.

The host calls it when a page is opened, and at sync and refresh for every live `page` item, to build the item's search text with the shared `docs::search_text` function. The `body-text` the adapter sent for a `page` is then ignored; a page the projection does not draw is found by its title alone. The space in the search text is the page's declared `project_key`.

Before the answer is drawn, the host clears what knobas fills at read time: an include's `entity_id`, `blocks` and `unfilled`, a page link's `entity_id`, a ticket reference's `entity_id`, `title` and `status`, and a mention's `me`. A URL embed whose `url` is not an absolute `http` or `https` URL with a host becomes a placeholder. A call that traps, passes a limit or answers what does not decode is logged and returns no content, and the page draws as the source's failure.

A `DocContent` fragment. `labels`, `blocks` and `comments` are required keys; the other fields may be left out:

```json
{
  "version": 7,
  "editor_name": "Hal Master",
  "labels": ["harbour"],
  "blocks": [
    {"type": "heading", "level": 2, "text": [{"type": "text", "text": "Tides"}]},
    {"type": "paragraph", "text": [
      {"type": "text", "text": "Spring tides run "},
      {"type": "text", "text": "high", "strong": true},
      {"type": "text", "text": "."}
    ]},
    {"type": "panel", "kind": "warning", "title": null, "blocks": [
      {"type": "paragraph", "text": [{"type": "text", "text": "Buoy 3 is unlit."}]}
    ]}
  ],
  "comments": [],
  "sections": [{"number": 1, "text": "Spring tides run high.", "refusal": null}]
}
```

The WIT comments name the filled fields in WIT spelling, `entity-id`. In the JSON they are snake case, `entity_id`, as everywhere in `DocContent`.

### `edit-section: func(kind: string, payload: json, number: u32, text: string) -> result<section-edit, edit-refused>`

```wit
enum section-refusal { table, code, %macro, formatting }
variant edit-refused { section(section-refusal), missing }
record section-edit { body: string, base-version: s64 }
```

Section `number` of the record, numbered from 1 for the first top-level heading as the projection's `sections` number them, its body replaced with `text`, the editor's plain text in the spelling of the section's `text`, and everything else kept byte for byte. The answer is the record's whole new body in the source's markup and the version it was made against. The host queues it as an `update_page` write, which `adapter.write` then performs; this function makes markup and sends nothing. `section(...)` refuses a section knobas does not edit, for the reason the projection gave it. `missing` is a record with no such section, no body or no version. A failure is logged and the edit is not made.

### `body-from-text: func(text: string) -> string`

A new page's body in the source's markup from the editor's plain text: `## ` starts a section, `- ` a list item, a blank line a paragraph. The host queues it as a `create_page` write. The Rust SDK's default is `html_from_text`, plain HTML with the text escaped.

Source: `project`, `settle`, `edit_section`, `body_from_text` and `WasmSource::indexed` in `crates/knobas-wasm-host/src/source.rs`; `check_docs` in `crates/knobas-wasm-host/src/manifest.rs`; `crates/knobas-source/src/docs.rs`; `Adapter::project` and its neighbours in `crates/knobas-adapter-sdk/src/lib.rs`; [ADR-0040](../../adr/0040-a-docs-source-projects-at-read-time-through-a-shared-reader.md).

## Interface `tickets`, exported, optional, since 1.6.0

```wit
ticket-fields: func(instance: instance, entity: string) -> result<option<json>, source-error>;
field-options: func(instance: instance, entity: string, field: string, typed: string) -> result<option<json>, source-error>;
```

`Source::ticket_fields` and `Source::field_options`: what a person may change on one ticket besides its status, and the choices of one field. Both are free functions that take the instance, like `downloads`, and run under the adapter's deadline and memory cap with the HTTP its manifest grants, since they read the source. The change itself is one write, `edit_ticket`, which `adapter.write` performs like every op; its fields are in [descriptor.md](descriptor.md#write_ops). The status is not one of the fields: it moves through `transition`.

The export and the write are two signals for one fact ([ADR-0054](../../adr/0054-a-ticket-is-edited-by-one-write-and-its-source-says-what-it-lets-a-person-change.md)):

- A component that declares `edit_ticket` must export `tickets`, or the load is refused, as [`descriptor`](#descriptor-func---json) says. The `ticket-system` claim must then read `ticket_fields`, and a claim that reads it without the write is refused too ([descriptor.md](descriptor.md#why-a-claim-is-refused)).
- A component that exports `tickets` without declaring the write loads, and the host never calls it. The Rust SDK's `export!` exports the interface for every component built against 1.6.0 or later, a wiki's included, and the SDK's default `ticket_fields` and `field_options` answer `None`.
- A component built against 1.5.0 or earlier exports no `tickets`: its source answers `None` to both reads and offers no edits. It cannot declare `edit_ticket` either, by the first rule.

The host does not check these two functions' types at load, as it does for `downloads`, `refresh` and `docs`. A function with the wrong type fails when it is called, with `the external adapter "<kind>" failed: <why>`.

### `ticket-fields`

The fields of the ticket `entity` a person may change, in the order the source shows them, each with the value the source holds now, as a `ticket::TicketFields`. `none` is an entity this adapter offers no edits on. knobas reads it when a ticket's page opens and when a surface is about to offer an edit, and never stores it.

```json
{"fields": [
  {"id": "title", "label": "Summary", "kind": {"type": "text"}, "value": "Buoy 3 is unlit", "required": true},
  {"id": "assignee", "label": "Assignee", "kind": {"type": "search", "scope": "people", "person": true}, "value": "hal", "shown": "Hal Master"},
  {"id": "priority", "label": "Priority", "kind": {"type": "choice", "options": [{"value": "2", "label": "High"}, {"value": "3", "label": "Medium"}]}, "value": "3", "shown": "Medium"},
  {"id": "labels", "label": "Labels", "kind": {"type": "labels", "scope": null, "create": true}, "value": ["harbour"]},
  {"id": "due", "label": "Due date", "kind": {"type": "date"}, "value": null, "readonly": "Not on this ticket's edit screen."}
]}
```

`kind` is tagged on `type`: `text`, `choice` with all its `options`, `search` with a `scope` read through `field-options` and `person` for accounts, `labels` with an optional `scope` and `create`, `date` as `YYYY-MM-DD`, `number` and `flag`. `title`, `assignee`, `priority` and `labels` are knobas' own ids, the four `edit_ticket` names: `title` is `text`, `assignee` is `search` with `person` or `choice`, `priority` is `choice` or `search`, `labels` is `labels`. Any other id is the adapter's own, and its value comes back to the adapter untouched in `edit_ticket`'s `fields`. `value` is `null` or the form its kind takes. `readonly` says in words a person can act on why the field cannot be changed now. The host drops each field that breaks these rules, logs why, and draws the rest. The battery, clause 15, holds every answer to them.

### `field-options`

The choices of `field` on `entity` that match `typed`, the first of them when `typed` is empty, as a `ticket::FieldOptions`. `none` is a field with no list. Asked for a `search` field, and for a `labels` field with a `scope`, as the person types.

```json
{"options": [{"value": "hal", "label": "Hal Master", "hint": "hal"}], "complete": false}
```

`complete: false` says the source has more than it sent, and a longer `typed` asks again.

Source: `check_tickets`, `optional_export` and `WasmAdapter::edits_tickets` in `crates/knobas-wasm-host/src/lib.rs`; `optional_read`, `ticket_fields` and `field_options` in `crates/knobas-wasm-host/src/source.rs`; `crates/knobas-source/src/ticket.rs`; `ticket_fields` in `crates/knobas-app/src/sources/crud.rs`; `Adapter::ticket_fields` in `crates/knobas-adapter-sdk/src/lib.rs`; `crates/knobas-wasm-host/tests/it/tickets.rs`; ADR-0054.

## Interface `refusals`, exported, optional, since 1.8.0

```wit
refused-writes: func(instance: instance, asks: json) -> result<json, source-error>;
```

`Source::refused_writes`: the writes among `asks` this instance's login cannot make, each with its reason, and what the answer stands at, which a built-in says through `Source::refusal_standing` before the read. A surface that draws a write from `write_ops` asks after drawing it, and draws a refused one disabled with the reason: a Docs page's *Edit section…* and comment box, a ticket's edits, a run's *Run*. A free function that takes the instance, like `tickets`, under the adapter's deadline and memory cap with the HTTP its manifest grants.

```json
{"answer": [{"entity": "wiki:page-rules", "op": "update_page", "reason": "Only the harbour master may edit Berthing rules."}], "standing": "moving"}
```

`asks` is a list of `{"entity", "op", "field"?}`: `op` is a `write_ops` identifier, and `field`, where present, asks whether the write may carry that field of its payload set. Answer only about asks you were given and ops you declare. An ask you leave out is no verdict, and the write is drawn as before. A reason is words a person can act on.

**Finding out.** The function may send requests of any method to the hosts the manifest grants, but never a write that could change anything. Read what the login may do where the source has such a read. Where it has none, send a write the source refuses before it changes anything, as knobas' Gitea adapter sends its creates with an empty body: refused for the right, or for the body, and nothing made.

**The standing.** `standing` says whether knobas may keep the answer, for every ask in the call. knobas keeps it beside each ask's answer, so the next ask is answered from memory before anything is called:

| `standing` | What knobas does with the answer |
|---|---|
| `"live"`, or left out | asks again every time |
| `"moving"` | answers the next ask from memory, and asks again behind it once the kept answer is a minute old; the fresh answer, and its standing, are the next ask's |
| `"fixed"` | keeps it for the session and never asks again |

A rebuilt source keeps nothing, and a write the source refuses drops its source's kept answers. Where you say the answer may be kept, a failed read must be an error, never an answer that refuses nothing, or knobas would keep a write allowed that it could not ask about. knobas draws the writes of a failed ask disabled, saying it could not ask.

**A component that leaves it out.** A component built against 1.7.0 or earlier, or one that does not export `refusals`, refuses nothing, and every write it declares is drawn enabled. The Rust SDK's `export!` exports the interface for every component built against 1.8.0, and the SDK's default `Adapter::refused_writes` refuses nothing and says no standing, so it is called every time a surface asks.

**Why a write is not declared** is no call. `Source::undeclared_reason`, which words the write queue's refusal of an op the instance does not declare, answers from the descriptor's [`undeclared_reasons`](descriptor.md#undeclared_reasons): a constant, so the host reads it from the descriptor it already holds and starts no instance (ADR-0065 *How a pure answer crosses*). The surfaces that draw the write disabled read the same key.

The host does not check the function's type at load. A function with the wrong type fails when it is called, with `the external adapter "<kind>" failed: <why>`.

Source: `crates/knobas-wasm-host/wit/refusals.wit`; `refused_writes` and `undeclared_reason` (from the descriptor) in `crates/knobas-wasm-host/src/family/refusals.rs`; `crates/knobas-source/src/grants.rs` and `WithStanding` in `crates/knobas-source/src/view.rs`; `LiveSources::refused` in `crates/knobas-app/src/sources/live.rs`; `Adapter::refused_writes` in `crates/knobas-adapter-sdk/src/lib.rs`; `crates/knobas-wasm-host/tests/it/refusals.rs`; [ADR-0065](../../adr/0065-an-external-adapter-does-what-a-built-in-can-under-permissions-the-reader-grants.md) *How a pure answer crosses*; [ADR-0032](../../adr/0032-the-app-keeps-live-reads-in-memory-keyed-by-what-they-stand-at.md).

## Interface `bytes`, exported, optional, since 1.8.0

```wit
file-bytes: func(instance: instance, entity: string, path: string, commit: option<string>, cap: u64) -> result<json, source-error>;
artifact-bytes: func(instance: instance, entity: string, path: string, cap: u64) -> result<json, source-error>;
attachment-bytes: func(instance: instance, entity: string, url: string, cap: u64) -> result<json, source-error>;
```

### `file-bytes`

`Source::file_bytes`: the bytes of the file at `path` in `entity`'s tree, written into `byte-sink`, at most `cap` of them, and what the read stands at, which a built-in says through `Source::bytes_standing` before the read. A repository page draws a README's images and a PDF with it. `commit` is a file block's `commit`, handed back; `None` reads at the entity's own reference. A free function that takes the instance, under the adapter's deadline and memory cap with the HTTP its manifest grants.

```json
{"answer": "read", "standing": "fixed"}
```

`answer` is `"read"`: what you wrote into the sink is the whole file. `{"too_large": {"size": 73400320}}` is a file longer than `cap`, its size as the source says it, with nothing written: say it from a length the source sends before you read the body. `null` is "this adapter reads no file bytes". A path that is no file there is `protocol` with status 404, which knobas shows as no file on that side.

**The standing.** Say `"fixed"` only for a read at a full commit sha: knobas keeps the bytes for the session and reads them once. A read at a branch is `"moving"` or left out, and knobas reads it again every time: only a fixed read is kept.

knobas reads a file at a commit its local clone of the repository holds from the clone, and calls the function only where the clone cannot answer.

**A component that leaves it out.** A component built against 1.7.0 or earlier, or one that does not export `bytes`, reads no file bytes: knobas shows no image or PDF from its repositories. The Rust SDK's `export!` exports the interface for every component built against 1.8.0, and the SDK's default `Adapter::file_bytes` answers `null` with no standing.

### `artifact-bytes`

`Source::artifact_bytes` (#2673): the bytes of one artifact file of run `entity`, at `path` as `adapter.run-artifacts` listed it, written into `byte-sink`, at most `cap` of them (knobas asks 5 MiB). The file viewer draws an image or a PDF artifact with it. The answer is `file-bytes`' shape. knobas reads a run's artifacts live and keeps none, so a `standing` is ignored. A path that is no artifact file is `protocol`. CI role, optional read `artifact_bytes`: claim it when the function answers.

### `attachment-bytes`

`Source::attachment_bytes` (#2673): the bytes of one attachment of `entity`, written into `byte-sink`, at most `cap` of them (5 MiB). The ticket page previews a screenshot with it, and the Secrets page a password entry's file. `url` is the attachment's address as the component emitted it into the mirror: a ticket kind's declared attachment `content` ([descriptor.md](descriptor.md#payload_paths)), a password entry's `AttachmentMeta.id`. The answer is `file-bytes`' shape. knobas keeps an attachment once read, since its address names one file, so a `standing` is ignored.

**Which addresses reach the component.** An `http(s)` address on a host the manifest does not declare, an address of any other scheme, and one with an account in it are refused by the host before the call, as `protocol` with no status: `<kind> adapter: the attachment address <url> is not on a host the adapter's manifest declares, so knobas does not ask for it`. An address with no scheme (`attachments/BERTH-1/crane-4.png`, `gate-manual`) is an id the component resolves against its own instance, and reaches it, unless it names a host of its own: one that starts with two slashes, either way round (`//elsewhere.example/x`), is refused as well. Whatever reaches it, its requests still go only where the manifest allows.

**A password entry's attachment** is a protected value ([ADR-0056](../../adr/0056-passwords-are-a-role-and-a-secret-never-rests.md)). For a source that fills the passwords role under its permission, every attachment read and save is a secret call, as [`read-secret`](#interface-passwords-exported-optional-since-180) is: the host drops every log line the call writes, sends none of its requests twice, and makes no follow-up of it. Declare `attachments: true` in [`passwords`](descriptor.md#passwords) and the claim's read `entry_attachments` together, and list each entry's files in its record's `attachments`.

**Saving one** is the [`downloads`](#interface-downloads-exported-optional-since-110) target's attachment, not this function: the bytes stream to the file and are never held whole.

**A component that leaves them out.** A component built against 1.7.0 or earlier, one built against 1.8.0 that does not export the function, or one whose SDK defaults answer, reads no artifact or attachment (`null`): the file viewer says *No preview* for its artifacts, and the ticket page and the Secrets page preview none of its attachments. The SDK's defaults `Adapter::artifact_bytes` and `Adapter::attachment_bytes` answer `None`.

### All three

The host does not check the function's type at load. A function with the wrong type fails when it is called, with `the external adapter "<kind>" failed: <why>`.

Source: `crates/knobas-wasm-host/wit/byte-reads.wit`; `file_bytes`, `artifact_bytes`, `attachment_bytes`, `download_attachment` and `read_bytes` in `crates/knobas-wasm-host/src/family/byte_reads.rs`; `Policy::refuses_address` in `crates/knobas-wasm-host/src/net.rs`; `LiveSources::bytes_with_standing` in `crates/knobas-app/src/sources/live.rs`; `Adapter::file_bytes` in `crates/knobas-adapter-sdk/src/lib.rs`; `crates/knobas-wasm-host/tests/it/byte_reads.rs`; [ADR-0065](../../adr/0065-an-external-adapter-does-what-a-built-in-can-under-permissions-the-reader-grants.md) *How a pure answer crosses*; [ADR-0032](../../adr/0032-the-app-keeps-live-reads-in-memory-keyed-by-what-they-stand-at.md).

## Interface `loose-files`, exported, optional, since 1.13.0

```wit
// wit/byte-reads.wit
loose-bytes: func(instance: instance, at: json, key: string, payload: option<json>, cap: u64) -> result<json, source-error>;
```

`Source::loose_bytes`: the bytes of a [loose file](../../../CONTEXT.md#loose-file), a file in no repository that your view names in a `file_list` block, and since 1.14.0 in a `picture` block or as a value of a `timeline` entry's `changes` or of a `values_by_step` block ([ADR-0069](../../adr/0069-a-loose-file-is-named-in-a-view-and-read-on-a-press.md), spec #2838, #2842), written into `byte-sink`, at most `cap` of them: 50 MiB, the pipeline's input cap. `at` is a `LooseAt`'s JSON, the view that named it: `{"page": PageAddress}` for an address on your page, `{"item": "<source>:<key>"}` for an item's detail. `key` is the loose file's own `key`, handed back. `payload` is the payload knobas holds live of the item the loose file names, where it names one, so you can answer once your server no longer has the file; knobas never reads it itself. A free function that takes the instance, under the adapter's deadline and memory cap with the HTTP its manifest grants.

knobas asks it only when a person presses to open the file, or opens the tab that draws a picture (1.14.0), in the interactive lane, as one of the four reads of the source's page in flight; the watch never asks it. A view never carries a loose file's bytes, so the answer knobas holds for the page (`sync.held_read`) keeps the name, path and size and nothing of the content.

```json
{"answer": "read"}
```

`"read"`: what you wrote is the whole file, read from your server now. `{"kept": {"at": "2026-12-01T11:58:20Z"}}` (#2843): what you wrote is the whole file, taken from `payload` once your server no longer has it, and `at`, RFC 3339, is when that payload was written; knobas draws it beside the file, and refuses an `at` that is no instant as a `protocol` error. `{"too_large": {"size": N}}`: the file is longer than the cap or your server's own limit, its size where you know it (`null` where you don't), and nothing written; never answer part of a file. `"gone"` (#2843): your server no longer has the file and no payload you were handed holds it; nothing written. Where the view gave a `size` past the cap, knobas says the file is too large without asking you. A write past the cap is refused by the sink, and knobas answers the read as too large with how much you offered, whatever you then answer. `null`: you read no loose files, the trait's default; then name none. A failed read is an error. You may refuse a key no view of `at` named as a `protocol` error, where you can tell; once your server dropped the item you cannot, and answer `kept` or `"gone"`. The battery asks no such key. A component that does not export it, any built against 1.12.0 or earlier, reads no loose file. The Rust SDK's `Adapter::loose_bytes` takes a `ByteSink` and answers a `LooseAnswer`. The parity guard lists it as carried. Contract battery clause 43 holds the `file_list` block: each loose file's key and path not blank, no two keys alike in a view, a `follows` naming a loose file of the same view, its `pick` a key the page names, an `opens` setting only keys the page names, a `total` only past the files it sent, and the kind of the `item` a loose file names one of your `entity_kinds`.

Source: `crates/knobas-wasm-host/wit/byte-reads.wit`; `loose_bytes` and `ByteSlot::loose` in `crates/knobas-wasm-host/src/family/byte_reads.rs`; `Source::loose_bytes`, `LooseAt`, `LooseBytes`, `LooseFile` and `Block::FileList` in `crates/knobas-source/src/`; `loose_bytes`, `loose_piped` and `loose_piped_save` in `crates/knobas-app/src/commands/sources.rs`; `Adapter::loose_bytes` in `crates/knobas-adapter-sdk/src/lib.rs`; `crates/knobas-wasm-host/tests/it/loose_files.rs`.

## Interface `views`, exported, optional, since 1.8.0

```wit
view-with-standing: func(instance: instance, entity: string, section: option<string>) -> result<json, source-error>;
```

`Source::view` and, said with its answer, `Source::view_standing`, which a built-in says before the read: the view of `entity` at `section`, as `adapter.view` answers it, and what it stands at. Where a component exports it, knobas' kept reads read a view here; `adapter.view` answers the same view without its standing. A free function that takes the instance, under the adapter's deadline and memory cap with the HTTP its manifest grants.

```json
{"answer": {"sections": [{"id": "files", "title": "Files", "count": null, "deferred": false, "blocks": []}]}, "standing": "moving"}
```

**The standing.** knobas keeps it beside the view, so the next ask is answered from memory before anything is called:

| `standing` | What knobas does with the view |
|---|---|
| `"live"`, or left out | reads it again every time |
| `"moving"` | answers the next ask from memory and reads it again behind; the fresh view, and its standing, are the next ask's, and a page showing it is told when it moved |
| `"fixed"` | keeps it for the session and never reads it again |

Say `"fixed"` only for a view that cannot change: a file at a full commit sha, with nothing on it that a credential narrows or that moves. A page's view knobas holds between sessions keeps the standing it was read with: a fixed one is drawn as it is, and any other is drawn as of when it was read and read again behind.

**A component that leaves it out.** A component built against 1.7.0 or earlier, or one that does not export `views`, answers its view through `adapter.view` with no standing, and every view is read every time. The Rust SDK's `export!` exports the interface for every component built against 1.8.0, and the SDK's default `Adapter::view_with_standing` is `Adapter::view`'s answer with no standing.

The host does not check the function's type at load. A function with the wrong type fails when it is called, with `the external adapter "<kind>" failed: <why>`.

### `view-at-tip: func(instance: instance, entity: string, section: option<string>, payload: json, tip: string) -> result<json, source-error>`

Since 1.8.0 (#2678). `Source::view_at_tip`: `section` of `entity`'s view read at `tip`, the commit the mirror holds at the head of the branch the section reads, without the reads that learn the tip; answer a `SourceView`, or `null` for a section this source does not read so. `payload` is the entity's mirror record. A page opened on a folder or a file of a branch's tree that the store does not draw is drawn from this answer, as of the sync that last saw the head, and `adapter.view` is read behind it (ADR-0042). It reads at the tip the mirror holds now, so after a run sees the branch move, the next such ask is at the new tip. A section knobas holds a read of is drawn from that read first, unless the read is older than the sync that saw the head the mirror holds now: then this answers it, and the held read stands only where this answers `null` (ADR-0042 as amended 2026-11-29, #2695). A tip that is no commit of the repository is `protocol` with status 404. A function that takes the instance, under the adapter's deadline and memory cap with the HTTP its manifest grants.

**The branch** is the one [`tree-views.tree-ask`](#interface-tree-views-exported-optional-since-180) names for a section that names no commit: knobas' `Source::tip_branch` is that branch, so one export answers both, and there is no separate function to export. A component without `tree-ask` reads no view at a tip.

**A component that leaves it out.** A component built against 1.7.0 or earlier, or one that does not export the function, reads no view at a tip: such a page waits on `adapter.view`. The SDK's default `Adapter::view_at_tip` answers `null`.

Source: `crates/knobas-wasm-host/wit/code-reads.wit`; `view_with_standing`, `view_at_tip` and `tip_branch` in `crates/knobas-wasm-host/src/family/code_reads.rs`; `mirror_tip` and `at_mirror_tip` in `crates/knobas-app/src/sources/stored_tree.rs`; `crates/knobas-wasm-host/tests/it/tips.rs`; `LiveSources::view` and `LiveSources::shown` in `crates/knobas-app/src/sources/live.rs`; `Adapter::view_with_standing` in `crates/knobas-adapter-sdk/src/lib.rs`; `crates/knobas-wasm-host/tests/it/views.rs`; [ADR-0065](../../adr/0065-an-external-adapter-does-what-a-built-in-can-under-permissions-the-reader-grants.md) *How a pure answer crosses*; [ADR-0032](../../adr/0032-the-app-keeps-live-reads-in-memory-keyed-by-what-they-stand-at.md).

## Interface `trees`, exported, optional, since 1.8.0

```wit
read-tree: func(instance: instance, repository: string, commit: string, cap: u64) -> result<json, source-error>;
```

`Source::read_tree`: the levels of the tree at `commit` of `repository` (an entity id of the descriptor's [`tree_shape`](descriptor.md#tree_shape)`.repository` kind) that knobas does not hold, asking `held-trees`. The sync's tree pass calls it after a run for each branch whose head moved since its tree was stored, default branches first, on the background lane, so a person's reads go first. A free function that takes the instance, under the adapter's deadline and memory cap with the HTTP its manifest grants.

```json
{"read": {"root": "4be1...", "levels": [{"sha": "4be1...", "entries": [{"name": "README.md", "mode": 33188, "size": 312, "sha": "9c0f..."}, {"name": "docs", "mode": 16384, "size": 0, "sha": "77aa..."}]}]}}
```

`root` is the commit's root tree sha. `levels` is every level under it that `held` does not know, the root's own first if it is not held, each with its entries in git's order: `mode` as git keeps it (`0o040000` a folder, whose level is stored by its `sha`; `0o160000` a submodule; `0o120000` a link; any other a file), `size` a file's bytes, `0` otherwise. With the held ones, the levels are the whole tree. `{"too_large": {"entries": N}}` is a tree of more than `cap` entries in all, each folder counted, read no further: knobas records the branch as too large and its tree pages read from the source, as for a built-in. `null` is "this adapter reads no tree". A commit the repository does not have is `protocol` with status 404: the pass skips that branch.

**The limits a built-in's read has.** The host counts the requests the read sends, and that count is what the pass charges against its cap of 300 a run, whatever the answer says. A request past 300 in one read is refused with `connection-limit-reached` before it leaves, and the read then fails as `protocol` with status 429, naming the cap: the pass stops for this run, as it does when a forge answers 429, and the next run starts again. The pass's time budget, a minute a run, drops a read still running at its end, and the instance with it; the branches left are read by the next run.

**A component that leaves it out.** A component built against 1.7.0 or earlier, or one that does not export `trees` or declares no `tree_shape`, stores no tree: each tree page waits on the source's view. The Rust SDK's `export!` exports the interface for every component built against 1.8.0, and the SDK's default `Adapter::read_tree` answers `null`.

The host does not check the function's type at load. A function with the wrong type fails when it is called, with `the external adapter "<kind>" failed: <why>`.

Source: `crates/knobas-wasm-host/wit/code-reads.wit`; `read_tree` in `crates/knobas-wasm-host/src/family/code_reads.rs`; `Counted` in `crates/knobas-wasm-host/src/net.rs`; `crates/knobas-source/src/tree.rs`; `crates/knobas-sync/src/stored_trees.rs`; `Adapter::read_tree` in `crates/knobas-adapter-sdk/src/lib.rs`; `crates/knobas-wasm-host/tests/it/trees.rs`; `crates/knobas-app/tests/it/external_code_host.rs`.

### `read-blob: func(instance: instance, repository: string, commit: string, path: string, cap: u64) -> result<json, source-error>`

Since 1.8.0 (#2680). `Source::read_blob`: the bytes of the file at `path` of `repository`'s tree at `commit`, a full sha, written into [`byte-sink`](#interface-byte-sink-imported-since-180) as you read them, at most `cap` of them. knobas stores a default branch's README with it after the tree pass stores the branch's tree (one request a repository, inside the pass's cap of 300), and reads a repository's files for *Everything* with it where `read-archive` answers no archive. The answer is a byte read's:

```json
{"answer": "read"}
```

`"read"`: what you wrote is the whole file. `{"too_large": {"size": N}}` is a file longer than `cap`, with nothing written, and so is one the sink refused past the cap: knobas stores nothing for it. `null` reads none. A path that is no file there is `protocol` with status 404. A function that takes the instance, under the adapter's deadline and memory cap with the HTTP its manifest grants.

### `read-archive: func(instance: instance, repository: string, commit: string, cap: u64) -> result<json, source-error>`

Since 1.8.0 (#2680). `Source::read_archive`: `repository`'s tree at `commit` as one archive, streamed into [`byte-sink`](#interface-byte-sink-imported-since-180) as you read it. knobas' files pass asks for it when a repository has more than three files it wants and the archive is no larger than reading them one by one would be. Send the archive the source makes of a commit: a tar, gzipped or not, each entry under one top folder, as a forge's `.tar.gz` names them. A component gets no disk and at most its memory cap, so write each chunk as it arrives and never hold the archive. The host keeps it in an anonymous temporary file of its own, up to `cap` (1 GiB), unpacks it once the function has returned, drops each entry's top folder, and hands the files pass every regular file it wants, each path once, skipping one larger than 512 KiB unread. Nothing of the archive is written out as files: an entry's path is only matched against the tree's paths. An archive that unpacks past 4 GiB fails the read. One request is the point; the host counts the requests the read sent and answers that count.

`{"answer": "read"}`: the archive is all written. `{"answer": null}` is "this source has no archive": the pass reads the files one at a time through `read-blob`. An archive past the cap, one that unpacks past 4 GiB, one the function answers `too_large`, and bytes that are no tar fail the read as `protocol`, and the pass reads the files one at a time as well.

**A component that leaves them out.** A component built against 1.7.0 or earlier, or one that does not export the functions, stores no file and has no archive: knobas stores no README of its repositories and reads none of their files for *Everything*. The Rust SDK's `export!` exports both for every component built against 1.8.0; the SDK's default `Adapter::read_blob` reads none and its default `Adapter::read_archive` has no archive, both `null`. A component that answers no archive but reads blobs is read file by file.

Source: `crates/knobas-wasm-host/wit/code-reads.wit`; `read_blob`, `read_archive` and `unpack` in `crates/knobas-wasm-host/src/family/code_reads/archive.rs`; `ByteSlot::spooled` in `crates/knobas-wasm-host/src/family/byte_reads.rs`; `crates/knobas-sync/src/code_files.rs` and `store_readmes` in `crates/knobas-sync/src/stored_trees.rs`; `Adapter::read_blob` and `Adapter::read_archive` in `crates/knobas-adapter-sdk/src/lib.rs`; `crates/knobas-wasm-host/tests/it/archives.rs`; `crates/knobas-app/tests/it/external_code_host.rs`; [ADR-0065](../../adr/0065-an-external-adapter-does-what-a-built-in-can-under-permissions-the-reader-grants.md) *No disk, no other channel*.

## Interface `tree-views`, exported, optional, since 1.8.0

```wit
tree-ask: func(instance: instance, entity: string, section: option<string>, payload: json) -> option<json>;
tree-view: func(instance: instance, entity: string, section: option<string>, payload: json, tree: json) -> option<json>;
```

`Source::tree_ask` and `Source::tree_view`: how a page draws a tree section from the tree the sync stored (`trees.read-tree`), without a request. knobas asks `tree-ask` what `section` of `entity`'s view draws from the store, `payload` being the entity's mirror record, and gets the branch's entity id, the commit the section names (`null` for one read at the branch's head) and the place: a folder by its path (`""` the top), `"every"` file (*Go to file*), or a file by its path, drawn only where its bytes are stored too.

```json
{"branch": "quay:harbour/quay-ops@refs/heads/main", "commit": null, "place": {"dir": "docs"}}
```

knobas reads the levels the place needs, only where the branch's stored tree stands at that commit (or, naming none, at the head the mirror holds), and hands them to `tree-view`, which draws the section as `adapter.view` draws it at the same commit: the same entries, ids, trail and page, so the source's answer read behind it lands on the same view. A section at the branch's head is drawn as of the sync that last saw the head and read again behind (ADR-0042). Answer none where the levels do not hold the place.

**No network, a short deadline.** Both are pure, as the docs projection is: each runs in a fresh instance whose store allows no host, so a request is refused before a socket opens; within the adapter's deadline held to five seconds of wall time, and its memory cap; with no kept memory and no follow-ups. A failure, a trap, or an answer that does not decode is logged, answers none, and the page waits on the source's view as before. A call costs what a docs projection does, a fresh instance per call: on an M2 Pro in the release profile, 0.08 ms warm (p95 0.12) for the ask and 0.09 ms (p95 0.13) for drawing `main`'s top, 0.18 and 0.22 ms on the first call after a load (`tests/it/guest_cost.rs`). *Go to file* over a stored tree of 100,000 entries answered in 0.10 s in the release profile and 0.8 s in a debug build, inside the five seconds.

**A component that leaves it out.** A component built against 1.7.0 or earlier, or one that does not export `tree-views`, draws nothing from the store: each tree page waits on its view. The Rust SDK's `export!` exports the interface for every component built against 1.8.0, and the SDK's default `Adapter::tree_ask` and `Adapter::tree_view` answer none.

The host does not check the functions' types at load. A function with the wrong type answers none when it is called, and the failure is logged.

Source: `crates/knobas-wasm-host/wit/code-reads.wit`; `tree_ask`, `tree_view` and `pure` in `crates/knobas-wasm-host/src/family/code_reads.rs`; `crates/knobas-app/src/sources/stored_tree.rs`; `LiveSources::shown` in `crates/knobas-app/src/sources/live.rs`; `Adapter::tree_ask` and `Adapter::tree_view` in `crates/knobas-adapter-sdk/src/lib.rs`; `crates/knobas-wasm-host/tests/it/tree_views.rs`; `crates/knobas-app/tests/it/external_code_host.rs`; [ADR-0065](../../adr/0065-an-external-adapter-does-what-a-built-in-can-under-permissions-the-reader-grants.md) *How a pure answer crosses*.

## Interface `mirrors`, exported, optional, since 1.8.0

```wit
mirror-view: func(instance: instance, entity: string, section: option<string>, payload: json) -> option<json>;
mirror-listing: func(instance: instance, entity: string, section: option<string>, payload: json, under: list<json>) -> option<json>;
```

`Source::mirror_view` and `Source::mirror_listing`: a page drawn from what the mirror holds before the source answers (ADR-0042). The first time a page is opened, and knobas holds no read of it, knobas asks `mirror-view` with the entity's record as the sync wrote it. Where that draws nothing and the descriptor's [`mirror_listings`](descriptor.md#mirror_listings) names a held kind for the section, it asks `mirror-listing` with the entity's record and the records of that kind the mirror holds under the entity (those whose declared `parent` names it), in no order. The page shows the answer at once, said to be from the last sync, and the source's read lands over it. Nothing drawn (`none`) is the page waiting for the source, as before.

Draw only what the records hold. A section they cannot fill says so in a muted line and offers no action. Draw a listing with the rows the source's read draws, in its order, so where nothing moved since the sync the source's answer lands on the same view. knobas tells a listing by its section alone, because an entity id does not say its kind: answer `none` for an entity whose kind lists no such section.

```json
{"sections": [{"id": "overview", "title": "Overview", "count": null, "deferred": false, "blocks": [{"type": "facts", "facts": [{"label": "From", "value": "crane-telemetry", "tone": null}]}]}], "actions": []}
```

**Pure calls.** Both are drawing calls, made as a `docs` call is: on a fresh instance in a store whose policy allows no host, so a request the component sends is refused before a socket opens; under the adapter's deadline held to at most 5 s, wall time, and its memory cap. They get no kept memory, and the notes they leave are dropped. A call that fails (a trap, the deadline, the cap, an answer that is not a view) is logged and draws nothing. A free function that takes the instance, so it can name the entity ids of the rows it draws.

**A component that leaves them out.** A component built against 1.7.0 or earlier, or one that does not export `mirrors`, draws nothing from the mirror: every page it never answered waits for the source, and the host answers `mirror_listing_kind` with none whatever the descriptor says. The Rust SDK's `export!` exports the interface for every component built against 1.8.0, and the SDK's defaults, `Adapter::mirror_view` and `Adapter::mirror_listing`, draw nothing.

Source: `crates/knobas-wasm-host/wit/code-reads.wit`; `crates/knobas-wasm-host/src/family/code_reads/mirror.rs`; `LiveSources::shown` and `records_under` in `crates/knobas-app/src/sources/live.rs`; `Adapter::mirror_view` and `Adapter::mirror_listing` in `crates/knobas-adapter-sdk/src/lib.rs`; `crates/knobas-wasm-host/tests/it/mirrors.rs`; `crates/knobas-app/tests/it/external_mirror_first.rs`; [ADR-0065](../../adr/0065-an-external-adapter-does-what-a-built-in-can-under-permissions-the-reader-grants.md) *How a pure answer crosses*.

## Interface `walks`, exported, optional, since 1.8.0

```wit
record walked { items: list<sync-item>, cursor: option<string> }
variant under-answer { walked(walked), not-offered }
refresh-under: func(instance: instance, entity: string, cursor: option<string>) -> result<under-answer, source-error>;
```

`Source::refresh_under` (ADR-0047): `entity` and what stands under it, walked from `cursor`, the position the source's last run left. After a write lands, knobas reads the item it touched back (ADR-0064). Where `refresh.refresh` answers `not-offered` for it, knobas asks this, inside the source's run lock, as it does a built-in: a repository's branches and pull requests, a build configuration's newest builds, a page and the pages under it. `walked` holds the items a run would have emitted for this one parent, each in the shape `sync` hands to `sink.item` (the asked item's tombstone among them when the source no longer has it), and the whole position with this parent's part moved, or none to leave it. knobas writes them and the position in one transaction, so the page shows what the write moved before the next run. `not-offered` is a kind this adapter does not walk, or a `cursor` that holds no position (none, before the first run): knobas then runs the source.

From the position a run just left on a source nothing changed since, the walk emits nothing and leaves the position: contract battery clause 13 holds it. A kind walked here counts as refreshed, so the descriptor declares `Capability::Refresh` and the kind's `refreshes`. A read and nothing else: a failed read is an error with `sync`'s fault classification. A free function that takes the instance, under the adapter's deadline and memory cap with the HTTP its manifest grants and the source's kept memory.

**A component that leaves it out.** A component built against 1.7.0 or earlier, or one that does not export `walks`, walks nothing: every parent is `not-offered`, and after a landed write whose item `refresh` does not read, knobas runs the source. The Rust SDK's `export!` exports the interface for every component built against 1.8.0, and the SDK's default `Adapter::refresh_under` answers `NotOffered`.

The host does not check the function's type at load. A function with the wrong type fails when it is called, with `the external adapter "<kind>" failed: <why>`.

Source: `crates/knobas-wasm-host/wit/code-reads.wit`; `crates/knobas-wasm-host/src/family/code_reads/walks.rs`; `refresh_locked` in `crates/knobas-sync/src/refresh.rs`; `Adapter::refresh_under` in `crates/knobas-adapter-sdk/src/lib.rs`; `crates/knobas-wasm-host/tests/it/refresh_under.rs`; `crates/knobas-app/tests/it/external_docs.rs`; [ADR-0047](../../adr/0047-a-refresh-under-a-parent-walks-it-as-a-run-and-moves-its-position.md).

## Interface `passwords`, exported, optional, since 1.8.0

```wit
read-secret: func(instance: instance, ask: json) -> result<json, source-error>;
passwords-write: func(instance: instance, write: json) -> result<json, source-error>;
```

`Source::read_secret`: one protected value of a password entry, read live ([ADR-0056](../../adr/0056-passwords-are-a-role-and-a-secret-never-rests.md)). The `passwords` role's one required read. A free function that takes the instance, under the adapter's deadline and memory cap with the HTTP its manifest grants.

```json
{"entity": "vault:pw-gate", "which": {"kind": "password"}, "comment": null, "folder": "vault:pw-office"}
```

`which` is `{"kind": "password"}`, `{"kind": "field", "name": "PIN"}` for a custom field the record holds no value for, or `{"kind": "earlier", "id": "h1"}` for an earlier password the history named. `comment` is the usage comment the reader gave, where the source asked for one. `folder` is the entry's folder as the mirror holds it. The answer is a `SecretAnswer`, externally tagged:

```json
{"Value": "Tide-Gauge-7"}
```

or `{"CommentRequired": {"scope": ["Harbour", "Harbour office"]}}`, `{"ApprovalRequired": {"approver": "ana"}}`, `{"Refused": {"reason": "Access denied."}}` in the source's words, or `"NotOffered"` for an entity that is no entry.

**Who it is called for.** The host calls it only for a source whose descriptor claims the `passwords` role, from an adapter the reader granted the `passwords` permission. Install refuses a component that claims the role, or carries `passwords`, from a manifest that does not ask for that permission (see [descriptor.md](descriptor.md#passwords)). A source of an adapter that does not hold it fills nothing of the role: the host takes the claim and `passwords` out of its descriptor, drops its `password_entry` and `password_folder` items at the sync, and answers `NotOffered` without a call.

**One read, once.** Send at most one request for the value, and never send it again: on a password manager each read is a line in its audit log. The host sends none of the call's requests a second time, not even a read the server hung up on, which it sends once more for every other call. A sign-in request before the read is yours to make, and the session it hands you may go in the kept memory for the next read.

**What the host keeps of it.** While the call runs, the host drops every line the component writes to `log`, and writes only how many it dropped. It clears the answer's text once decoded. An answer that does not decode fails the read, naming the adapter, with every string the answer held redacted from the decoder's words. The app then keeps the value as it keeps a built-in's: for at most 30 seconds, written nowhere, copied to the clipboard on the Rust side.

**What you keep of it.** The call keeps its [kept memory](#interface-memory-imported-since-180), so a sign-in's session can live there between reads, and the host drops any follow-up note it leaves. Never put the value itself in the kept memory, nor a code key or a new password from `passwords-write`: knobas holds a protected value for at most 30 seconds and writes it to no cache, and the store would hold it for as long as the source runs.

### `passwords-write`

`Source::passwords_write`: a direct write to the password manager, sent once when the reader presses *Save* and answered before the dialog closes. It is never queued: a `passwords::Write` is no `WriteOp`, so the write queue cannot hold it. `write` is tagged on `write`:

```json
{"write": "set_password", "entity": "vault:pw-gate", "password": "Spring-Tide-9", "comment": null, "listed_in": "vault:pw-office"}
```

The other kinds are `create_entry`, `edit_entry` (only the fields that changed; `null` clears one, a field left out is unchanged; `otp_key` sets a code key) and `request_access`. The password and the code key are the reader's, in the clear. The answer is a `Written`, both fields optional:

```json
{"item": {"entity": "vault:pw-gate", "kind": "password_entry", "title": "Harbour office gate", "body_text": "harbourmaster", "author": null, "updated_at": null, "payload": {"username": "harbourmaster", "address": null, "folder": "vault:pw-office", "notes": null, "fields": [], "otp": null, "expires": null, "changed_by": null, "can_read": true, "can_modify": true}, "web_url": null, "deleted": false}, "otp_key": null}
```

`item` is the entry as a sync would emit it, which the app writes into the mirror under the source's run lock with no run after it (a sync it stopped to go first is started again). `otp_key` is a code key the write set, which the app keeps in the keychain at once.

The host calls it only for a write the descriptor's `passwords.writes` lists, from a source that fills the role under its permission. Any other is refused by name, with `source "<id>" does not perform the password write <Kind>, so nothing was sent`, and the component is not called. As for `read-secret`, the host drops the call's log lines, sends none of its requests twice, and redacts a malformed answer; it clears its own copy of the write once the call returns, and takes the new password and code key out of the error the component answers, which may quote a server that quoted them. Send the write once. A write that went out and got no answer is `unconfirmed`, so the app keeps nothing and says so; one the server refused is `protocol` with its status.

**A component that leaves it out.** A component built against 1.7.0 or earlier, or one that does not export `passwords`, answers `NotOffered` for every ask and refuses every write by name, so it cannot fill the role. The Rust SDK's `export!` exports the interface for every component built against 1.8.0; the SDK's default `Adapter::read_secret` answers `NotOffered`, and its default `Adapter::passwords_write` refuses every write by name.

Source: `crates/knobas-wasm-host/wit/passwords.wit`; `read_secret`, `passwords_write`, `fills_role`, `withhold` and `passes` in `crates/knobas-wasm-host/src/family/passwords.rs`; `HostState::quiet` in `crates/knobas-wasm-host/src/lib.rs`; `SecretAsk`, `SecretAnswer`, `Write` and `Written` in `crates/knobas-source/src/passwords.rs`; `Adapter::read_secret` and `Adapter::passwords_write` in `crates/knobas-adapter-sdk/src/lib.rs`; `crates/knobas-wasm-host/tests/it/passwords.rs`; [ADR-0065](../../adr/0065-an-external-adapter-does-what-a-built-in-can-under-permissions-the-reader-grants.md) *The two permissions*.

## What the interface does not carry

Nothing an external adapter needs. Every `Source` method and every `Sink` method has a route: a method that reads the network has a WIT function, and one that reads nothing crosses as a descriptor constant, as a standing carried by its answer, or as a guest call with no network ([ADR-0065](../../adr/0065-an-external-adapter-does-what-a-built-in-can-under-permissions-the-reader-grants.md), *How a pure answer crosses*). The parity guard, `crates/knobas-wasm-host/tests/it/parity.rs`, lists every trait method as carried, open or excepted, and fails when a new method stands in none of the lists. Since 1.8.0 its open lists are empty, and nothing is excepted. A new trait method crosses in the same change, or an ADR says why not and the guard lists it as excepted under that ADR.

The gaps outside the trait, which the guard cannot count (the reader's rate, connection handling, several requests at once, a credential spelled another way, the kept memory, follow-up calls, the passwords role, the fixed payload reads the shell made in a built-in's shape, and the rest), are closed too: [#2445's checklist](https://github.com/BFoerschner/knobas/issues/2445#issuecomment-7242604614) ticks each with the ticket that closed it.

Source: `Source` and `Sink` in `crates/knobas-source/src/lib.rs`; the `Source` impl in `crates/knobas-wasm-host/src/source.rs`; `SOURCE` and `SINK` in `crates/knobas-wasm-host/tests/it/parity.rs`.

## Version history

| Version | Added | Issue |
|---|---|---|
| 1.0.0 | `types`, `sink.item`, `log`, `source` with the `adapter` resource and all 15 of its functions | #1198 |
| 1.1.0 | the `download-sink` import and the `downloads` export | #1205 |
| 1.2.0 | the `query` export, `translate-query` | #1208 |
| 1.3.0 | `sink.walked` | #1380 |
| 1.4.0 | the `refresh` export | #2101 |
| 1.5.0 | the `docs` export: `project`, then `edit-section` and `body-from-text` | #2442, #2443 |
| 1.6.0 | the `tickets` export: `ticket-fields` and `field-options` | ADR-0054 |
| 1.7.0 | no new function: the host reads the descriptor's `web_sign_in` and `web_links` | ADR-0050 |
| 1.8.0 | one WIT file per family (refusals, sink notes, byte reads, code reads, passwords, credentials, memory, follow-up calls), spec #2638. **Imports**: `byte-sink`, `held-trees`, `permissions` (`held`), `credential` (`facts`, `reveal`), `memory` (`get`, `set`, `remove`), `follow-up-notes` (`leave`), `sink.otp-key`, `sink.walked-whole` and `sink.left-out`. **Exports**, each looked up as optional: `refusals.refused-writes`; `bytes.file-bytes`, `bytes.artifact-bytes` and `bytes.attachment-bytes`; the `downloads` target's attachment; `views.view-with-standing` and `views.view-at-tip`; `trees.read-tree`, `trees.read-blob` and `trees.read-archive`; `tree-views.tree-ask` and `tree-views.tree-view`; `mirrors.mirror-view` and `mirrors.mirror-listing`; `walks.refresh-under`; `passwords.read-secret` and `passwords.passwords-write`; `follow-up.follow-up`. **Descriptor keys** the host drops from an older component: `credential_spelling`, `undeclared_reasons`, `mirror_listings`, `tree_shape`, `tree_sections`, `editor_name` on the `page` kind, `search_aliases`, `held_shape`, and among a kind's `payload_paths` its `comments`, its `mentions`, its parents' `key`, its `links`, its `address`, its `status_text`, its `config_projects`, and its `view_kind`, `view_id`, `view_query`, `view_columns` and `view_keys` (`declared_paths::trim`). **Manifest keys** refused below 1.8.0: `permissions`, `limits.kept_kib`. This row is the one list of what 1.8.0 adds; the other pages link here | #2648, #2652, #2653, #2654, #2659, #2662, #2663, #2664, #2665, #2666, #2668, #2669, #2672, #2673, #2674, #2675, #2676, #2677, #2678, #2679, #2680, #2681, #2682, #2683, #2684, #2685, #2686, #2709, ADR-0065 |
| 1.9.0 | the `pages` family's WIT file, `wit/pages.wit`, spec #2719: its `pages-imports` and `pages-exports` worlds. **Exports**, each looked up as optional: `page-views.page-view`, `page-views.page-rail`, `page-views.page-older`, `page-views.page-rows`, `page-draws.page-draw` and `page-draws.rail-draw`. **Descriptor keys** the host drops from an older component: a custom role's claim's `page`, with its `name`, `state_keys`, `pace` and `draws` ([descriptor.md](descriptor.md#a-custom-roles-page)), and among a kind's `payload_paths` its `expiry`, its `opens_at` and its `nav_counts` (`family::pages::trim`). **Blocks** a view may hold, which cross as `json`: `page_head`, `table`, `filters`, `note`, `columns`, `stack` and `side_panel` ([pages.md](../pages.md#the-blocks)); a view's tables name themselves apart by `id`, which `page-older` and `page-rows` take (#2773). This row is the one list of what 1.9.0 adds | #2721, #2725, #2726, #2729, #2731, #2732, #2734, #2735, #2738, #2739, #2740, #2741, #2742, #2747, #2748, #2749, #2751, #2766, #2773 |
| 1.10.0 | the `payloads` family's WIT file, `wit/payloads.wit`: its `payloads-imports` world, empty, and its `payloads-exports` world. **Exports**, looked up as optional: `payload-refresh.refresh-with-payload`, a refresh handed the payload the mirror holds. No descriptor key. This row is the one list of what 1.10.0 adds | #2778 |
| 1.11.0 | no new WIT file. **Exports**, looked up as optional: `payload-views.view-with-payload`, `payload-views.view-with-standing-and-payload` and `payload-views.page-view-with-payload` in `wit/payloads.wit`, the views handed the payload the mirror holds (#2808). The rest of what it adds crosses inside a view's JSON, so a component that emits it is kept off a knobas that cannot draw it: a view action's `bulk` (#2799), a table row's action the rows the reader picks take together; a view action's `items` (#2801), the entity ids an action off a table row acts on, pressed as a bulk of them. **Blocks**: `steps`, the steps bar, each step `{"name", "tone", "tip", "state"}`, where `state` is the view state a press goes to and each of its keys one the page names (#2792); `problem`, Builds' problem block, `{"heading", "detail", "context", "actions"}`, its heading not blank (#2793); `timeline`, what a source records of one item, `{"entries", "total", "focus"}`, each entry `{"at", "tone", "heading", "label", "text", "chips"}` with `at` RFC 3339 to the millisecond, oldest first, at most 500 entries (`total` says how many past that), each chip `{"label", "path", "state"}` an address on the page (#2794), and `focus` the place of the entry the address leads to, which knobas marks and brings into view (#2810). This row is the one list of what 1.11.0 adds | spec #2784, #2792, #2793, #2794, #2799, #2801, #2808, #2810 |
| 1.12.0 | no new WIT file; it opened so each addition keeps a component that uses it off a v3.4.0-rc3 knobas, which hosts up to 1.11.0 (#2825). **Exports**, looked up as optional: `backfill.sync-anew` in `wit/payloads.wit`, a backfill handed the cursor it discards (#2821), and `rail-counts.rail-draw-with-counts` in `wit/pages.wit`, the rail drawn from the mirror handed its counts (#2826). Inside a view's JSON: a filters block's search may name the `field` its words are read against, a choice of one of a list bound to a key of the view state (`FilterSearch::field`, [pages.md](../pages.md#filters), #2824). This row is the one list of what 1.12.0 adds | #2825, #2821, #2824, #2826 |
| 1.13.0 | no new WIT file; it opened so each addition keeps a component that uses it off a v3.4.0-rc4 knobas, which hosts up to 1.12.0 (#2839). **Exports**, looked up as optional: `loose-files.loose-bytes` in `wit/byte-reads.wit`, the byte read of a loose file (#2842). Inside a view's JSON: the `file_list` block, `{"files", "pick"}`, each file `{"file": {"key", "path", "content_type", "size", "unchanging", "follows", "item"}, "line"}` in your order (`follows`, the key of the loose file it follows, #2848; `item`, `{"kind", "key"}`, the item it is, #2843), and `pick` the view-state key that holds the picked file's key ([pages.md](../pages.md#file-list), #2842); a file list's `opens`, the view state a short list's row opens, and its `total`, how many files the source holds where it cut the list at a limit (#2869), and a `problem` block's `links`, each `{"label", "path", "state"}` on the same page ([pages.md](../pages.md#problem), #2847), as a table row's `links` are (#2869). The byte read answers `read`, `kept` (with when), `too_large` or `gone` (#2843). This row is the one list of what 1.13.0 adds | #2839, #2842, #2843, #2847, #2848, #2869 |
| 1.14.0 | no new WIT file; it opened so each addition keeps a component that uses it off a v3.4.0-rc5 knobas, which hosts up to 1.13.0 (#2858). Inside a view's JSON: the `values_by_step` block ([pages.md](../pages.md#values-by-step), #2862); the `picture` block ([pages.md](../pages.md#picture), #2866), whose image is a loose file that `loose-files.loose-bytes` answers and whose marks may name their item's `shape`, `box` with a `radius`, `ellipse` or `diamond` (#2902); a `timeline` entry's `changes`, each `{"name", "before", "after", "local"}`, whose values are `{"type": "text", "text", "cut"}` or `{"type": "file", "file", "opens"}` ([pages.md](../pages.md#timeline), #2860); a `timeline`'s `start`, the place in the whole of its first entry, its `earlier`, `{"label", "state"}`, the way to the entries before, and its `later`, of the same shape, the way back to the newest, and the `window`, `{"first", "last", "total"}`, of a `steps` and a `file_list` block (#2861); and a step's `passes`, each `{"label", "tone", "tip", "state"}`, which make it a loop ([pages.md](../pages.md#steps), #2865). This row is the one list of what 1.14.0 adds | #2858, #2860, #2861, #2862, #2865, #2866, #2902 |
| 1.15.0 | no new WIT file; it opened so each addition of spec #2870 keeps a component that uses it off a v3.4.0-rc6 knobas, which hosts up to 1.14.0 (#2871). [`direct-actions`](#interface-direct-actions-exported-optional-since-1150) joins `pages.wit`, with the descriptor's `direct_actions` (#2874). Inside a view's JSON: the `form` block ([pages.md](../pages.md#form), #2872), its fields each `{"id", "label", "description", "hint", "read_only", "kind"}`, a kind `{"type": "text" \| "long_text" \| "number", "value"}`, `{"type": "choice", "value", "options"}`, `{"type": "on_off", "value": bool}` or `{"type": "secret", "set": bool}` (#2875: no value, only whether one is set), and its `save` and `test` each `{"id", "label", "disabled"}`, a source action. A form's `test` is a source action `direct_actions` declares as a check; a form with a `secret` field has its `save` declared there too, without `check`, and a *Save* while the reader typed a secret is sent through `direct-action` with a `secret` field, never queued (#2875). This row is the one list of what 1.15.0 adds | #2871, #2872, #2874, #2875 |
| 1.16.0 | no new WIT file; it opened so each addition keeps a component that uses it off a v3.4.0-rc7 knobas, which hosts up to 1.15.0 (#2937). **Exports**, looked up as optional: [`payload-items.page-view-with-items`](#interface-payload-items-exported-optional-since-1160) in `wit/payloads.wit`, a page view handed the shown item's children beside its payload. **Descriptor key** the host drops from an older component: a kind's `opens_at.with`, the kinds handed beside its items ([descriptor.md](descriptor.md#where-a-kinds-items-open)), which also puts those children first in the draw of the address. Inside a view's JSON (spec #2939): a `values_by_step` block's `view` (`step_by_step` or `changes`) and `pick`, the view-state key of the open step (#2942), its `keys` and `unset`, which *Step by step*'s panel names (#2944); a column's `number`, `kind`, `began` and `ended` (#2942), a loop's `loop` and nested `passes` (#2946), its `keeps` (#2947), and a step's `called` and `lines` (#2945); a write's `side` and `expression` (#2942) ([pages.md](../pages.md#values-by-step)); a table's `chip` and `span` cells (#2941, [pages.md](../pages.md#table)); a picture's `dialog` and a mark's `detail` (#2949, [pages.md](../pages.md#the-picture-as-a-dialog)); a pass left unnamed, which hands its `number` in place of its `label`, on a steps bar and in values by step (#2962). From spec #2879: a `direct_actions` entry's `only`, a form's `ask` and `after`, the address after (#2882, [pages.md](../pages.md#direct-only-the-ask-and-the-address-after)), and the `loose_file` form field with its bytes value in the direct action (#2883, [pages.md](../pages.md#a-loose-file-in-a-form)). The host drops each from a component built before 1.16.0. This row is the one list of what 1.16.0 adds | #2937, #2941, #2942, #2944, #2945, #2946, #2947, #2949, #2882, #2883, #2962 |
| 1.17.0 | no new WIT file; it opened so a queued form *Save*'s new key keeps off a component that reads every field of a source action as the form's, on a v3.4.0-rc9 knobas, which hosts up to 1.16.0 (#2935). **Inside a write's JSON**: a form's *Save* queued through the write queue carries each changed field's value as read under `"knobas:read"` in `source_action`'s `fields`, one JSON object of text by field id (`READ_FIELD`, read with `WriteOp::values_as_read`); refuse one whose changed field moved with `moved` ([pages.md](../pages.md#save-queued)). The host drops the key from a write to an older component. **Inside a view's JSON**: a `values_by_step` block's `earlier` and `later`, each `{"label", "state"}` as a `timeline`'s, the ways from its `window` to the entries before and back to the newest ([pages.md](../pages.md#a-long-item), #2959); and a column's or a pass's `runs`, each `{"first", "last"}`, its entries where they are not one run ([pages.md](../pages.md#values-by-step), #2964), merged after rc9 under 1.16.0 and moved here by #2959. The host drops both from a component built before 1.17.0. A steps bar's step may say its `loop`, a values by step block its `values`, a picture drawn as a dialog its `heading`, and a table's `instant` column its `grain` (`"second"`) ([pages.md](../pages.md#steps), #2976); the host drops each from an older component's view. A table may mark a column `"searched": true` and say its `total`, a filters block's search its `ask`, and a cell may be `pairs`, `{"type": "pairs", "pairs": [{"name", "value"}]}`, in a column of kind `pairs`: knobas narrows the table that names no `id` as the reader types, with no read, and its foot offers `ask` ([pages.md](../pages.md#a-list-narrowed-as-the-reader-types), #2974); the host drops `searched`, `total` and `ask` from an older component and empties its pairs cells. **Exports**, looked up as optional: [`page-branches.page-branch`](#interface-page-branches-exported-optional-since-1170) in `wit/pages.wit`, a call tree's branch read when the reader opens it, and inside a view's JSON the `call_tree` block, rows of `{"key", "chip", "line", "state", "quiet", "rows", "unsent", "here"}` ([pages.md](../pages.md#call-tree), #2982), which a component built before 1.17.0 cannot send. An item's way in ([pages.md](../pages.md#an-items-way-in), #2972): a `panel` block (`heading`, `sub`, `link`, `foot`, one `block`), a `lead` block (`text`) and a `links` block (`links`); a page head's `keys`, each `{"name", "value"}` as a `pairs` cell's; a table row's `state` and `tone`, a `length` cell (`ms`, `since`) and a `chips` cell (`chips`), and an `instant` column's `since`; and a values by step block's third `view`, `lives`. The host drops each from an older component's view, never repairing it: a panel stands as its block, a lead and a links block as an empty stack, a length and chips as an empty cell, and `lives` names no view. This row is the one list of what 1.17.0 adds | #2935, #2959, #2964, #2972, #2974, #2976, #2982 |
| 1.18.0 | no new WIT file; it opened so a form's proposed values keep off a v3.4.0-rc11 knobas, which hosts up to 1.17.0 (#3019). **Inside a view's JSON**: a `form` block's `proposal` (`{"from", "dismiss"?, "unchanged_secrets"?}`) and each editable value field's `proposed` (same type as its `value`: string for `text`, `long_text`, `number`, `choice`, bool for `on_off`; never on `secret` or `loose_file`) ([pages.md](../pages.md#proposed-values)). The host drops `proposal` and every field's `proposed` from a component built before 1.18.0. This row is the one list of what 1.18.0 adds | #3019 |
| 1.19.0 | no new WIT file; it opened so a call tree row's (#3039) and a table `state` cell's (#3041) `below` state keep off a v3.4.0-rc15 knobas, which hosts up to 1.18.0. **Inside a view's, row read's and branch read's JSON**: a `call_tree` row's and a table `state` cell's `below` (`{"word", "tone"}`, optional, never on a `line` row), saying the loudest state under the item apart from its own ([pages.md](../pages.md#table), [Call tree](../pages.md#call-tree)). The host drops `below` from a component built before 1.19.0 in views, row reads (`page-rows`) and branch reads (`page-branch`). This row is the one list of what 1.19.0 adds | #3039, #3041 |
| 1.20.0 | no new WIT file; it opened so a kind's `searchable` keeps off a v3.4.0-rc17 knobas, which hosts up to 1.19.0 (#3050). **Descriptor key** the host reads as `true` for an older component: an `entity_kinds` entry's `searchable` (boolean, default `true`), `false` for a kind whose items the launcher never offers ([descriptor.md](descriptor.md#entity_kinds)). **Exports**, looked up as optional: [`page-counts.page-draw-with-counts`](#interface-page-counts-exported-optional-since-1200) in `wit/pages.wit`, a list drawn from the mirror handed its counts (#3060). **Descriptor key** the host drops from an older component: a kind's `opens_at.beside`, the items handed beside its items by a key their payload builds, on a read in `page-view-with-items`' `children` and on a draw after the children (#3066, [descriptor.md](descriptor.md#where-a-kinds-items-open)). This row is the one list of what 1.20.0 adds. | #3050, #3060, #3066 |
| 1.21.0 | no new WIT file; it opened so each addition keeps a component that uses it off a v3.4.0-rc18 knobas, which hosts up to 1.20.0 (#2855). **Descriptor keys** the host drops from an older component: a kind's `leaves_with_parent`, whose items leave the mirror once their parent has ([descriptor.md](descriptor.md#a-kind-whose-items-leave-with-their-parent), #2855), a kind's `unread`, the tones its items can be read in ([descriptor.md](descriptor.md#items-that-can-be-read), #3020), and `compares_read`, the source actions whose *Save* you compare with the values it was read as ([descriptor.md](descriptor.md#compares_read), #2966). **Inside a rail's JSON**, which the host drops from an older component: a count's `unread`, the kind and tone it counts ([pages.md](../pages.md#a-count-the-reader-can-clear), #3020). **Inside a view's JSON**: the view's `zone`, the zone its instants are said in ([pages.md](../pages.md#the-zone-a-views-times-are-said-in), #3002), a table column's `align` (`"end"`) on a `text` or a `mono` column ([pages.md](../pages.md#table), #3014), and a `length` among a `call_tree` row's `quiet` values, in a branch read's rows too ([pages.md](../pages.md#call-tree), #3014); the host drops all three from an older component. This row is the one list of what 1.21.0 adds. | #2855, #2966, #3002, #3014, #3020 |
| 1.22.0 | no new WIT file; it opened so what it adds keeps a component that uses it off a v3.4.0-rc19 knobas, which hosts up to 1.21.0 (#3145). **Import**: [`sink.position-refused`](#position-refused-funcwhy-string), with which a sync says that it cannot go on from its cursor, and `backfill.sync-anew` is then also asked of a run that is no backfill, where a removal is held back. This row is the one list of what 1.22.0 adds. | #3145 |

A minor version only adds. The WIT is versioned rather than one of §10.8's frozen surfaces, but a change to it is announced the same way: in its PR's body, and in a paragraph of `docs/contract.md`'s ledger after §10.8. Each addition is an import an older component does not use, an export the host looks up as optional, a descriptor key the host drops from an older component, or a key of a write the host drops for an older component (1.17.0's `knobas:read`), which is how an older component keeps loading and keeps its old behaviour.

A released minor takes no further addition. Once a knobas release tag (`v*`, a pre-release included) carries a minor, the next addition of any of those four kinds opens the next minor, and so does one that crosses only inside JSON and changes no WIT file. A component built against the released minor runs on that release, which would not know the addition. From 1.21.0 on, each JSON-only addition is gated by a `*_FROM: Version` constant of its own in `crates/knobas-wasm-host/src/`, naming the minor that added it, and one without such a gate is itself a defect. A released gate never moves: raising it takes the key from components that already send it. Light CI and `just interface-gates` compare the constants with the newest release the branch carries (`scripts/interface-gates.py`). They cannot see an addition that has no gate, or one put behind a gate that was already released, so the review of the PR looks for both.

The Rust SDK's crate version is the interface version it binds; a test holds the two together. Its `v1_0`, `v1_3`, `v1_5`, `v1_6`, `v1_7`, `v1_8`, `v1_9`, `v1_10`, `v1_11`, `v1_12`, `v1_13`, `v1_14`, `v1_15`, `v1_16`, `v1_17`, `v1_18`, `v1_19`, `v1_20` and `v1_21` features build against the frozen 1.0.0, 1.3.0, 1.5.0, 1.6.0, 1.7.0, 1.8.0, 1.9.0, 1.10.0, 1.11.0, 1.12.0, 1.13.0, 1.14.0, 1.15.0, 1.16.0, 1.17.0, 1.18.0, 1.19.0, 1.20.0 and 1.21.0 worlds, for the host's own tests of older components. An adapter has no use for them.

Source: `crates/knobas-wasm-host/wit/`, `crates/knobas-adapter-sdk/Cargo.toml`, `crates/knobas-adapter-sdk/src/lib.rs`.

## Hosting rule

A knobas release hosts one major version of `knobas:adapter`. This one hosts 1.x up to 1.22.0. A component built against the same major and a minor no newer than the host's is hosted; the patch does not count. Every other is refused at load with `the component is built against knobas:adapter@<found>, and this knobas hosts knobas:adapter@1.x up to 1.22.0`.

The host finds an optional export by asking for `knobas:adapter/<interface>@1.22.0`, and wasmtime's semver-compatible lookup finds the interface a component built against any 1.x exports. An interface of another major or another name is not found. When the component does export an optional interface, the host checks at load that each function of `downloads`, `refresh` and `docs` has the type 1.22.0 gives it, and refuses the load otherwise, for example `its refresh does not have the type knobas hosts: ...`. `query` and `tickets` are checked when they are called.

The release manifest names the interface version too. Install refuses a manifest whose `interface_version` this knobas cannot host, and an artifact built against any other version than the one the manifest names, patch included. See [release.md](../release.md).

Source: `INTERFACE_VERSION`, `Version::is_hosted` and `optional_export` in `crates/knobas-wasm-host/src/lib.rs`; `check_download`, `check_refresh`, `check_project` and `check_doc_writes` in `crates/knobas-wasm-host/src/source.rs`; `check` in `crates/knobas-wasm-host/src/manifest.rs`.

## Building without the Rust SDK

Only the Rust SDK, `crates/knobas-adapter-sdk`, is maintained. Nothing else in the knobas repository builds, tests or documents a component in another language, and the fixture the host is tested with is written against the SDK.

The host does not care how a component was made. To build one without the SDK:

1. Produce a WASI 0.2 component for `wasm32-wasip2` that exports `knobas:adapter/source@1.22.0`, with every function of the `adapter` resource. A world that includes `hosted` and exports only the optional interfaces you implement is enough; the full `adapter` world exports all of them.
2. Import nothing beyond WASI 0.2, `wasi:http` 0.2's types and outgoing handler, and `knobas:adapter`'s `sink`, `log` and `download-sink`, and from 1.8.0 `byte-sink`, `held-trees`, `permissions`, `credential`, `memory` and `follow-up-notes`.
3. Write every `json` answer in the exact serde form of its Rust type. The serde attributes in `crates/knobas-source/src/lib.rs`, `crates/knobas-source/src/ticket.rs`, `crates/knobas-spi-types/src/payload.rs` and the modules each type lives in are the specification. Enums are externally tagged unless the type says otherwise; `DocBlock`, `Inline`, `view::Block` and `ticket::TicketFieldKind` are tagged on `type`, `DownloadTarget` and `EmbedContent` on `kind`. Every JSON example on this page and in [descriptor.md](descriptor.md) decodes with the real types.
4. Write timestamps in RFC 3339 and entity ids as `<instance id>:<key>`.

The free functions `download`, `translate-query`, `refresh`, `ticket-fields`, `field-options`, `refused-writes`, `file-bytes`, `artifact-bytes`, `attachment-bytes`, `view-with-standing`, `view-at-tip`, `read-tree`, `read-blob`, `read-archive`, `tree-ask`, `tree-view`, `mirror-view`, `mirror-listing`, `refresh-under`, `read-secret`, `passwords-write`, `follow-up`, `page-view`, `page-rail`, `page-older`, `page-draw`, `rail-draw` and `rail-draw-with-counts` take the instance as a parameter, because no resource is constructed for them. The `docs` functions take none.

Source: `crates/knobas-wasm-host/src/lib.rs`, `crates/knobas-adapter-sdk/src/glue.rs`, `crates/knobas-wasm-fixture/`.
