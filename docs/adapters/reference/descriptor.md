# The descriptor

Everything an external adapter says about itself is one `knobas_source::SourceDescriptor`, which the component answers as JSON from `adapter.descriptor`. knobas draws the Add-source form from it, the action bar from its writes, item chips from its kinds and every role surface from its claims. Nothing in knobas keeps a table per adapter, so anything the descriptor leaves out, knobas does not know.

This page lists every field, the JSON it takes and the rules each check holds it to. How the descriptor crosses the interface is in [interface.md](interface.md#descriptor-func---json).

Source: `SourceDescriptor` and its neighbours in `crates/knobas-source/src/lib.rs`; `crates/knobas-source/src/role.rs`; `crates/knobas-spi-types/src/payload.rs`. Decisions: [ADR-0028](../../adr/0028-an-external-adapter-is-a-sandboxed-wasm-component-installed-from-a-release.md), [ADR-0029](../../adr/0029-the-shell-draws-a-role-never-a-source.md). Glossary: [`CONTEXT.md`](../../../CONTEXT.md).

## When the descriptor is read and checked

| When | What is read | What refuses it |
|---|---|---|
| Load | The component is asked twice with no network: as instance `wasm-probe`, then as an instance whose id and kind are the `adapter_kind` the first answer named. The second answer is the adapter's template. | A call that traps or passes a limit, or JSON that does not decode as a `SourceDescriptor`. From a component built against 1.7.0 or later, a `web_sign_in` or `web_links` that breaks its rules. A template that declares `edit_ticket` from a component that does not export `tickets`. |
| Install and update | The template, against the release manifest. | `adapter_kind` or `adapter_version` unlike the manifest's; a manifest host template `{key}` whose key is neither `base_url` nor a `config_schema` property; a role claim that fails `role::check`; a `wiki` claim from a component that does not export `docs`; a `passwords` claim or a `passwords` field from a manifest that does not ask for the `passwords` permission; a descriptor that breaks a static rule ([testing.md](../testing.md#static-what-install-checks)), among them an `editor_name` off the `page` kind, a malformed `search_aliases`, and `mirror_listings`, a `tree_shape`, `tree_sections` or a `held_shape` that break their rules, and a `config_projects` that names no array property of `config_schema` or sits off a saved-view kind, and saved-view paths (`view_kind`, `view_id`, `view_query`, `view_columns`, `view_keys`) that sit off a saved-view kind or name an empty or blank key. An adapter already installed that breaks a static rule still loads, and Settings names each rule it breaks. |
| Each time a source is built | The descriptor for the configured instance. | An `id` that is not the instance's id or an `adapter_kind` that is not the instance's kind; `OAuth` as the source's auth method; `UserPassword` with no `username` in the config. |
| Each write | The descriptor the source was built with. | An op whose identifier is not in `write_ops`, or a source action whose id is not in `source_actions`. |
| A source's first sync | The declared paths of each claimed role, against the records the sync emitted. | Nothing stops the sync; the shell does not draw that role's surface for the source, and its health line names the path that missed. |
| The contract battery, in the author's own tests | The whole descriptor against the adapter's behaviour. | Each clause cited below. Install does not run the battery. |

Two consequences of the load probe. `adapter_kind` must be a constant: an adapter that echoes `instance.kind` answers `wasm-probe` to the first probe and is refused at install for disagreeing with its manifest. `id` must echo `instance.id`, so the template's id is the adapter kind. The descriptor is also asked with an empty base URL and `config` `{}`, so it must not depend on the configuration and must not fail without one.

The battery and how to run it against a component are in [testing.md](../testing.md).

Source: `from_bytes`, `describe` and `build` in `crates/knobas-wasm-host/src/lib.rs`; `check`, `check_descriptor` and `check_docs` in `crates/knobas-wasm-host/src/manifest.rs`; `WasmSource::write` in `crates/knobas-wasm-host/src/source.rs`; `credential` in `crates/knobas-wasm-host/src/net.rs`; `battery` in `crates/knobas-source/src/contract.rs`; `crates/knobas-source/src/role/data.rs`; ADR-0028, *The checks*.

## JSON conventions

Field names are the Rust names, in snake case. Fields without a default must be present, even when empty. The enums the descriptor uses serialize as follows.

| Type | JSON |
|---|---|
| `Capability` | `"Search"`, `"Write"`, `"Webhooks"`, `"Import"`, `"Refresh"` |
| `AuthMethod` | `"UserPassword"`, `"Pat"`, `"ApiToken"`, `"OAuth"` |
| `Frame` | `"pipeline"`, `"run"`, `"saved_view"` |
| `Markup` | `"text"`, `"markdown"`, `"jira_wiki"` |
| `Tone` | `"ok"`, `"warn"`, `"err"`, `"info"`, `"muted"` |
| `Trigger` | `"change"`, `"schedule"`, `"person"`, `"chain"` |
| `CloneFrom` | `"base_url"`, or `{"config": "<key>"}` |
| `PayloadPath` | an array of object keys, `["space", "key"]` |

Source: the serde attributes in `crates/knobas-source/src/lib.rs`, `crates/knobas-spi-types/src/payload.rs`, `crates/knobas-spi-types/src/tone.rs` and `crates/knobas-source/src/clone_urls.rs`.

## A worked example

A small wiki adapter, `tidewiki`: one kind, `page`, the `wiki` role, a username and password, and a configuration with a username and the spaces to sync. This JSON decodes as a `SourceDescriptor` and passes `role::check`, `url_forms::check` and the instance-id rule.

```json
{
  "id": "tidewiki",
  "adapter_kind": "tidewiki",
  "name": "Tidewiki",
  "capabilities": ["Write"],
  "adapter_version": "0.3.0",
  "auth_methods": ["UserPassword"],
  "accepts_account": false,
  "min_sync_interval_secs": 120,
  "write_ops": ["create_page", "update_page", "comment"],
  "entity_kinds": [
    {
      "id": "page",
      "label": "Page",
      "plural": "Pages",
      "monogram": "TW",
      "full_sync_exhaustive": true,
      "refreshes": true
    }
  ],
  "config_schema": {
    "type": "object",
    "properties": {
      "username": {
        "type": "string",
        "title": "Username",
        "description": "The account knobas signs in as. The password goes to the keychain."
      },
      "spaces": {
        "type": "array",
        "items": { "type": "string" },
        "title": "Spaces",
        "description": "The space keys to sync, one per line. Empty syncs every space."
      }
    },
    "required": ["username"]
  },
  "payload_paths": [
    {
      "kind": "page",
      "project_key": [["space", "key"]],
      "project_name": [["space", "name"]],
      "parent": [
        { "kind": "page", "at": ["ancestors"], "names": [["title"]] }
      ],
      "position": [["position"]]
    }
  ],
  "roles": [
    { "role": "wiki", "reads": ["doc_content"] }
  ],
  "url_forms": [
    { "kind": "page", "template": "/page/{}", "fields": [["id"]] }
  ]
}
```

What each part does:

- `id` is shown as the template answers it. For a configured source it is whatever id the person chose, such as `tidewiki-ops`.
- `Write` goes with a non-empty `write_ops`. The three ops are the wiki role's whole write vocabulary; each is optional.
- `UserPassword` makes the host send `Authorization: Basic` built from the config's `username` and the stored password. The schema therefore asks for `username`, and never for the password.
- `spaces` is an array of strings, which the Add-source form draws as one value per line.
- The `page` kind declares `project_key` and `parent`, the two paths the wiki role requires. `parent` reads the page's `ancestors` array, outermost first, so `under:` is transitive.
- The `wiki` claim names `doc_content`, its one required read, which the component answers by exporting `docs`. Install refuses the claim without that export.
- `url_forms` lets a pasted `https://wiki.example.org/page/4711` open the page whose payload `id` is `"4711"`, on a source whose base URL is `https://wiki.example.org`.
- `Refresh` is absent. Declaring it needs a `refresh` export that answers for `page`.

Every field this example leaves out takes its default. The fields of a page's `payload` are the adapter's own; the declared paths say where knobas finds what it reads.

## The fields

| Field | JSON | Required | Default |
|---|---|---|---|
| `id` | string | yes | |
| `adapter_kind` | string | yes | |
| `name` | string | yes | |
| `capabilities` | array of `Capability` | yes | |
| `adapter_version` | string | yes | |
| `auth_methods` | array of `AuthMethod` | yes | |
| `accepts_account` | boolean | no | `false` |
| `min_sync_interval_secs` | integer | no | `60` |
| `write_ops` | array of string | yes | |
| `entity_kinds` | array of `KindInfo` | yes | |
| `config_schema` | JSON Schema object | yes | |
| `payload_paths` | array of `KindPaths` | no | `[]` |
| `roles` | array of `RoleClaim` | no | `[]` |
| `source_actions` | array of string | no | `[]` |
| `direct_actions` | array of `DirectDecl` | no | `[]`; read since 1.15.0, from a component that exports `direct-action` |
| `compares_read` | array of string | no | `[]`; read since 1.21.0 |
| `clone_from` | array of `CloneFrom` | no | `[]` |
| `url_forms` | array of `UrlForm` | no | `[]` |
| `code_pages` | `CodePages` object | no | absent |
| `by_hand_by_default` | boolean | no | `false` |
| `passwords` | `passwords::Offers` object | no | absent; install accepts it only from a manifest that asks for the `passwords` permission (1.8.0) |
| `mirror_listings` | array of `MirrorListing` | no | `[]`; read since 1.8.0 |
| `web_sign_in` | `WebSignInPages` object | no | absent; read since 1.7.0 |
| `web_links` | `WebLinks` object | no | absent; read since 1.7.0 |
| `credential_spelling` | `Spelling` object | no | absent (`Bearer`); read since 1.8.0 |
| `undeclared_reasons` | object, op to string | no | `{}`; read since 1.8.0 |
| `search_aliases` | array of string | no | `[]`; read since 1.8.0 |
| `tree_shape` | `DeclaredTreeShape` object | no | absent; read since 1.8.0 |
| `tree_sections` | `DeclaredTreeSections` object | no | absent; read since 1.8.0 |
| `held_shape` | `DeclaredHeldShape` object | no | absent; read since 1.8.0 |

### `id`

The instance id, and the `EntityRef` namespace of every item the instance emits. Echo `instance.id`. The template's `id` is the adapter kind.

The host refuses a build whose descriptor names another id. The battery, clause 1, requires a non-blank id that is no reserved namespace and passes the [instance-id rule](#instance-ids), and every emitted item's namespace to be this id.

### `adapter_kind`

Which adapter this is, a constant of the component. It must pass the [instance-id rule](#instance-ids), since the manifest's `adapter_kind` is checked with it, and it must equal the manifest's `adapter_kind`. Install refuses a disagreement with `the descriptor names adapter_kind "<descriptor>", and the manifest "<manifest>"`.

### `name`

The human-readable name for the source list. No check reads it.

### `capabilities`

| Value | Rule |
|---|---|
| `Search` | Reserved. The SPI has no server-side search, and nothing outside tests reads it. |
| `Write` | Declared exactly when `write_ops` is non-empty. The battery, clause 5, refuses either direction alone: `Write` with no ops leaves the UI nothing to offer, ops without `Write` make the source read as read-only. |
| `Webhooks` | Nothing outside tests reads it. |
| `Import` | Nothing outside tests reads it. |
| `Refresh` | Declared exactly when `refresh` answers something other than `not-offered` for some kind the sync emits. The battery, clause 13, holds both directions. The host removes it from the descriptor of a component that does not export `refresh`. Which kinds it covers is each kind's `refreshes`. |

The app reads `Refresh` to choose between a refresh and a run after a landed write, and between *Refresh* and *Sync now* on an item's detail.

### `adapter_version`

The adapter's own version, a string. It must equal the manifest's `adapter_version`, which the manifest refuses when blank. Nothing checks its form.

### `auth_methods`

The ways the adapter can authenticate. The Add-source form offers them; the chosen method's secret goes to the OS keychain and never into the configuration. The host attaches the credential itself, only to requests whose scheme, host and port are the source's base URL, removing any `Authorization` the component set. A token goes where [`credential_spelling`](#credential_spelling) says; the table is what it does without one.

| Method | What the host sends |
|---|---|
| `Pat` | `Authorization: Bearer <secret>` |
| `ApiToken` | `Authorization: Bearer <secret>` |
| `UserPassword` | `Authorization: Basic` of `<config.username>:<secret>`. A config without a non-empty string `username` refuses the build with `user + password authentication needs a username in the source configuration`. |
| `OAuth` | Nothing. The build is refused with `OAuth is not supported for an external adapter; use a token or user + password`. |

A source with no auth method or no stored secret sends no credential. More in [http.md](../http.md).

Source: `credential` and the module docs in `crates/knobas-wasm-host/src/net.rs`.

### `accepts_account`

Whether the adapter can use a second credential, a username and password stored beside the main secret. Settings then offers the account's fields on the source's page and the Add-source form, for an external adapter as for Uptime Kuma. The host attaches no account to any request, and the `instance` record carries none. From 1.8.0 the component learns whether one is set from `credential.facts()` (to declare a write only when it is, as the fixture does with its comment), and is handed it by `credential.reveal()` when the adapter holds the `credential` permission ([signing-in.md](../signing-in.md)). Built against 1.7.0 or earlier, leave it `false`: such a component cannot tell.

Source: `family/credentials.rs` in `crates/knobas-wasm-host/src/`, `credential` in `crates/knobas-wasm-host/src/net.rs`.

### `min_sync_interval_secs`

The shortest sync interval in seconds a source of this adapter may be scheduled at. The source commands refuse an interval under it, and the settings UI offers nothing under it. Absent is 60, `DEFAULT_MIN_SYNC_INTERVAL_SECS`.

### `write_ops`

The writes the adapter performs, as `WriteOp` identifiers. The UI draws its actions from this list. The host refuses any op whose identifier is not listed before it reaches the component. The battery, clause 5, refuses an identifier the SPI does not know and checks that every undeclared op is refused with `Protocol`. A role's writes are declared here one by one, like every write.

A `WriteOp` crosses as JSON with the variant name as its one key, for example `{"UpdatePage":{"entity":"tidewiki:4711","base_version":7,"body":"..."}}`. The target is the field the queue orders against and holds on. A field marked `?` decodes with a default when absent. The host writes every field of the op it sends, `null` for an optional value it does not have, except `message`, which it leaves out when there is none.

| Variant | Identifier | Fields | Target | Receipt id is an entity |
|---|---|---|---|---|
| `Comment` | `comment` | `entity`, `body` | `entity` | no |
| `Transition` | `transition` | `entity`, `status`: the status picked, in the source's spelling | `entity` | no |
| `CreateTicket` | `create_ticket` | `entity`: the project, `title`, `body`, `ticket_type` | `entity` | yes |
| `CreateBranch` | `create_branch` | `entity`: the repository, `name`, `from_ref` | `entity` | no |
| `CreatePullRequest` | `create_pull_request` | `entity`: the repository, `title`, `body`, `head`, `base` | `entity` | yes |
| `Approve` | `approve` | `entity`, `body`, which may be empty | `entity` | no |
| `TriggerBuild` | `trigger_build` | `entity`: the build configuration | `entity` | yes |
| `RerunBuild` | `rerun_build` | `entity`: the build | `entity` | yes |
| `LogWork` | `log_work` | `entity`: the ticket, `started`: RFC 3339 UTC, `seconds`: integer worked, `comment` | `entity` | no |
| `CreatePage` | `create_page` | `parent`: a mirrored page, `space`: the space key, `title`, `body` in the source's markup | `parent` | yes |
| `UpdatePage` | `update_page` | `entity`: the page, `base_version`: integer the edit was made against, `body`: the whole new body | `entity` | no |
| `PauseMonitor` | `pause_monitor` | `entity`: the monitor | `entity` | no |
| `ResumeMonitor` | `resume_monitor` | `entity`: the monitor | `entity` | no |
| `CreateMonitor` | `create_monitor` | `entity`: `<source id>:monitors`, `name`, `url`, `kind?`: `http`, `tcp`, `ping` or `docker`, absent is `http` | `entity` | yes |
| `MergePullRequest` | `merge_pull_request` | `entity`, `style`: `merge`, `rebase` or `squash`, `delete_branch?`: absent is `false`, `message?` | `entity` | no |
| `SetParameter` | `set_parameter` | `entity`: the build configuration, `name`, `value`, `base`: string or `null` | `entity` | no |
| `RunBuild` | `run_build` | `entity`: the build configuration, `branch`: string or `null`, `parameters`: `[{"name", "value"}]`, `clean_checkout?`, `first_in_queue?`: absent is `false` | `entity` | yes |
| `SubmitReview` | `submit_review` | `entity`, `verdict`: `approve`, `request_changes` or `comment`, `body`, `comments?`: review comments | `entity` | no |
| `DeleteBranch` | `delete_branch` | `entity`: the branch | `entity` | no |
| `EditPullRequest` | `edit_pull_request` | `entity`, `title?`, `body?`, `state?`: `open` or `closed`; only the fields set are written | `entity` | no |
| `EditTicket` | `edit_ticket` | `entity`: the ticket, `title?`, `assignee?`: `"nobody"` or `{"account": "<account>"}`, `priority?`: a name `ticket-fields` offered, `labels?`: `{"add": [names], "remove": [names]}`, `fields?`: the adapter's own field ids to values, `null` clearing one; only the fields set are written, and an edit with nothing set is refused before a request leaves | `entity` | no |
| `UpdatePullRequestBranch` | `update_pull_request_branch` | `entity`, `style`: `merge` or `rebase` | `entity` | no |
| `CommitFile` | `commit_file` | `repo`: the repository, `branch`, `new_branch?`, `path`, `content`: the whole new text, `message`, `base_sha` | `repo` | yes |
| `SourceAction` | `source_action` | `entity`, `id`: the adapter's own action id, `fields?`: string to string | `entity` | no |
| `ReplyToThread` | `reply_to_thread` | `entity`: the pull request, `thread`, `comment`: a review comment | `entity` | no |
| `ResolveThread` | `resolve_thread` | `entity`: the pull request, `thread`, `resolved`: boolean | `entity` | no |
| `RequestReviewers` | `request_reviewers` | `entity`: the pull request, `reviewers`: array of logins | `entity` | no |

A review comment is `{"path": string, "line": integer, "side": "old" or "new", "body": string}`. Every target is an `EntityRef` string. For a create, the target is the container the new thing goes into. "Receipt id is an entity" says whether a `remote_id` in the write receipt is the local part of the created item's entity id, which is what knobas refreshes after the write lands. How to perform each op, and what to answer, is in [writes.md](../writes.md).

The table in the doc comment on `WriteOp` lists fewer variants than the enum has. `WriteOp::identifier` is the complete list.

Source: `WriteOp`, `WriteOp::identifier`, `WriteOp::delivery`, `WriteOp::target`, `WriteOp::receipt_names_an_entity`, `SourceDescriptor::declares` and `monitor_target` in `crates/knobas-source/src/lib.rs`; `known_write_ops` and clause 5 of `battery` in `crates/knobas-source/src/contract.rs`.

### `entity_kinds`

The kinds of item the adapter emits, each a `KindInfo`. The UI draws a new source's launcher groups, chips and monograms from this alone. Every emitted item's `kind` must be one of these ids; the battery, clause 1, refuses an undeclared kind.

| Field | JSON | Meaning |
|---|---|---|
| `id` | string | The kind, as `sync-item.kind` names it: `page`, `ticket`. |
| `label` | string | The singular label. |
| `plural` | string | The plural label. |
| `monogram` | string | The two-character monogram on the item chip. |
| `full_sync_exhaustive` | boolean, required | Whether a sync with no cursor emits the complete current corpus of this kind. |
| `refreshes` | boolean, default `true` | Whether `refresh` reads an item of this kind by id. Read only when the descriptor declares `Refresh`. |
| `searchable` | boolean, default `true` | Whether the launcher finds items of this kind. Read from 1.20.0. |

`full_sync_exhaustive` is what licenses the sweep. After an exhaustive full sync, the engine tombstones every row of this source and this kind whose `synced_at` predates the run, which is the only way a hard delete upstream reaches knobas. Declare `false` for a kind whose full sync is a window, such as the newest N builds, or every older one is tombstoned on every run. A kind whose sync is budgeted is non-exhaustive. No check can verify the flag; only the adapter's own tests against its source hold it honest.

`searchable: false` keeps a kind's items out of search (#3050): they get no row in the full-text index or the first-letter index, no words in the word list that corrects a typo, and no name in the launcher's picker. Everything else is as for any kind: the items are mirrored, parented, drawn on pages, opened at their address, linked, backed up and expired. Declare it for items people open but never look for, such as an integration server's kept messages and traces, which can be most of a mirror and slow every search. Settings › Search names the kinds each source keeps out. Reach its items some other way, as for any kind: a parent whose page or detail leads to them, where they open (`opens_at`), a link or a page row naming them. Nothing checks it: the battery holds only that the field round-trips. A release that changes the flag takes effect on the next start: knobas takes the kind's rows out of the index, or writes them back, while the boot screen counts. A component built against 1.19.0 or earlier has every kind read as searchable.

`refreshes` is per kind. The battery, clause 13, fails a kind declared refreshed whose refresh answers `not-offered`, and a kind declared not refreshed whose refresh answers anything else.

The wiki role requires a kind whose id is exactly `page`. The Docs frame draws only `page`, and the host builds search text from the projection only for `page` items.

Source: `KindInfo` in `crates/knobas-source/src/lib.rs`; `check_refresh` in `crates/knobas-source/src/contract.rs`; `PAGE_KIND` in `crates/knobas-source/src/docs.rs`.

### `config_schema`

A JSON Schema for the source's non-secret configuration. The Add-source form is generated from it, and what the person enters is stored as `source_config.config` and handed to the component as `instance.config`. It never holds a secret: the secret lives in the OS keychain, keyed by the chosen auth method.

Two keys are read by the host: `rate_per_sec` and `rate_burst`, the rate the source's requests to its instance are paced at. Their `default` is the source's default rate; the reader's value overrides it. A key the schema does not declare is added by the host, at five a second and a burst of ten, and left out of `instance.config` ([http.md](../http.md#pacing-and-time)).

The form reads a subset of JSON Schema. The schema must be `"type": "object"` with `properties`, or the form has no fields. Each property, in declaration order, is drawn by its `type`:

| Property | Drawn as |
|---|---|
| `"enum"` of strings | a select |
| `"type": "string"` | a text field |
| `"type": "integer"` or `"number"` | a number field, with `minimum` and `maximum` |
| `"type": "boolean"` | a toggle |
| `"type": "array"` with `"items": {"type": "string"}` and no `enum` on the items | a list, one value per line |
| anything else | a JSON text area |

`title` is the label, or the key humanised; `description` is the help line; `default` fills an untouched field; the schema's `required` array marks required fields. A type that is a list with one named member and `"null"`, such as `["string", "null"]`, is drawn as that member.

A property whose name ends in a word that means a credential makes the form throw instead of drawing: `password`, `passphrase`, `token`, `secret`, `credential`, `credentials`, `key` or `pat`, matched against the last word of a snake-case or camel-case name. `api_key`, `space_key` and `authToken` all throw. Rename such a property.

The host reads the schema too:

- Its `properties` names are the keys a manifest host template `{key}` may name, beside `base_url`. The host resolves a source's allowed hosts over the template's schema, so the schema must be the same for every instance.
- `UserPassword` needs a non-empty string under `username` in the config.
- A property named `clone_urls` must be an array of strings; the battery, clause 6, refuses any other type.
- A `clone_from` entry `{"config": "<key>"}` must name a property declared with `"type": "string"` exactly. `["string", "null"]` does not count.

What the adapter learns at *Test connection* goes back through `connection-info.discovered`: a map from a `config_schema` property name to a value. The Add-source dialog fills an empty field of that name with it. A key the schema does not declare fills nothing, and nothing in it may be secret, since it ends up in the stored configuration.

Source: `schemaFields`, `controlFor` and `SECRET_HEADS` in `app/src/lib/sources/schema-form.ts`; `declared_keys` in `crates/knobas-wasm-host/src/allow.rs`; `check_descriptor` in `crates/knobas-wasm-host/src/manifest.rs`; `Policy::for_source` and `credential` in `crates/knobas-wasm-host/src/net.rs`; `declared` and `config_declares` in `crates/knobas-source/src/clone_urls.rs`; `ConnectionInfo` in `crates/knobas-source/src/lib.rs`.

### `payload_paths`

Where the adapter's records keep what knobas reads but does not normalize. One `KindPaths` per entity kind that has any. A field a kind does not declare is a miss for every reader, never a guess.

#### How a path resolves

A `PayloadPath` is an array of object keys walked from the payload's root. A `null` on the way, a missing key or a non-object stops the walk with nothing. The empty path addresses the record itself, which no reader accepts. Every scalar field is a list of candidate paths, most specific first, and the first candidate that lands on a value of the right type wins. A string must be a JSON string that is not blank after trimming. A flag must be a JSON boolean; the word `"true"` is not one. A number must be a JSON number, finite and not negative; the string `"13"` is not one.

The battery, clause 6, holds a declaration to the adapter's own corpus: every `kind` names an `entity_kinds` entry, and a declared path lands on a value of its type or on nothing. Where no record of a kind resolved a path, no record may show the path naming a key that an object the source wrote does not have; that is how a typo such as `fields.priorityy.name` is caught. A kind the corpus holds none of is not judged.

#### The `KindPaths` fields

`kind` is required. Every other field defaults to empty.

| Field | Each candidate resolves to | What reads it | Role that requires it |
|---|---|---|---|
| `kind` | an `entity_kinds` id | | |
| `status_name` | string | the mini board's columns; matched by `blocked_statuses` and `done_statuses` | ticket-system `ticket`, monitoring `monitor` |
| `priority` | string | the card's priority | ticket-system `ticket` |
| `assignee` | string, the account as the source spells it | the inbox, against the configured usernames | ticket-system `ticket` |
| `reviewers` | `ListPath` to strings | the inbox's review requests | code-host `pr` |
| `merged` | boolean | the merged flag | code-host `pr` |
| `project_key` | string | the project room's scope; a page's space in docs search | ticket-system `ticket`, wiki `page` |
| `project_name` | string | the room's label | |
| `project_path` | `ProjectPath` to an array of objects | a project taking in its subprojects | |
| `blocked_statuses` | not a path: status names | which statuses mean blocked, matched ignoring case | |
| `done_statuses` | not a path: status names | which statuses mean done; a job context anchored on such an item is archived | |
| `parent` | `ParentPath` to an object or an array of objects | `under:`, the path line, the Docs tree; its `key` (since 1.8.0): an epic's context and the reach walk | ticket-system `ticket`, wiki `page`, code-host `branch`, `pr` and `commit` with parent kind `repo` |
| `state` | `StatePath` to a string or a boolean its map names | the row's state chip | code-host `pr`, CI run |
| `head` | string, the branch's title | the Code tile's proposed branches | code-host `pr` |
| `commit` | string, a full object id | the builds of a commit | code-host `branch`, `pr`, `commit` |
| `revision` | `ListPath` to full object ids | the commits a build ran on | |
| `head_repo` | string | the repository a pull request comes from | |
| `default_branch` | string | the repository's default branch | code-host `branch` |
| `issue_type` | string | `issuetype:` | ticket-system `ticket` |
| `labels` | `ListPath` to strings | `label:` | ticket-system `ticket` |
| `sprint_state` | `ListPath` to `active`, `future` or `closed` | `sprint:current` | |
| `estimate` | number, seconds | the job card | |
| `reporter` | string, an account | the ticket page's *Reporter* | |
| `created` | string, an ISO 8601 instant | the ticket page | |
| `time_spent` | whole number, seconds | the ticket page's *Logged* | |
| `worklog` | `WorklogPath` to an array of objects | the reader's share of `time_spent` | |
| `comment_count` | whole number | the ticket card | |
| `description` | string | the ticket's reader, drawn by `markup` | optional for ticket-system `ticket` |
| `markup` | not a path: `text`, `markdown` or `jira_wiki`, default `text` | how `description` and comments are drawn; a source that stores HTML converts it with the SDK and declares `markdown` ([below](#prose-stored-as-html)) | |
| `position` | whole number, lowest first | the Docs tree's order among siblings | |
| `frame` | not a path: `pipeline`, `run`, `saved_view` or `null` | which shell frame the kind is part of | CI pipeline and run, ticket-system saved view |
| `system_name` | not a path: string or `null` | the heading a saved view is listed under | |
| `source_query` | string | a saved view's query | ticket-system saved view |
| `config_projects` | not a path: the name of a `config_schema` property, an array of project keys (since 1.8.0) | a saved view's *not synced* warning counts its tickets in projects that list leaves out, and *Sync WEB too* adds one to it; declared on a saved-view kind, and install refuses one that names no property typed `array` (the *config projects* rule, battery clause 27) | |
| `board_type` | string | a saved view's board type | optional for a saved view |
| `sub_query` | string | the query a saved view narrows with | optional for a saved view |
| `sprint` | object `{"id", "name", "end_date"}` | a saved view's active sprint | optional for a saved view |
| `view_kind` | string (`board` or `filter`, since 1.8.0) | whether a saved view is a board or a filter (`filter` makes it a filter, anything else or a miss makes it a board); declared on a saved-view kind only, with non-blank keys (the *saved view paths* rule, battery clause 28) | optional for a saved view |
| `view_id` | string or number (since 1.8.0) | a saved view's id at its source | optional for a saved view |
| `view_query` | string (since 1.8.0) | the effective query a saved view's keys were read with | optional for a saved view |
| `view_columns` | array of `{"name", "statuses", "limit"}` objects (since 1.8.0) | a saved view's board columns | optional for a saved view |
| `view_keys` | `ListPath` to ticket keys in the source's order (since 1.8.0) | the ticket keys a saved view holds | optional for a saved view |
| `name` | string | a pipeline's name | CI pipeline |
| `group` | string | the group a pipeline sits in | |
| `group_path` | `ListPath` to names, outermost first | the Builds list's project tree | |
| `pipeline` | string | a pipeline's id on both a pipeline and its runs | CI pipeline and run |
| `number` | string | a run's number | CI run |
| `branch` | string | the branch a run built | CI run |
| `started` | string, an ISO 8601 instant | when a run started | CI run |
| `finished` | string, an ISO 8601 instant | when a run finished | CI run |
| `trigger` | `TriggerPath` to a string its map names | how a run was started | |
| `started_by` | string, an account | who started a run | |
| `agent` | string | the machine a run ran on | |
| `current_step` | string | what a run in flight is doing | |
| `tests_failed` | whole number | the run's test summary | |
| `tests_passed` | whole number | the run's test summary | |
| `tests_ignored` | whole number | the run's test summary | |
| `waits_on` | `ListPath` to item keys in the run's own source | the runs a run waits on: a run a write started brings each one and follows it to its end ([ADR-0031](../../adr/0031-refresh-is-an-optional-read-of-one-item-serialized-behind-the-run.md), amended 2026-11-27). A run kind that leaves it empty is followed alone, as before | |
| `language` | string | a repository's language | |
| `teams` | `ListPath` to names | a repository's teams | |
| `owner` | string | a repository's owner | |
| `monitor_type` | string | how a monitor checks | |
| `address` | string, the URL or host (and port) a monitor watches (since 1.8.0) | the asset proposals, which join its host to an asset's hostname, ip or route; the Monitors roster's target | |
| `response_time` | number, milliseconds | knobas' monitor samples, the Monitors tab | monitoring `monitor` |
| `base` | string, the branch's title | the branch a pull request is opened into | code-host `pr` |
| `attachments` | `AttachmentPath` to an array of objects | the ticket page's Attachments | |
| `comments` | `CommentPath` to an array of objects (since 1.8.0) | the job's conversation; each entry's `mentions`, the Inbox's *mentioned* | |
| `mentions` | `ListPath` of accounts (since 1.8.0) | the Inbox's *mentioned*: the accounts the record mentions outside its thread, in its title, a description or a page's body ([below](#mentions)) | |
| `links` | `LinkPath` to an array of objects (since 1.8.0) | the link proposals of the links your source records between tickets | |
| `status_text` | string, the source's one line on how a run ended (since 1.8.0) | the Inbox line of a failed build | |
| `editor_name` | string, a display name; on the `page` kind only; read since 1.8.0 | the Docs search's editor on each hit, read off the mirror with no page drawn ([below](#the-pages-editor-name)) | |

An ISO 8601 instant may be RFC 3339, extended with a colonless offset such as `2026-08-12T10:00:00.000+0200`, or basic such as `20260822T102000+0000`.

#### The page's editor name

Read since 1.8.0. The Docs search names each hit's last editor. For a built-in wiki it reads the name off the mirrored record; for an external adapter it would have to draw the whole page through `project` for that one string, fifty hits a keystroke. Declare where the name is on the `page` kind instead, and the search reads it there:

```json
{"kind": "page", "editor_name": [["version", "author", "name"]]}
```

It must answer what your projection answers as `DocContent.editor_name` for every page, a blank name being none on both sides. Three checks hold it:

- install refuses it on any kind but `page`, or at the empty path: `the adapter's descriptor breaks the editor name rule (payload_paths): kind "…" declares an `editor_name`, which only the `page` kind may …` (the battery's clause 24 is the same check);
- the battery's clause 6 holds each candidate to your pages with every other path: a string or nothing;
- the docs contract's *editor named* check reads it off every page your sync emitted and compares it with the projection's `editor_name`.

Leave it out and the search draws each hit, as before. A component built against 1.7.0 or earlier has the key dropped.

#### The structured paths

A `ListPath` is `{"at": PayloadPath, "entry": PayloadPath}`. `at` leads to an array, and `entry` to the string inside each element; an empty `entry`, the default, means the elements are the strings. Every candidate's strings are joined, not just the first candidate's.

A `ParentPath` is `{"kind": string, "at": PayloadPath, "names": [PayloadPath]}`. `kind` is the parent's entity kind, declared because the parent need not be mirrored. `at` leads to one object, the direct parent, or to an array of objects, the whole chain outermost first with the direct parent last. An empty array is an answer: no parent. `names` are where the names the parent answers to sit inside each parent object; `under:<name>` matches them exactly, ignoring case, and the first is the one a path line shows. A mirrored parent is found by reading these same `names` off its own record, so a source must name a parent in the parent's own record shape.

Since 1.8.0 a `ParentPath` may also say where the parent's **key** is: `"key": [PayloadPath]`, candidates inside the parent object (the last element where `at` leads to an array), the first non-blank string winning. The key is what the parent's entity id is made of, `<source>:<key>`, in the child's own source; it is not a name, which is what the parent answers to. Two reads join on it. An epic's context takes in every item of its source whose parent key is the epic's key, and the reach walk finds a ticket's parent by it, and reaches that parent's own links where the parent is not an epic. Of several candidates, the first whose parent carries a key wins, so a keyless direct parent falls through to the next. A kind that declares no key seeds no context with its children. A component built before 1.8.0 declares none.

```json
{"kind": "page", "at": ["ancestors"], "names": [["title"]]}
```

A `CommentPath` (since 1.8.0) is where a record keeps its thread: `{"at": PayloadPath, "author": [PayloadPath], "author_name": [PayloadPath], "created": [PayloadPath], "body": [PayloadPath], "mentions": [ListPath]}`. `at` leads to an array of objects, oldest first; every other field is candidates inside one entry. `author` is the account as the source spells it, matched against the configured usernames to mark the reader's own comments; `author_name` is the name drawn for it, else the account is; `created` is an ISO 8601 instant; `body` is the text, drawn by the kind's `markup`, and an entry with no text is left out. `mentions` is the list of accounts the entry mentions, which your adapter fills from its own spelling of a mention: knobas reads no name out of the text. The job's conversation reads the thread from here and from nowhere else, so a kind that declares none has no conversation.

```json
{"at": ["remarks"], "author": [["by", "handle"]], "author_name": [["by", "shown"]],
 "created": [["stamped"]], "body": [["says"]],
 "mentions": [{"at": ["pinged"], "entry": ["handle"]}]}
```

#### A kind whose items expire

Read since 1.9.0 (spec #2719, #2751, [ADR-0068](../../adr/0068-a-kind-may-declare-that-its-items-expire.md)). A kind of many short-lived items, such as the runs of an integration server, may leave the mirror while its source still has them. Its `KindPaths` carries `expiry`:

```json
{"kind": "transfer",
 "state": [{"at": ["state"], "values": [{"value": "running", "tone": "info"},
                                       {"value": "done", "tone": "ok"},
                                       {"value": "failed", "tone": "err"}]}],
 "parent": [{"kind": "lane", "at": ["lane"], "names": [["name"]], "key": [["key"]]}],
 "expiry": {"finished": [["finished"]],
            "rest": [{"value": "done", "keep": "1d"}, {"value": "failed", "keep": "7d"}],
            "group": {"label": "Flow", "at": [["flow"]]}}}
```

- `finished`: candidates leading to the ISO 8601 instant the item came to rest. Required.
- `rest`: the values of the kind's `state` map that rest, each with the keep time you suggest: `none` (do not keep), `1d`, `7d`, `30d`, `90d` or `forever`. An item in any other state never expires, and neither does one whose finished instant does not resolve.
- `group` (optional): what groups the kind's items inside a parent, with the word a reader calls one. The parent is the kind's own `parent`.

knobas enforces it, since your adapter has no view of the mirror: after each run, and on arrival, an item that has rested in its state longer than it is kept for leaves every view as a tombstoned one does, marked as expired. The reader keeps each state for a time of their own, for a source, for one parent and for one group inside a parent, starting from your suggestion; your adapter never sees their choice. An item the reader linked or put in a job never expires; a link knobas only proposes does not keep it (#2769). An expired item is not counted by the tombstone hold, and raises no health line. Its rows are deleted soon after, unless something the reader made still names it, and it is a new item if you hand it again in a state that is kept (#3138). Keep handing your items as you do: do not tombstone finished ones yourself, since your tombstones count toward the hold. Only one for an item knobas no longer holds is ignored.

`expiry::check` holds it at install (the *expiry* rule) and in the battery, clause 30: a declared kind, a finished path, at least one resting state, each a value of the kind's own state map and none twice, and a group, where declared, with a label of at most 32 characters and a path. The first sync checks the paths on real records, as for a role's: a finished instant no resting record resolves, or a group no record resolves, turns expiry off for the kind and the source's health line names the path; the battery refuses the same on its corpus. A component built against 1.8.0 or earlier has `expiry` dropped.

#### A kind whose items leave with their parent

Read since 1.21.0 (#2855, [ADR-0068](../../adr/0068-a-kind-may-declare-that-its-items-expire.md#an-item-may-leave-with-its-parent)). Items with no life of their own, such as the messages kept of a process, leave the mirror when their parent does. The kind's `KindPaths` says `leaves_with_parent` beside its `parent`:

```json
{"kind": "slip",
 "parent": [{"kind": "transfer", "at": ["transfer"], "names": [["key"]], "key": [["key"]]}],
 "leaves_with_parent": true}
```

After each run of the source, knobas expires every live item of the kind whose parent has expired or is tombstoned, in that run or an earlier one. The parent is the item whose key stands at the first `key` path that reads. The item leaves as an expired one does (above), whatever its own state, and the kind needs no `expiry`. A kind that declares both leaves at whichever comes first.

- An item the reader linked or put in a job stays. A linked parent does not expire, so its items stay with it.
- An item whose parent key names nothing in the mirror stays, unless the same run handed that parent and knobas refused it on arrival, past its keep time (#3082). Then an item handed with the parent or after it is not written, and one the mirror already holds expires at the run's end.
- Hand an item in a run that also hands its parent, the parent first. knobas remembers a refused parent for that run alone, so an item handed in a later run without it stays where the mirror doesn't hold the parent: it never did, or the parent expired and was deleted (#3138). It leaves once a run hands the parent again.
- A parent that is live again brings nothing back. An item under it is live again when you hand it again.
- An item you hand under a parent that the mirror still holds as a tombstone is written and leaves again in the same run. Hand each such item once, or with its parent, so that no run does that for nothing.
- A refresh of one such item writes it only where the mirror holds it or its parent live (#3138). A run brings it with its parent.

`expiry::check_leaves_with_parent` holds it at install (the *leaves with parent* rule) and in the battery, clause 56: a declared kind, with a `parent` that has an `at` and a `key`. A component built against 1.20.0 or earlier has `leaves_with_parent` dropped.

#### Where a kind's items open

Read since 1.9.0 (spec #2719, #2740). An item has one place. A kind whose items your page draws may say that they open there, at an address built from the item's key, rather than on their detail. Its `KindPaths` carries `opens_at`:

```json
{"kind": "transfer",
 "opens_at": {"page": "harbour:desk", "path": "transfer/{key}"}}
```

- `page`: the custom role whose claim declares the page ([below](#a-custom-roles-page)).
- `path`: the path on that page, your own words as every page path is, holding `{key}` once. knobas puts the item's key at its source in its place (the part of the entity id after `<source>:`) and hands your [`page-view`](interface.md#interface-page-views-exported-optional-since-190) that path on that item's own source, with no view state.
- `with` (read since 1.16.0, #2937): the kinds of the item's children knobas hands beside it at that address, `["trace"]`. Off the wire when empty. Each must be a kind you declare whose first `parent` declaration names this kind, with `names` the item answers to and `key` where its key sits. A read of the address is then asked [`page-view-with-items`](interface.md#interface-payload-items-exported-optional-since-1160) with the item's live children of those kinds, and the address's draw is handed the item, its parent and those children first ([pages.md](../pages.md#items-handed-beside-an-address)).
- `beside` (read since 1.20.0, #3066): items that are not its children, each `{"kind", "key"}`, handed beside it at that address by a key its payload builds. `key` is a list of parts joined in order: `{"text": "model:"}` as it stands, `{"at": [["scenarioID", "scenario"]]}` the first usable string of those candidate paths. An `at` part that reads nothing means no key. Off the wire when empty. A read of the address is asked `page-view-with-items` with each such item the mirror holds live after the children, the draw is handed it after them, and a change to it sets the held answer aside ([pages.md](../pages.md#an-item-beside-it-by-a-key)).

Such an item opens there from the launcher, a job's row and a link, and the launcher lists it under its kind's name as any item. It opens there while the page's nav entry is hidden too. An item whose source was removed, or whose adapter is no longer installed, opens its detail; so does an item of a kind that declares no `opens_at`. Keep answering the `view` read for the kind: the detail is still what a removed page falls back to.

`page::check_opens_at` holds it at install (the *opens at* rule) and in the battery, clause 31: a declared kind, a page a role this adapter claims declares, and a path of plain segments (none empty, `.` or `..`) holding `{key}` once and no other brace, with no `?` or `#` (the view state is knobas'), space, backslash or control character. The battery also builds the address of the first record of each such kind and wants `page-view` to answer a view there, not no page. The rule also holds `with`: each kind named once, declared, and a child of this kind that its first `parent` declaration names and keys. It holds `beside` too: each of a declared kind, its key holding at least one `at` part, and every `at` part at least one path, none empty. A component built against 1.8.0 or earlier has `opens_at` dropped, one built against 1.15.0 or earlier has its `with` dropped, and one built against 1.19.0 or earlier its `beside`.

#### Tones that count on the nav

Read since 1.9.0 (spec #2719, #2741). A kind whose items can wait for the reader, or fail, may say which tones of its state chip count on the nav entry of the page your custom role brings. Its `KindPaths` carries `nav_counts`, a list of tones its own `state` map draws:

```json
{"kind": "transfer",
 "state": [{"at": ["state"], "values": [{"value": "waiting", "tone": "warn"},
                                       {"value": "failed", "tone": "err"}]}],
 "nav_counts": ["warn", "err"]}
```

knobas counts the kind's live items in each tone from the mirror, per source, and shows the sum over the sources whose *Count on the navigation* switch is on: `warn` in amber and `err` in red, beside the page's entry. A reader's colour for a state word moves its items with the chip. Counting asks your adapter nothing: the counts are read again when a run or a refresh changed the source's items. An expired item does not count.

Only `warn` and `err` are drawn on the nav: another tone of the map (`info`, `ok`, `muted`) passes the checks and is never shown.

`contract::check_nav_counts` holds it at install (the *nav counts* rule) and in the battery, clause 32: a declared kind, each tone one its own state map draws, none twice. A component built against 1.8.0 or earlier has `nav_counts` dropped.

#### Items that can be read

Read since 1.21.0 (#3020, [ADR-0073](../../adr/0073-an-adapter-s-item-is-unread-until-opened-or-marked.md)). A kind whose failed items the reader works through may say in which tones of its state chip an item **can be read**. Its `KindPaths` carries `unread`, a list of tones its own `state` map draws:

```json
{"kind": "transfer",
 "state": [{"at": ["state"], "values": [{"value": "waiting", "tone": "warn"},
                                       {"value": "failed", "tone": "err"}]}],
 "nav_counts": ["warn", "err"],
 "unread": ["err"]}
```

An item whose chip draws such a tone, the reader's own colour for the word included, is unread until the reader opens it or marks it. The mark is knobas' own: your adapter is neither asked nor told, and nothing reaches your server. An item is unread again when the mirror takes it with another state word, or with another finished instant where the kind declares `expiry.finished`, so a process restarted that fails again is new. Declare `expiry.finished` where you can: without it, a restart that fails again between two syncs is missed.

The nav's count of such a tone counts the unread items. The tones you leave out count as before. A count of your rail follows the marks where it says so ([pages.md](../pages.md#a-count-the-reader-can-clear)).

`contract::check_unread` holds it at install (the *unread* rule) and in the battery, clause 58: a declared kind, each tone one its own state map draws, none twice. A component built against 1.20.0 or earlier has `unread` dropped.

### Mentions

The Inbox's *mentioned* item (since 1.8.0) comes from the accounts your adapter says a record mentions, and from nothing else: knobas reads no name out of a title, a body or a comment's text. Two places say it:

- each thread entry's `mentions`, in the `CommentPath` above. Such a mention is dated by the entry's `created`;
- the kind's own `mentions`, a `ListPath` like `reviewers`: the accounts the record mentions outside its thread, in its title, a ticket's description or a page's body. Such a mention is dated by the kind's `created` where the record has one, else by the item's own date. A kind with no thread puts every mention here; a page whose comments are part of its record does, and its date follows its discussion.

An account is spelled as `author` and `assignee` are, and matched whole and case-sensitively against the reader's configured usernames. Fill both from your source's own spelling of a mention (Jira's `[~name]`, Gitea's `@name`, Confluence's user link), and write each list on every record and entry, `[]` where nobody is mentioned. A kind that declares neither produces no mention.

A `LinkPath` (since 1.8.0) is where a record keeps the links its source records to other records: `{"at": PayloadPath, "outward": [PayloadPath], "inward": [PayloadPath], "relation": [PayloadPath], "label": [PayloadPath]}`. `at` leads to an array of objects, one per link; every other field is candidates inside one entry, the first non-blank string winning. `outward` is where the other end's key sits when this record is the link's subject (`A blocks B`, on `A`), `inward` where it sits when this record is its object (the same link, on `B`). The key is what the other end's entity id is made of, `<source>:<key>`, in this record's own source, as a parent's `key` is. `relation` is the link's type read from its subject, the relation the proposal carries, lowercased: write the same phrase on both ends of one link, or it is two relations. `label` is the type's name, which the proposal's reason quotes (`<source> already records this link (<label>)`); `link` where none reads. An entry with no other end or no relation is left out. Each link becomes a proposal the reader confirms or dismisses; a kind that declares no links proposes none.

```json
{"at": ["ties"], "outward": [["to", "ref"]], "inward": [["from", "ref"]],
 "relation": [["sort", "says"]], "label": [["sort", "named"]]}
```

### Prose stored as HTML

knobas draws a ticket's `description` and its comments as one of three markups, `text`, `markdown` or `jira_wiki`, and there is no fourth. A source that stores its prose as HTML converts it to Markdown as it syncs, with the SDK's `knobas_adapter_sdk::markdown::from_html`, writes the Markdown into the payload, and declares `markdown`:

```rust
let notes = knobas_adapter_sdk::markdown::from_html(&issue.description_html);
// payload: { "notes": notes, ... }; the kind: description: [["notes"]], markup: Markup::Markdown
```

The converter keeps headings, paragraphs, emphasis, struck text, links, images, lists (nested, numbered from their `start`, with task marks), inline code and code blocks (with a `language-` class's language), quotes, line breaks and simple tables, and escapes text that would read as Markdown. Its docs list what it drops: attributes but addresses and the few above, marks Markdown has no spelling for (their text stays), scripts and styles, a table's alignment and spans. It never fails: broken markup reads as the text it holds. It is pure and builds for `wasm32-wasip2`, so it runs inside your component.

The reader edits the Markdown knobas draws. On a write (an edit, a comment), knobas sends your adapter the Markdown the reader typed; turning it back into your source's HTML is your adapter's work ([writes.md](../writes.md#writing-what-the-reader-typed)). The SDK has no converter that way.

A `ProjectPath` is `{"at": PayloadPath, "key": [PayloadPath], "name": [PayloadPath]}`. `at` leads to an array of project objects, outermost first, ending in the item's own project. `key` and `name` are candidates inside each object; a project with no readable key is left out.

A `StatePath` is `{"at": PayloadPath, "values": [StateValue], "open"?: boolean, "text_at"?: PayloadPath}`. `at` leads to a string or a boolean, and the candidate matches only when `values` names that value; otherwise the next candidate is tried. A `StateValue` is `{"value": string or boolean, "tone"?: Tone, "text"?: string}`, matched exactly after trimming. A value with no tone still matches and draws a neutral chip. The chip's text is the value's `text`, else the string at `text_at`, else the value itself. `open: true` says the instance invents the words at this path, so the words the mirror has seen there are offered for a tone override.

```json
{"at": ["state"], "values": [
  {"value": "open", "tone": "info"},
  {"value": "closed", "tone": "muted"}
]}
```

The resolved chip is a `StateChip`, `{"text": string, "tone": Tone or null}`. A `Tone` is `ok` for done and good, `warn` for needs a look, `err` for failed, `info` for in motion or open, `muted` for over.

A `TriggerPath` is `{"at": PayloadPath, "values": [{"value": string, "trigger": Trigger}]}`, matched exactly after trimming.

A `WorklogPath` is `{"at": PayloadPath, "author": [PayloadPath], "seconds": [PayloadPath]}`. `at` leads to an array of entries; an entry whose author or whole number of seconds misses is left out.

An `AttachmentPath` is `{"at": PayloadPath, "id", "name", "mime", "size", "author", "created", "content", "thumbnail"}`, each but `at` a list of candidates inside one element. An element without a readable `id`, `name` or `content` is left out.

A kind with `"frame": "saved_view"` is a ticket view. Beside its declared paths, the frame reads fixed keys of the payload: `kind`, which is `board` or `filter`, `id`, `columns` as `[{"name", "statuses", "limit"}]`, `keys`, the tickets' keys in the source's order, and `query`.

Source: `crates/knobas-spi-types/src/payload.rs`; `needs_of` and `Shape` in `crates/knobas-source/src/role/data.rs`; `check_payload_paths` in `crates/knobas-source/src/contract.rs`; `crates/knobas-spi-types/src/tone.rs`.

### `roles`

The roles the adapter claims: which of the shell's surfaces it fills. A `RoleClaim` is `{"role": string, "reads": [string], "page": {"name": string, "state_keys": [string], "pace": string, "draws": [string]}}`; `reads` defaults to `[]` and names every read the role requires and whichever of its optional reads the adapter answers; `page` is optional and only a custom role's ([below](#a-custom-roles-page)). A surface reads the claim, never the adapter kind.

`role::check` holds each claim to its role's minimum at install and in the battery, clause 10. It checks kinds, paths and reads. It does not check writes; each write is declared on its own in `write_ops`.

#### The built-in roles

| Role | Kinds and the paths each must declare | Required reads | Optional reads | Writes it may offer |
|---|---|---|---|---|
| `code-host` | `repo`: none. `branch`: `parent` of kind `repo`, `commit`, `default_branch`. `pr`: `parent` of kind `repo`, `state`, `head`, `base`, `commit`, `reviewers`, `merged`. `commit`: `parent` of kind `repo`, `commit`. | `pull_request_diff`, `commit_diff`, `repository_tree`, `file_contents`, `line_threads`, `clone_urls` | none | `create_branch`, `create_pull_request`, `comment`, `approve`, `submit_review`, `merge_pull_request`, `edit_pull_request`, `update_pull_request_branch`, `delete_branch`, `commit_file`, `reply_to_thread`, `resolve_thread`, `request_reviewers` |
| `ticket-system` | `ticket`: `status_name`, `priority`, `assignee`, `issue_type`, `labels`, `parent`, `project_key`; `description` optional. Optional kind: the first emitted kind with `frame` `saved_view`, which must declare `source_query` and may declare `board_type`, `sub_query`, `sprint`, `view_kind`, `view_id`, `view_query`, `view_columns`, `view_keys`. | `reachable_transitions` | `translate_query`, `ticket_fields` | `transition`, `comment`, `create_ticket`, `log_work`, `edit_ticket` |
| `ci` | The first emitted kind with `frame` `pipeline`: `name`, `pipeline`. The first emitted kind with `frame` `run`: `pipeline`, `state`, `number`, `branch`, `started`, `finished`. | `run_log` | `pipeline_settings`, `older_runs`, `run_tests`, `test_history`, `run_artifacts`, `artifact_preview`, `artifact_bytes`, `download`, `run_chain` | `run_build`, `rerun_build`, `trigger_build`, `set_parameter` |
| `wiki` | `page`: `project_key`, `parent`. | `doc_content` | none | `create_page`, `update_page`, `comment` |
| `monitoring` | `monitor`: `status_name`, `response_time`. | none | none | `create_monitor`, `pause_monitor`, `resume_monitor` |

A path counts as declared when its list has at least one candidate; for `parent` of kind `repo`, at least one `ParentPath` whose `kind` is `repo`. A read is named by an identifier. Where the SPI has a method, the identifier is its name: `run_log`, `reachable_transitions`. The code-host reads are answered by the blocks of `view`, `doc_content` by the `docs` export, `ticket_fields` by the `tickets` export, and `clone_urls` by `clone_from`.

A `ticket-system` claim reads `ticket_fields` exactly when `write_ops` declares `edit_ticket`, and the component then exports `tickets` ([interface.md](interface.md#interface-tickets-exported-optional-since-160)).

`passwords` is a built-in role too ([ADR-0056](../../adr/0056-passwords-are-a-role-and-a-secret-never-rests.md)). An external adapter fills it under the `passwords` permission (since 1.8.0): install refuses a descriptor that claims it, or that carries the `passwords` field, from a manifest that does not ask for that permission, with `the adapter claims the passwords role, and its manifest does not ask for the passwords permission, without which knobas lets no adapter read a password`. A claim and a field that disagree fail the role checks first. The claim's one required read is `read_secret`, the [`passwords`](interface.md#interface-passwords-exported-optional-since-180) export.

An external adapter answers `artifact_bytes` with [`bytes.artifact-bytes`](interface.md#artifact-bytes), since 1.8.0.

On a source's first sync, knobas runs the same required paths against the emitted records. A path that misses there does not stop the sync, but the shell does not draw that role's surface for the source. An absent `parent` key is not a miss, since a ticket may have no parent; an absent `parent` of kind `repo` is. A claimed kind's `comments`, its `mentions`, its parents' `key` and its `links` are held the same way wherever they are declared: the thread's list, each entry's text, author, name, time and mentions list, the record's mentions list, the key inside a parent the record has, and the link list with each entry's other end (`outward` and `inward` together), relation and label. Its `address` and `status_text` are held for their shape only: a record without the key says nothing (a queued run has no status text yet), and one whose value is not a string is a miss. A saved-view kind's `view_kind`, `view_id`, `view_query`, `view_columns` and `view_keys` are held for their shape only the same way (e.g. a filter may omit columns). `config_projects` names a config key, not a path in a record, so no record holds it. Write each declared entry field on every entry (an empty `mentions` list as `[]`), since an entry object missing a key the others have, where none resolved it, is the misspelling the check looks for.

#### Custom roles

A source whose items fit no built-in role claims a custom role named `<adapter_kind>:<name>`, where `<adapter_kind>` is the descriptor's own and `<name>` is non-empty and holds only lowercase ASCII letters, digits and `-`. A custom role has no reads: its claim names none, and its view is the `view` read, which opens when one of its items is opened. It has no surface of its own unless it declares a page.

#### A custom role's page

Read since 1.9.0 (spec #2719, #2725, [ADR-0066](../../adr/0066-a-custom-role-may-have-a-page-which-its-adapter-composes-from-blocks.md)). A custom role's claim may carry `page`, whose `name` is what the page's nav entry is called:

```json
{"role": "harbour:desk", "reads": [], "page": {"name": "Desk", "state_keys": ["tab", "state", "q"], "pace": "5s", "draws": ["transfer"]}}
```

`state_keys` (optional, since spec #2719's #2729) names the keys of the page's view state: the open tab, the pills, the search, what is picked. knobas keeps the view state in the address and hands every read of the page only these keys ([`page-view`](interface.md#interface-page-views-exported-optional-since-190)), so a key the page does not name here never reaches the component. The values are the reader's; the component keeps nothing of them between two reads.

`pace` (optional, since spec #2719's #2742) is how often knobas reads the page again by itself while it is shown, by default for every source of the adapter: `"2s"`, `"5s"`, `"15s"`, `"1m"`, or `"press"` for only when the reader presses `R`. Name what the server can bear; knobas reads every 15 s where it is left out. The reader may choose another pace per source in the page's *Live* control. This is not the sync: a read of the page asks `page-view` for the address in front and nothing else.

`draws` (optional, since spec #2719's #2738) names the kinds whose records the page is drawn from before the source answers: every address of the page is handed the live records of these kinds of its source, newest first, at most 1,000 of each kind, as your sync emitted them ([`page-draw`](interface.md#interface-page-draws-exported-optional-since-190)). An address that shows an item is handed that item, its parent and its children first and none of the item's own kind besides them ([pages.md](../pages.md#items-handed-beside-an-address)). Left out, knobas draws nothing of the page from the mirror and an address never read waits for the source.

The page is a section of the nav, shared by every source of the adapter that fills the role. The install and update dialogs say that the adapter adds a page and name it, and the confirm covers it, as it covers the artifact the descriptor is read from. A page asks for no permission.

`role::check_pages` holds it at install (the *pages* rule, checked before the role claims, so a page's own fault is named) and in the battery, clause 29: a page sits on a claim of the adapter's own custom role, never on a built-in role or another adapter's; a role has one page, so a role claimed twice with a page each is refused for its pages; the name is not blank and at most 32 characters; each of `state_keys` is 1 to 32 lowercase letters, digits, `-` and `_`, named once, at most 16 of them; and each of `draws` is a kind of `entity_kinds`, named once. A component built against 1.8.0 or earlier has every claim's `page` dropped, and has no page.

#### Why a claim is refused

| Message | Cause |
|---|---|
| `role "<role>" is neither a built-in role (code-host, ticket-system, ci, wiki, monitoring, passwords) nor a custom role named "<adapter_kind>:<name>"` | An unknown role, or a custom role in another adapter's namespace or with a bad name. |
| `role "<role>" is claimed twice` | The same role twice in `roles`. |
| `role "<role>" needs kind "<kind>", which descriptor.entity_kinds does not declare` | A required kind is missing. For a frame-named kind the message names the frame. |
| `role "<role>" needs kind "<kind>" to declare the path <path>` | A required path has no candidate. |
| `role "<role>" needs the read "<read>", which its claim does not declare` | A required read is missing from `reads`. |
| `role "<role>" has no read "<read>"` | A read the role does not have, or any read on a custom role. |
| `role "<role>" reads "clone_urls", and descriptor.clone_from names no address to clone from` | `clone_urls` claimed with an empty `clone_from`. |
| `descriptor.clone_from names config key "<key>", which config_schema does not declare as a string` | A `{"config": key}` entry whose property is not `"type": "string"`. |
| `descriptor.clone_from names an address to clone from, and no "code-host" claim reads "clone_urls"` | `clone_from` without the claim. |
| `descriptor.write_ops declares "edit_ticket", and no "ticket-system" claim reads "ticket_fields": ...` | The write without the read. |
| `the "ticket-system" claim reads "ticket_fields", and descriptor.write_ops does not declare "edit_ticket": ...` | The read without the write. |

The first refusal found wins, in claim order. At install each is prefixed `the adapter's role claims are refused: `. A `wiki` claim from a component without `docs` is refused separately: `the adapter claims the wiki role, and its component exports no docs projection (knobas:adapter/docs, 1.5.0), so knobas could draw none of its pages`. A `passwords` claim without the permission is refused after the role checks, as [the built-in roles](#the-built-in-roles) say.

Source: `MINIMUMS`, `check`, `check_kind`, `is_custom` and `ClaimError` in `crates/knobas-source/src/role.rs`; `crates/knobas-source/src/role/data.rs`; `Refusal` and `check_passwords_permission` in `crates/knobas-wasm-host/src/manifest.rs`; ADR-0029.

### `source_actions`

The adapter's own ids for writes outside every role's vocabulary, such as `"add_label"`. Each is performed as a `WriteOp::SourceAction` with that `id`. The list is non-empty exactly when `write_ops` lists `source_action`. Each id is non-blank and declared once. The host refuses a source action whose id is not listed before it crosses. The battery, clause 11, holds all of these and asks the adapter to refuse an undeclared id with `Protocol`.

A source action's dialog is a view action whose `write_op` is `source_action` and whose fixed `values` hold the action's id under the key `id`; no dialog field may be named `id`. See [writes.md](../writes.md).

Source: `SourceDescriptor::source_actions`, `SOURCE_ACTION` and `SOURCE_ACTION_ID` in `crates/knobas-source/src/lib.rs`; `check_source_actions` in `crates/knobas-source/src/contract.rs`.

### `direct_actions`

The source actions that may be sent **directly**, at once and never queued, through `direct-action` (1.15.0): each `{"id": "test_lane_settings", "check": true}`, where `check` (left out when `false`) says it changes nothing at the source, as a form's *Test*. Each id is one of `source_actions`, named once: install refuses a list that breaks either (the **direct actions** rule). knobas calls `direct-action` only for an id listed here and refuses any other by name without a call. The battery, clause 47, holds these rules and sends `direct-action` every source action not listed, expecting `Protocol` with no status. A form's `test` must be listed as a check, and on a form with a `secret` field its `save` must be listed without `check`, `{"id": "save_lane_settings"}` (clause 46). A component that does not export `direct-action`, any built against 1.14.0 or earlier, has the list dropped. From 1.16.0 an entry may say `"only": true` (left out when `false`), **direct only**: the action is never queued, so a form whose `save` it is always sends it directly, whatever changed, the write queue refuses it, and no row, toolbar or block action may offer it; a direct-only action is no `check`, which install refuses too (the **direct actions** rule, clause 49). A component built against 1.15.0 or earlier has `only` dropped. See [interface.md](interface.md#interface-direct-actions-exported-optional-since-1150).

Source: `SourceDescriptor::direct_actions`, `SourceDescriptor::declares_direct` and `SourceDescriptor::direct_only` in `crates/knobas-source/src/lib.rs`; `DirectDecl`, `check` and `check_only` in `crates/knobas-source/src/direct.rs`; `check_direct_actions` in `crates/knobas-source/src/contract.rs`.

### `compares_read`

Read since 1.21.0 (#2966). The source actions whose *Save* you compare with the values it was read as, `["save_lane_settings"]`. Listing one is a promise: your `write` refuses a form's *Save* of it with `Moved` where your server holds a changed field as neither the value under `"knobas:read"` nor the one to store, and it checks every field the save carries. `WriteOp::moved_since_read` does that ([pages.md](../pages.md#save-queued)).

In return the write queue stops holding such a save on a change to the mirrored record. It holds it only where the item left the mirror, and your answer is the hold. So a save goes through although somebody changed another field of the entry, and *Send mine anyway* isn't held a second time once the mirror has caught up with the change the reader already agreed to overwrite. That covers only a save that carries `"knobas:read"` with a value for every field it sets; any other write of the action holds on the whole record, as every source action you don't list does.

**Don't list an action you don't compare.** knobas can't tell, and a change nobody was shown would be overwritten. `knobas_source::contract::refuses_a_moved_save(&source, save)` shows that you do, against a test instance ([testing.md](../testing.md#writes)).

Each id is one of `source_actions`, named once: install refuses a list that breaks either (the **compares read** rule), and the battery, clause 59, fails it. A component built against 1.20.0 or earlier has the list dropped.

Source: `SourceDescriptor::compares_read` and `WriteOp::projection` in `crates/knobas-source/src/lib.rs`; `check_compares_read` and `refuses_a_moved_save` in `crates/knobas-source/src/contract.rs`.

### `clone_from`

Which of an instance's typed addresses a repository is cloned from, in order of preference: `"base_url"`, or `{"config": "<key>"}` for the string the instance's config holds under a key. *Clone* appends the checked `owner/repo.git` to the first that ADR-0023's rules admit. It is non-empty exactly when a `code-host` claim reads `clone_urls`.

Source: `CloneFrom` in `crates/knobas-source/src/clone_urls.rs`; `check_clone_from` in `crates/knobas-source/src/role.rs`.

### `url_forms`

Other addresses the source serves an item's page under, beside its `web_url`, so a pasted address of any form opens the item. A `UrlForm` is `{"kind": string, "template": string, "fields": [PayloadPath]}`. `template` is the address after the source's base URL. `{}` stands for one value, which ends at the next `/`, `?`, `&` or `#` and is form-decoded before it is compared. `{*}` stands for the rest of the address, compared as written. `fields[i]` is where the payload holds the `i`-th placeholder's value.

The battery, clause 12, holds each form to `url_forms::check`:

- `kind` names an `entity_kinds` id;
- `template` starts with `/`, or is `{*}` alone;
- it has at least one placeholder, and exactly as many as `fields` has entries;
- `{*}` comes last;
- no two placeholders are adjacent;
- no field is the empty path.

Source: `crates/knobas-source/src/url_forms.rs`.

### `code_pages`

For a code host: where it serves the page of a repository, a file, a commit, a range and a pull request, after the instance's base URL. *Open in › Browser* and the `{url}` placeholder open these. It is an object with five templates; absent means *Browser* is not offered.

| Field | Placeholders it may carry | Gitea's |
|---|---|---|
| `repository` | `{repo}` | `/{repo}` |
| `file` | `{repo}`, `{ref}`, `{file}`, `{line}` | `/{repo}/src/{ref}/{file}#L{line}` |
| `commit` | `{repo}`, `{sha}` | `/{repo}/commit/{sha}` |
| `range` | `{repo}`, `{base}`, `{head}` | `/{repo}/compare/{base}...{head}` |
| `pull_request` | `{repo}`, `{base}`, `{head}`, `{pr}` | `/{repo}/pulls/{pr}` |

The battery, clause 14, holds each template to `code_pages::check`: it starts with `/`, closes every `{`, and carries only its page's placeholders.

Source: `crates/knobas-source/src/code_pages.rs`.

### `by_hand_by_default`

`true` makes a new source of this adapter sync only by hand until its settings say otherwise: the Add-source form starts it so. A password manager sets it, because each sync may write a line under the person's name in its audit log. Absent is `false`, a source that starts on a schedule.

### `passwords`

What a password source offers beyond the `passwords` role's minimum (`knobas_source::passwords::Offers`). It is present exactly when the descriptor claims that role, and install accepts both only from a manifest that asks for the `passwords` permission, as [the built-in roles](#the-built-in-roles) say. A source of an adapter the reader did not grant it has the claim and this field taken out of its descriptor.

```json
{"one_time_codes": true, "expiry": false, "usage_comments": false, "audit_log": true,
 "history": null, "attachments": false, "access_requests": false,
 "marks_protected_fields": false, "writes": ["edit_entry", "set_password"],
 "otp_formats": [{"id": "harbour_totp", "keeper": "The vault's own", "field": "totp",
                  "form": "The key in Base32, beside the entry"}]}
```

The two kinds, `password_entry` and `password_folder`, carry the role's fixed records (`EntryRecord`, `FolderRecord`) and nothing else; build them with `passwords::entry_item` and `passwords::folder_item`, and declare them with `passwords::kind_infos` and `passwords::payload_paths`. `one_time_codes` says the sync hands code keys through [`sink.otp-key`](interface.md#otp-key-funcentity-string-key-json); `otp_formats` says where the adapter finds a code's key, in the order it looks, and is declared exactly when `one_time_codes` is (`role::check` refuses one without the other, a format id given twice, and the id `unreadable`). Settings lists each place as a row of its *Where the one-time code keys are* table: `keeper`, `field` and `form` are its words, and the count beside them is how many entries' `otp.format` name its `id`. An entry's `otp.format` is one of these ids, or `unreadable` for a key the adapter could not read (the battery's clause 17). `writes` lists the direct writes [`passwords-write`](interface.md#passwords-write) performs, and the host refuses any other unsent. `attachments` goes with the claim's read `entry_attachments`: an entry lists its files in its record's `attachments`, and [`bytes.attachment-bytes`](interface.md#attachment-bytes) and the [`downloads`](interface.md#interface-downloads-exported-optional-since-110) target's attachment read and save them, each a secret call. History and access requests have no `Source` read for any source, built-in or external ([ADR-0056](../../adr/0056-passwords-are-a-role-and-a-secret-never-rests.md)): leave them off.

### `web_sign_in`

Read since 1.7.0. Where the source's own website shows its sign-in form. A source's site opens inside knobas, and a username and password the reader saved for it in Settings is typed into the site's form: on a press of *Fill sign-in*, and by itself once a page declared here has loaded on the source's own origin. The component never sees the saved sign-in; knobas types it in its own web view.

| Field | JSON | Default | Meaning |
|---|---|---|---|
| `paths` | array of string | `[]` | The sign-in page's path after the base URL: Gitea's is `"/user/login"`, Jira Data Center's `"/login.jsp"`. |
| `any_page` | boolean | `false` | The form can stand on any page of the site, as a single-page application's sign-in dialog does. knobas then looks for a sign-in form on each page of the source's origin that loads. |
| `uses_credential` | boolean | `false` | The site signs in with the source's own username and password, so knobas fills the form with them unless the reader saved another sign-in for the site or turned the fill off. It takes effect only for a source whose auth method is `UserPassword` and whose config has a non-blank `username`. |

```json
{"paths": ["/login"], "any_page": false}
```

`web_sign_in::check` holds it to these rules at load and in the battery, clause 16, and names the first one broken:

- it declares at least one path, or `any_page`: ``declares no sign-in path and not `any_page` ``;
- `uses_credential` needs declared paths and not `any_page`, so a form in other people's text never collects the credential;
- each path starts with `/`, holds no `?`, `#`, backslash, space or control character, has no `.` or `..` segment, and is declared once.

A component built against 1.6.0 or earlier has the key dropped, and its site offers *Fill sign-in* alone. Absent, the site offers the same.

Source: `crates/knobas-source/src/web_sign_in.rs`; `own_user` and `fill_from` in `crates/knobas-app/src/site.rs`; `WasmAdapter::declares_web_sign_in` in `crates/knobas-wasm-host/src/lib.rs`; [ADR-0050](../../adr/0050-a-sources-site-is-a-web-view-of-its-own-with-no-way-into-knobas.md).

### `mirror_listings`

Read since 1.8.0 (#2677). Which sections of a page are drawn from the records the mirror holds under the entity, and of which kind those records are, so a page opened for the first time shows its listing before the source answers, as a built-in's repository shows its branches. A built-in answers `Source::mirror_listing_kind` itself; an external adapter declares the answers here, and the host answers that method with them. The listing itself is drawn by the [`mirrors.mirror-listing`](interface.md#interface-mirrors-exported-optional-since-180) export.

| Field | JSON | Meaning |
|---|---|---|
| `kind` | string | The kind of the entity whose page shows the section. |
| `section` | string, optional | The section, as the view names it; left out, the view's default. |
| `holds` | string | The kind of the records under the entity the listing is drawn from: those whose declared `parent` in `payload_paths` names it. |

```json
[{"kind": "repo", "section": "branches", "holds": "branch"},
 {"kind": "repo", "section": "commits", "holds": "commit"}]
```

**knobas tells a listing by its section.** An entity id does not say its kind, so the host answers a section with the kind the entries naming it hold, for an entity of any kind; `mirror-listing` answers none for an entity whose kind lists no such section. Check the entity's kind there: an entity of another kind is handed the records of the held kind whose parent names it, and a listing drawn from them is drawn wrong. A listing of the view's default (`section` left out) is asked for every page of every kind that `mirror-view` draws nothing for, the first time it is opened.

`mirror::check` holds it to these rules at install (the *mirror listings* rule) and in the battery, clause 21, and names the first one broken: each `kind` and `holds` is one `entity_kinds` declares; no section is blank; no kind declares a section twice; no section holds two kinds. The battery also holds it to what `Source::mirror_listing_kind` answers for each record of a declared kind the sync emitted.

Declare it with the `mirrors` export; without the export the host answers none, and knobas asks for no listing. A component built against 1.7.0 or earlier has the key dropped.

Source: `MirrorListing`, `listing_kind` and `check` in `crates/knobas-source/src/mirror.rs`; `check_mirror_listings` in `crates/knobas-source/src/contract.rs`; `crates/knobas-wasm-host/src/family/code_reads/mirror.rs`.

### `web_links`

Read since 1.7.0. Where the source's own website shows one item of a kind, and its front page. knobas builds the address from the instance's typed base URL and a template declared here, never from a mirrored value, so a template cannot name another host.

| Field | JSON | Default | Meaning |
|---|---|---|---|
| `home` | string | absent | The front page after the base URL, when the base URL alone is not it. |
| `pages` | object, kind id to template | `{}` | The page of an item of that kind after the base URL, holding `{key}` once: the entity's key, percent-encoded so it cannot leave its place in the path or the query. |

```json
{"home": "/vault", "pages": {"entry": "/#/vault?itemId={key}"}}
```

`web_links::check` holds it to these rules at load and in the battery, clause 18, and names the first one broken:

- it declares a page or a home: `declares no page and no home`;
- each `pages` key is a kind `entity_kinds` declares;
- each template starts with a single `/`, holds no backslash, space or control character, and has no `.` or `..` segment before its query or fragment. A query and a fragment are allowed;
- each page template holds `{key}` exactly once and no other brace, and `home` holds no brace.

Today the only surface that reads it is the Secrets page's *Open web interface*, which no external adapter can fill. A component built against 1.6.0 or earlier has the key dropped, and its site opens at its base URL.

Source: `crates/knobas-source/src/web_links.rs`; `crates/knobas-app/src/passwords/web.rs`; `WasmAdapter::declares_web_links` in `crates/knobas-wasm-host/src/lib.rs`.

### `credential_spelling`

Read since 1.8.0 (#2662). How the source's server wants a token (`Pat`, `ApiToken`) spelled. Absent is `Authorization: Bearer <secret>`. One of:

| JSON | What the host sends |
|---|---|
| `{"scheme": "<word>"}` | `Authorization: <word> <secret>` |
| `{"basic": "<username>"}` | `Authorization: Basic` of `<username>:<secret>`; `""` is the empty username |
| `{"header": "<name>"}` | `<name>: <secret>` |
| `{"query": "<name>"}` | `<name>=<secret>` in the address's query, form-encoded |

`credential::check_descriptor` holds it to these rules at install (the *credential spelling* rule) and in the battery, clause 19, and names the first one broken:

- a scheme word is an HTTP token (letters, digits and ``!#$%&'*+-.^_`|~``) and not `Basic`, which takes a username: declare `basic`;
- a Basic username holds no `:` and no control character;
- a header name is an HTTP token and none the host or the transport sets: `Host`, `Content-Length`, `Content-Type`, `Transfer-Encoding`, `Connection`, `User-Agent`, `Accept-Encoding`. `Authorization` is allowed: the token with no scheme word;
- a query parameter's name is non-empty and only `A-Z a-z 0-9 - . _ ~`;
- `auth_methods` offers `Pat` or `ApiToken`: the spelling applies to nothing else.

An instance's descriptor may spell it otherwise than the template; the instance's wins, and one that breaks the rules refuses the build. A component built against 1.7.0 or earlier has the key dropped. More in [http.md](../http.md#where-the-server-wants-the-token).

Source: `crates/knobas-source/src/credential.rs`; `credential` in `crates/knobas-wasm-host/src/net.rs`.

### `undeclared_reasons`

Read since 1.8.0 (#2663). For a write op this instance does not declare, why, in words a person can act on, keyed by the op's identifier:

```json
{"comment": "Comments go in under an account: add one to this source's credential in Settings."}
```

A surface draws such a write disabled with the reason, and the refused-writes read refuses it with the reason without asking the component. The write queue refuses it at the button with `source "<id>" does not offer "<op>": <reason>`, and the flush words its refusal with the same reason, which the host reads from this key without calling the component. The Docs reader draws `comment`, `update_page` and `create_page` where the template gives a reason, so an instance that does declare it (an account set) offers it.

`contract::check_undeclared_reasons` holds it at install (the *undeclared reasons* rule) and in the battery, clause 20: each key is a write op the SPI knows, none is one `write_ops` declares, and no reason is blank. The battery also asks `undeclared_reason` for each and requires the same reason back, which an installed component meets by construction: the host answers it from this key. A component built against 1.7.0 or earlier has the key dropped.

Source: `check_undeclared_reasons` in `crates/knobas-source/src/contract.rs`; `LiveSources::refused` in `crates/knobas-app/src/sources/live.rs`; `submittable` in `crates/knobas-app/src/sources/write_queue.rs`.

### `search_aliases`

Read since 1.8.0. The short names `in:` and `source:` take for your adapter's sources, as `in:ji` takes the Jiras and `in:cf` Confluence. An alias names your adapter kind, so `in:<alias>` narrows a search to every enabled source of it, a second one added later included.

```json
["xw", "xwiki"]
```

Each alias is spelled as an instance id is: a lowercase ASCII letter, then lowercase letters, digits and `-`, at most 32 characters, so the search reads it as one token after `in:`. Each is listed once. Install refuses one that breaks this (`the adapter's descriptor breaks the search aliases rule (search_aliases): alias "…" …`), and so does the battery, clause 25.

How `in:<word>` resolves, first match winning:

1. a configured source whose id is the word;
2. one of knobas' own aliases (`ji`, `jira`, `gt`, `git`, `gitea`, `tc`, `ci`, `teamcity`, `cf`, `conf`, `wiki`, `confluence`, `nt`, `note`, `notes`, `local`, `as`, `asset`, `assets`, `infra`, `kuma`), to the sources of its adapter;
3. the adapter kind of a configured source, typed out in full;
4. an alias an installed adapter declares, to the sources of every adapter that declares it;
5. a unique prefix of a source's id or display name.

So an alias that is one of knobas' own is shadowed: it keeps its built-in meaning, even with no source of that adapter configured, and yours never answers. An alias that is the kind of a configured adapter is shadowed by that adapter's sources, from the day the reader adds its first source. Two installed adapters that list the same alias share it: `in:<alias>` narrows to the sources of both. Install refuses none of these, so a knobas release that adds an alias of its own never refuses an adapter a reader has; pick an alias that is not in the list above, nor another adapter's kind. A component built against 1.7.0 or earlier has the key dropped.

Source: `crates/knobas-source/src/search_aliases.rs`; `Vocabulary::resolve_source` in `crates/knobas-search/src/vocab.rs`.

### `tree_shape`

Read since 1.8.0 (#2675). Where a code host's records keep what the sync's tree pass plans from, so knobas stores each branch's tree after a run and a tree page opens without a request. A built-in answers `Source::tree_shape` with these as constants; an external adapter declares them here, and the host answers that method with them. Each path is a list of keys into the kind's stored payload, read as text.

| Field | JSON | Meaning |
|---|---|---|
| `repository` | string | The repository kind. |
| `default_branch` | array of string | Where a repository's record names its default branch. |
| `branch` | string | The branch kind. Its records name their repository through the kind's declared `parent` in `payload_paths`. |
| `branch_name` | array of string | Where a branch's record names the branch. |
| `branch_commit` | array of string | Where a branch's record names the commit at its head, a whole sha: a branch whose head moved since its tree was stored is read again. |
| `pull` | object, optional | The pull request kind: `kind`, `head` (where its record names the branch it is opened from), `state` and `open` (the state that is open). Such a branch's tree is read before the rest. |

```json
{"repository": "repo", "default_branch": ["default_branch"], "branch": "branch",
 "branch_name": ["name"], "branch_commit": ["head_sha"],
 "pull": {"kind": "pr", "head": ["head"], "state": ["state"], "open": "open"}}
```

`tree::check` holds it to these rules at install (the *tree shape* rule) and in the battery, clause 22, and names the first one broken: each kind it names is one `entity_kinds` declares; each path names at least one key and no blank one; `open` is not blank. The battery also holds it to what `Source::tree_shape` answers, and each path to landing on a string, or on nothing, on the records the sync emitted, and on a string on at least one record of each kind the corpus holds.

Declare it with the `trees.read-tree` export ([interface.md](interface.md#interface-trees-exported-optional-since-180)); without the export the pass asks the source for nothing. A component built against 1.7.0 or earlier has the key dropped, and knobas stores no tree of its repositories.

Source: `DeclaredTreeShape` and `check` in `crates/knobas-source/src/tree.rs`; `check_tree_shape` in `crates/knobas-source/src/contract.rs`; `crates/knobas-wasm-host/src/interned.rs`; `crates/knobas-sync/src/stored_trees.rs`.

### `tree_sections`

Read since 1.8.0 (#2676). How the trees of a kind's view name their sections by path, so a deep link to a file several folders down finds its section before any listing has named it. A built-in's are in the app's adapter table; an external adapter declares them here, and an entity's detail carries them to the shell, which builds an id only from these words. Only a prefetch: the section a listing names is the one the shell keeps.

| Field | JSON | Meaning |
|---|---|---|
| `kinds` | array of string | The kinds whose view draws the tree: a repository, a branch. |
| `dir` | string | What a folder's path follows in its section id: `files:` makes `files:src/lib`. |
| `file` | string | What a file's path follows in its section id: `file:` makes `file:src/lib.rs`. |

```json
{"kinds": ["repo", "branch"], "dir": "files:", "file": "file:"}
```

`view::check_tree_sections` holds it to these rules at install (the *tree sections* rule) and in the battery, clause 23, and names the first one broken: at least one kind, each declared in `entity_kinds` and named once; `dir` and `file` not blank and not the same. The battery also opens, for the first record of each kind whose view draws its tree's top, the first file and the first folder of that top by these spellings, and wants a `file` block of that path and a `tree` block. A component built against 1.7.0 or earlier has the key dropped, and a deep link to its files waits for a listing.

Source: `DeclaredTreeSections` and `check_tree_sections` in `crates/knobas-source/src/view.rs`; `check_tree_sections` in `crates/knobas-source/src/contract.rs`; `Registry::tree_sections` in `crates/knobas-app/src/sources/registry.rs`.

### `held_shape`

Read since 1.8.0 (#2679). Which section of which kind knobas holds between sessions, and where the kind's records keep what decides when to read it again: after each run, the sync's held-sections pass reads that section of every record the mirror holds open through `adapter.view`, the read a page makes, and holds the answer, so a page opened after a restart draws it at once and reads the source behind (ADR-0042). A built-in answers `Source::held_shape` with these as constants (Gitea: each open pull request's *Files*); an external adapter declares them here, and the host answers that method with them. Each path is a list of keys into the kind's stored payload, read as text.

| Field | JSON | Meaning |
|---|---|---|
| `kind` | string | The kind whose records' section is held. |
| `section` | string | The section of their view that is held. |
| `state` | array of string | Where a record names its state. |
| `open` | string | The state that is open: only an open record's section is held, and a record no longer open drops its row. |
| `base`, `head` | array of string | Where a record names the two commits the section stands at, each a whole sha (a pull request's merge base and head): the section is read again only when either moved, and never for a record that names none. |
| `count` | array of string, optional | Where a record counts what the section's threads are made of (a pull request's line comments): the section is read again when it moved too. Left out, it is read again for its commits alone. |

```json
{"kind": "pr", "section": "diff", "state": ["state"], "open": "open",
 "base": ["base_sha"], "head": ["head_sha"], "count": ["comments"]}
```

**The pass's limits are a built-in's.** It runs behind each run on the background lane, at most 200 requests in 45 s a run, the most recently updated record first. The host counts every request a component's read sends, each attempt the host makes, against those 200, as a built-in's client counts its own: a read that asked for many leaves the rest for the next run. An unchanged run sends nothing.

`held::check` holds it to these rules at install (the *held shape* rule) and in the battery, clause 26, and names the first one broken: its kind is one `entity_kinds` declares; `section` and `open` are not blank; each path names at least one key and no blank one. The battery also holds it to what `Source::held_shape` answers, and each path to landing on nothing or on what the pass reads as text on the records the sync emitted (a string; the count a string or a number), and on that on at least one record of the kind.

**A component that leaves it out.** A component that declares no `held_shape`, or is built against 1.7.0 or earlier (the key is dropped), has nothing held: `Source::held_shape` answers `None`, the pass asks it nothing, and a page waits on the source the first time it is opened in a session.

Source: `DeclaredHeldShape` and `check` in `crates/knobas-source/src/held.rs`; `check_held_shape` in `crates/knobas-source/src/contract.rs`; `crates/knobas-wasm-host/src/interned.rs`; `Tally` in `crates/knobas-http/src/counted.rs`; `crates/knobas-sync/src/held_sections.rs`; `crates/knobas-wasm-host/tests/it/held.rs`; `crates/knobas-app/tests/it/external_code_host.rs`.

## `SourceError`

Every fallible function answers a `source-error`, the WIT form of `knobas_source::SourceError`. The class is what the person sees, so classify the same failure the same way in `test-connection` and in `sync`. A failure that came from a response carries the HTTP status.

| Variant | Raise it when | What follows |
|---|---|---|
| `unauthorized(status)` | The credential was refused: `401` for a credential the source rejected, `403` for a request it refused. `none` when the adapter raised it without asking anyone, because there is no secret to send. | The UI offers *Re-enter*. |
| `unreachable(detail)` | The source did not answer, and nothing it did depends on that: a connect, DNS, TLS or timeout failure on a read; a write that never left. | A write that failed so goes again on the write queue's backoff ladder. Everywhere but the write queue, `unconfirmed` reads as this too. |
| `unconfirmed(fault)` | A write that may be applied only once reached the source, and no answer says whether it acted: a timeout after the request went out, a gateway's `502` or `504`, a connection closed without an answer. | Holds the write for a person to check, unless the op's delivery says a second arrival is harmless; then it retries. |
| `protocol(fault)` | Anything else: an answer knobas cannot make sense of, a refusal whose status is not about the credential, or the adapter's own fault, with `status` `none`. Also an undeclared write, an undeclared source action, `reachable-transitions` from a source with no workflow, and an unknown view section. | The call fails with the message. |
| `sink(detail)` | Never on its own account. Return the error `sink.item` gave, unchanged. | The sync fails with it, whatever `sync` returns. |
| `moved(moved)` | A write was made against a version of its target that the source no longer holds, so the source did not apply it. `base` is the version the source holds now, in its own spelling; `current` is the target's text at that version. | Holds the write with both. *Apply anyway* re-sends it against `base`. Never retried on its own. |

`fault` is `{status: option<u16>, message: string}`. The host raises `protocol` itself for everything it refuses or cannot decode, and for a component that traps or passes a limit. Writes and their errors are covered in [writes.md](../writes.md); mapping HTTP outcomes is in [http.md](../http.md).

Source: `SourceError` and `Source::test_connection` in `crates/knobas-source/src/lib.rs`; `convert::error` in `crates/knobas-wasm-host/src/convert.rs`.

## Instance ids

An instance id, and therefore `adapter_kind`, must match `[a-z][a-z0-9-]{0,31}` and must not be a namespace knobas keeps for its own entities: `note`, `ctx`, `asset`, `route` or `monitor`, compared ignoring case. The first violation is the message:

| Message | Cause |
|---|---|
| `an instance id must not be empty` | `""` |
| `an instance id must be at most 32 characters, this one is <n>` | too long |
| `an instance id must start with a lowercase letter, '<c>' does not` | `Jira`, `1jira`, `-jira` |
| `an instance id may hold only lowercase letters, digits and '-', '<c>' may not appear` | `jira_eu`, `jira:eu` |
| `"<id>" is a namespace knobas keeps for its own entities` | `note` |

The person chooses the instance id at *Add source*, and it is baked into every entity id the source writes, so it cannot be renamed.

Source: `validate_instance_id` in `crates/knobas-source/src/instance.rs`; `RESERVED_NAMESPACES` in `crates/knobas-spi-types/src/entity.rs`; `Manifest::parse` in `crates/knobas-wasm-host/src/manifest.rs`.
