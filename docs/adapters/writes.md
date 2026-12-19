# Writes

An adapter that changes things in its source declares each change it performs, and knobas offers exactly those. A write is queued, sent when the source answers, and read back once it lands. What your adapter answers decides each of those steps.

## Declaring

```rust
capabilities: vec![Capability::Write],
write_ops: vec!["comment".into(), "update_page".into(), "create_page".into()],
```

`write_ops` names `WriteOp` variants by their identifiers, in the order the action bar draws them. `Capability::Write` and a non-empty `write_ops` go together: one without the other fails battery clause 5. The full list of ops and their fields is in [reference/descriptor.md](reference/descriptor.md#write_ops). An op is one per operation, never per adapter: a reply on a page is `comment`, the same op as a reply on a ticket.

A role lists the writes it may offer. The wiki's are `create_page`, `update_page` and `comment`; each is optional and declared on its own.

A write outside every role's vocabulary is a **source action**: declare `source_action` in `write_ops`, your action ids in `source_actions`, and offer them from your `view` with the dialog fields they need. knobas queues it without knowing what it does and hands `WriteOp::SourceAction { entity, id, fields }` back to you. The fixture component's `book_repair` is the example (`crates/knobas-wasm-fixture/src/lib.rs`).

From 1.15.0 a source action you also declare in `direct_actions` can be sent directly, at once and never queued, through `direct_action`: a form's *Test*, a check that changes nothing, and a form's *Save* while the reader typed a secret, which no queue may hold. Nothing on this page about the queue applies to it: it is not retried, held or undone, and you check inside the action that its target hasn't moved ([pages.md](pages.md#form)).

A form's queued *Save* says what each changed field was read as, and the queue holds it wherever the item changed in the mirror, whichever field changed. From 1.21.0 list the action in `compares_read` if your `write` compares those values itself and answers `Moved`: the queue then leaves the hold to you ([descriptor.md](reference/descriptor.md#compares_read)).

## What the login may not write

`write_ops` says what the adapter can write, not what the reader's login may. A page your login may only read still draws *Edit section…* enabled, and the write fails when it is sent. From 1.8.0 say so first: `Adapter::refused_writes` gets the writes a surface would offer and answers the ones the login cannot make, each with a reason, and knobas draws those disabled with it.

```rust
fn refused_writes(&self, asks: &[WriteAsk]) -> Result<WithStanding<Vec<RefusedWrite>>, SourceError> {
    let refused = asks.iter()
        .filter(|ask| ask.op == "update_page" && !self.may_edit(&ask.entity))
        .map(|ask| RefusedWrite::of(ask, "This login may only read this page."))
        .collect();
    Ok(WithStanding::at(refused, Standing::Moving))
}
```

Find out with a read of what the login may do, or with a write the source refuses before it changes anything; requests of any method are allowed. `Standing::Moving` lets knobas show the answer from memory and ask again behind it. An adapter that leaves the method out refuses nothing. The rules are under [`refusals`](reference/interface.md#interface-refusals-exported-optional-since-180).

## What reaches `write`

Only declared ops. The write queue and the WASM host both check `SourceDescriptor::declares` before a call crosses into the component, and refuse anything else by name. Still refuse an undeclared op yourself with `SourceError::Protocol`; it is the defence behind theirs, and clause 5 calls `write` with every op you did not declare.

`write` runs with the same HTTP rules and deadline as `sync`. The target is an entity id of your own source, usually `entity`; `CreatePage` names its container `parent`.

```rust
fn write(&self, op: WriteOp) -> Result<WriteReceipt, SourceError> {
    match op {
        WriteOp::UpdatePage { entity, base_version, body } => self.update_page(&entity, base_version, &body),
        WriteOp::CreatePage { parent, title, body, .. } => self.create_page(&parent, &title, &body),
        WriteOp::Comment { entity, body } => self.comment(&entity, &body),
        other => Err(SourceError::protocol(format!("the xwiki adapter does not perform {}", other.identifier()))),
    }
}
```

## Receipts

Answer `WriteReceipt::none()` unless the write made something that reading the target back cannot identify:

- a create (`create_page`, `create_ticket`, …): `WriteReceipt::id(<key>)`, the **key** of the new item's entity id, without the source id. knobas reads `<source id>:<key>` back with a refresh.
- something inside an entity, such as a comment's id: `WriteReceipt::id(<its id>)`. knobas does not read it as an entity.

The XWiki adapter answers a new page's full name for `create_page` and the comment's number for `comment`.

## What your error means to the queue

| Answer | What the queue does |
|---|---|
| `Ok(receipt)` | the write landed; knobas refreshes the item, then runs the source |
| `Unreachable` | nothing happened; sent again on a backoff |
| `Unconfirmed` | it may have landed; held, and a person checks the source and sends it again or discards it |
| `Moved { base, current }` | the target changed since the write was made against it; held with both, so the reader compares and chooses |
| `Unauthorized` | the credential failed; the source needs a new one |
| `Protocol` | refused, with your message |

Two of these need care.

**Unconfirmed, not Unreachable, for a write that left.** Sending a comment twice posts it twice. Once the request is out, a timeout or a dropped connection is `Unconfirmed`. Only a connection that never opened is `Unreachable`. The SDK's client reads it so for every write ([http.md](http.md#errors-from-the-transport)).

**Moved, for an edit against an old version.** `UpdatePage { base_version }` is the version the reader's edit was made against, from your projection's `version`. Read the target's current version before writing. When it differs, answer `Moved { base: <the version the source holds now>, current: <its body at that version> }` and write nothing. *Apply anyway* re-sends the edit against `base`, so spell `base` the way `base_version` can be read back. The XWiki adapter compares XWiki's major version; its REST API has no conditional write, so a change landing between its read and its `PUT` is not caught.

## Many items at once

From 1.11.0 a reader can send one action to many items: the rows they pick in a table whose row action says `"bulk": true`, or the items an action names in `"items"`, such as *Recover all 12…* on a note ([pages.md](pages.md#writes)). Your `write` never sees a bulk. knobas queues one write for each item, each `WriteOp::SourceAction` naming that item in its `entity`, with the same `id` and the same fields, so write each as you would a single press. The writes go into the queue in one command, all or none, in the table's order or in the order `items` names them. After that each is its own write: sent, retried, held and read back on its own, so one item's `Unconfirmed`, or an item that changed after the writes were queued, holds that write alone.

A bulk always asks, even for a reader who turned *Ask before every write* off. knobas says the action, the count and your source in its own sentence, then your action's `confirm`. Word a `confirm` so it reads after that sentence. A `confirm` that names its row is said once for each row, up to three.

## Followed until it rests

A write's item is read back once after the write lands. An item still moving then, such as a transfer you just retried, would show its read-back state until the next sync. knobas follows it instead: it refreshes the item again until it comes to rest, whether or not a page shows it. You declare two things for that, both on the kind:

- **Where it rests.** A run kind (`frame` `run`) rests once it has a `finished` instant. Any other kind rests in the states its `expiry.rest` names ([reference/descriptor.md](reference/descriptor.md#a-kind-whose-items-expire)). That is the same declaration expiry reads, so a state you declare resting also makes the items in it expire after their keep time. A kind with neither is read back once and not followed.
- **That knobas may read it by id.** `Capability::Refresh`, the kind's `refreshes: true`, and a `refresh` that answers the item. A refresh that answers `NotOffered` ends the follow at its first read.

The item followed is the one the write was read back by: the write's `entity`, or your receipt's id. It is refreshed every 2 s for the first 30 s, every 5 s up to 5 minutes, and every 15 s after. A read that finds it as the mirror already holds it changes nothing. The follow ends when the item rests, when your refresh answers it gone, 2 hours after the read-back, after 5 failed reads in a row, when its source is turned off or removed, or when knobas quits. It does not resume after a restart. At most 5 items of one source are followed at once, runs included, and a newer write's follow stops the oldest. So after a bulk of 50, the last 5 writes to land are followed, and the rest catch up through the watch while their page is shown and through the sync otherwise.

Three traps:

- **A state your map does not name, or no state at the path, never rests.** Such an item is followed to the 2 hour end. Install's expiry check holds the declared values to your state map, and the first sync checks the finished path, but nothing checks the state path on real records.
- **A state that stops without ending is followed.** A *Pause* leaves its item paused, which is not resting, so it is followed until something else ends it. Unchanged reads cost one refresh each and draw nothing. Do not declare such a state resting to stop that: resting says the item has ended, and the item would expire.
- **A run follows the run rule alone.** A run kind is followed until its `finished` instant, whatever resting states it also declares.

The local check prints a line for each kind a write is followed on, with the end it is followed to ([testing.md](testing.md#static-what-install-checks)). Read it once after you declare `expiry` or `refreshes`: a kind you expected and do not see is not refreshed by id, or declares neither a run's frame nor `expiry`.

## Writing what the reader typed

A reader types plain text, and your source stores markup. Escape the text so nothing typed is read as markup: the XWiki adapter's `markup::escape` puts `~` before every character pair that starts XWiki 2.1 markup (`**`, `//`, `[[`, `{{`, …) and before a line-start `*`, `=` or `|`, and a test holds that typed text round-trips through the markup back to the same text. A docs source's section edits and new page bodies come through the docs writes, which [docs-sources.md](docs-sources.md#the-docs-writes) covers.

A ticket system that stores HTML and declares `markdown` (its sync converts with `knobas_adapter_sdk::markdown::from_html`, [reference/descriptor.md](reference/descriptor.md#prose-stored-as-html)) is drawn as Markdown, and the reader edits that Markdown. What reaches your `write` is the Markdown the reader typed, and turning it back into your source's HTML is your adapter's work: the SDK converts one way only.

## Testing writes

The contract battery never performs a write you declare, because it runs against your real instance. Test them yourself, end to end, against a test instance: the XWiki adapter's `cargo run -p check -- writes` creates a page, edits a section, sends a stale edit and expects `Moved`, adds a comment, and reads all of it back through a refresh. [testing.md](testing.md).
