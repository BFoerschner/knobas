# Keeping values between calls, and finishing work behind an answer

Every call into your component runs in a fresh instance, so a value your code computes is gone when the call returns. From interface 1.8.0 the host keeps a small store of named values for each source, the **kept memory**. Use it for what you would otherwise ask the server on every call: a session's cookie or token, the server's version, a lookup table that changes once a day.

Who the login is may be kept too, but only as the name you compare answers with, never as proof of who answered. Knobas' credential is not the only thing that changes who the server serves: a password changed in the product, a disabled account or a captcha lockout leave the credential, and so the store, as they were. Some servers then answer as the guest, with `200` and less in it. So every answer you act on, and every listing you diff for deletions above all, must itself show it was served as the configured login ([sync.md](sync.md#deletions-on-an-incremental-run)). An answer served as anyone else is a failed call: forget the kept login and raise `SourceError::Unauthorized`.

The who-am-I answer is an answer too, so check it before you keep it. Where the source's config or account names the login, compare with that, and you need not keep the login at all. Where the credential is a token alone, refuse a guest's or an anonymous answer (Confluence answers `"type":"anonymous"`) rather than keep it: a guest's name, once kept, matches every later guest answer.

```rust
use knobas_adapter_sdk::memory;

fn who_am_i(base_url: &str) -> Result<String, SourceError> {
    if let Some(who) = memory::get_text("who-am-i") {
        return Ok(who);
    }
    let who = fetch_current_user(base_url)?;
    // Never keep the guest's name: every guest answer would then match it.
    if is_guest(&who) {
        return Err(SourceError::Unauthorized { status: None });
    }
    // A refusal only costs the next call a request; don't fail this one for it.
    let _ = memory::set_text("who-am-i", &who);
    Ok(who)
}

fn list_pages(base_url: &str) -> Result<Vec<String>, SourceError> {
    let who = who_am_i(base_url)?;
    let answer = get(&format!("{base_url}/pages"))?;
    // Held on every answer, not once: the kept name proves nothing.
    if answer.header("XWiki-User") != Some(who.as_str()) {
        memory::remove("who-am-i");
        return Err(SourceError::Unauthorized { status: None });
    }
    decode(&answer)
}
```

The functions are in [reference/interface.md](reference/interface.md#interface-memory-imported-since-180). The XWiki adapter's v0.2.1 is the worked example: v0.2.0 kept the login and trusted it, and a password changed in XWiki alone got its sync served as the guest, which handed every page the guest may not see over as deleted. v0.2.1 holds every listing to the user XWiki says it served (the `XWiki-User` header). The fixture's `who_am_i` and `listing` in `crates/knobas-wasm-fixture/src/family/memory.rs` do the same, and `crates/knobas-wasm-host/tests/it/memory.rs` is the witness.

## What the host promises

- **One store per source.** Two sources of your adapter never see each other's values. A sync, a write and a refresh of the same source share one store, though each runs in instances of its own.
- **Calls running at once share it.** A value one call sets, a call already running reads at its next `get`. There is no lock and no compare-and-set: two calls that both miss will both fetch, and the later `set` wins. Keep values that are safe to fetch twice.
- **It is bounded.** The bytes of every name and value together stay under the manifest's `limits.kept_kib` (1024 KiB by default, 65536 at most). The reader sees the bound at install. A `set` past it returns an error and keeps nothing.
- **No permission.** Every component built against 1.8.0 can use it.

## When it is gone

The store lives in knobas' memory and is never written to disk or to a backup. It starts empty:

- when knobas starts;
- when the source is built again with another base URL, config or credential (the reader edited the source, or entered a new secret);
- when the reader switches one of the adapter's permissions;
- when the adapter is updated or removed.

A call that was running while its source was rebuilt reads nothing more from the old store, and its `set` returns an error. So treat every `get` as allowed to miss, and keep only what you can fetch again.

## What to keep, and for how long

| Keep | For how long |
|---|---|
| The server's version | until the store drops it: it changes with the base URL, and a change to it empties the store |
| Who the login is, the account's id | until an answer names someone else: then remove it and fail the call as `Unauthorized`. It is what you compare each answer with, never a reason to skip the comparison: a password changed in the product or a locked account changes who answers while the store keeps the old name |
| A session cookie or token from a sign-in | until it expires: keep the expiry beside it (`session-expires`) and sign in again past it, or when a request with it answers 401 |
| A list that changes rarely (a project's fields, a wiki's spaces) | a bounded time: keep when you fetched it, and fetch again once it is older than you can stand to be wrong |
| Something a later call is likely to ask for | until it is read, then `remove` it, so the store does not fill with what nobody asks for |

Do not keep:

- **What the mirror already holds.** A synced item is knobas' to keep. The kept memory is for what the server answers about itself and the session, not a second copy of its records.
- **Anything you cannot fetch again.** The store is gone at the next start.
- **The reader's secret.** The host attaches the credential itself ([http.md](http.md)). A session a sign-in handed you is fine: it lives no longer than knobas runs.
- **A protected value.** A password, a one-time-code key or an attachment's bytes that `read-secret` or `passwords-write` handled is held by knobas for at most 30 seconds and written to no cache ([ADR-0056](../adr/0056-passwords-are-a-role-and-a-secret-never-rests.md)). The kept memory stays writable during those calls, so a password manager can keep its session there, but a protected value never goes into it: keep the session, never what it read.

Names are yours. Prefix them by what they hold (`session:`, `fields:<project>`), so a `remove` of one kind cannot take another.

## Finishing work behind an answer

A built-in can answer a page and keep reading behind it: Gitea fetches a pull request's diffs after the page drew, so a press on a changed file shows at once. A component does it with a **note**. During a call, leave one with `follow_up::leave`; after the call has answered, the host calls your `Adapter::follow_up` with it in a fresh instance. Have it put what it reads in the kept memory, and have the call that later wants it look there first.

```rust
use knobas_adapter_sdk::{follow_up, memory};

fn view(&self, entity: &str, section: Option<&str>) -> Result<Option<SourceView>, SourceError> {
    let pr = self.pull_request(entity)?;
    for file in &pr.files {
        follow_up::leave(&format!("diff:{}:{}", pr.number, file.path));
    }
    Ok(Some(self.draw(&pr)))
}

fn follow_up(&self, note: &str) -> Result<(), SourceError> {
    let Some(rest) = note.strip_prefix("diff:") else { return Ok(()) };
    if memory::get(note).is_some() {
        return Ok(()); // an earlier follow-up got it
    }
    let diff = self.fetch_diff(rest)?;
    memory::set_text(note, &diff).map_err(SourceError::protocol)
}
```

The fixture's `"behind"` view and its follow-up in `crates/knobas-wasm-fixture/src/family/follow_up.rs` are the tested version.

What the host holds a follow-up to:

- **The usual limits.** The adapter's deadline and memory cap, as any call. Its requests wait in the background lane, behind the reader's own.
- **Nobody waits.** The call that left the note has answered already. A follow-up that fails is a line in the source's log, never a failed read: the read that wanted its result asks the server itself.
- **A cap.** A follow-up may leave notes of its own, at most three deep, and one call of the source leads to at most 16 follow-ups in all. A note past the cap is dropped, `leave` answers `false`, and the log says why.
- **Dropped with the source.** A follow-up still pending or running when the source is built again, or the adapter is updated or removed, is dropped with the kept memory it would have written to.

A note is text up to 64 KiB. Make it name the work, not carry it: a path or an id, and let the follow-up fetch.
