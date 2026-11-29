# Signing in your own way

Most servers take a token on every request, and the host attaches it for you, spelled where the server wants it ([http.md](http.md#where-the-server-wants-the-token)). Your component never sees it. Some servers have no token to attach. You sign in with a username and a password, get a pass back (a bearer token, a session id), and send that on the next requests. Pleasant Password Server works like this, and Uptime Kuma keeps a session after the sign-in ([below](#a-session-over-long-polling)). The host cannot build that request for you: from interface 1.8.0 your component builds it, with the reader's permission to see the credential ([ADR-0065](../adr/0065-an-external-adapter-does-what-a-built-in-can-under-permissions-the-reader-grants.md), *Credentials without the permission*).

## Ask for the permission

The manifest asks for `credential`, with the sentence the reader sees on what stops working without it ([release.md](release.md#permissions)):

```json
"permissions": [
  { "id": "credential", "required": true, "without": "Nothing syncs: the server takes no token, only a sign-in." }
]
```

The install dialog tells the reader, in plain words, that the adapter sees the password or token they give each of its sources, and the account beside it, so it can sign in by itself. The choice covers every source of the adapter.

## Take the credential and sign in

`credential::reveal()` hands you the source's secret and its account when the adapter holds the permission. Keep the pass in the kept memory ([memory.md](memory.md)), so the next call does not sign in again, and send it as your own `Authorization`:

```rust
use knobas_adapter_sdk::{credential, memory, SourceError};

fn pass(base_url: &str) -> Result<String, SourceError> {
    if let Some(pass) = memory::get_text("pass") {
        return Ok(pass);
    }
    // Without the permission this is the host's refusal, a sentence: show it.
    let handed = credential::reveal().map_err(SourceError::protocol)?;
    let account = handed
        .account
        .ok_or_else(|| SourceError::protocol("add an account to this source's credential"))?;
    let pass = password_grant(&format!("{base_url}/oauth/token"), &account.username, &account.password)?;
    let _ = memory::set_text("pass", &pass);
    Ok(pass)
}

// Then, on every request: `Authorization: Bearer <pass>`.
```

The fixture does exactly this: `signed_in` in `crates/knobas-wasm-fixture/src/family/credentials.rs` posts a form-encoded password grant, reads `access_token` from the answer, keeps it under `"pass"` and fetches with it; `crates/knobas-wasm-host/tests/it/credentials.rs` is the witness.

Where the reader keeps the username and password depends on your descriptor. Declare `accepts_account` and Settings offers an account (a username and a password) beside the source's secret; the secret can then stay a token for the requests the host signs. With `UserPassword` the secret is the password and the username is in the config.

A pass expires. When the server answers `401` with a kept pass, remove it (`memory::remove("pass")`), sign in once more and try again; a second `401` is the reader's credential, so raise `SourceError::Unauthorized`. The kept memory is dropped whenever the reader edits the source's credential, so a new password never meets an old pass.

Not every server answers a dead pass or session with a `401`. Some serve the request as the guest instead, with `200` and only what a guest may see: XWiki does, and Jira does for a revoked token on a search. A password changed in the product leaves knobas' credential and the kept memory as they were, so a kept pass can die without the reader editing anything. Check who answered on the answer itself, not only its status: an answer that does not name the configured login is the credential's fault ([http.md](http.md#checking-who-you-are)).

## A session over long polling

Some servers keep a session instead of handing out a pass. Uptime Kuma's speaks socket.io, whose client falls back to HTTP long polling and never needs a websocket: your component can speak it over plain requests. The sandbox grants no socket and no websocket, so polling is the transport.

1. `GET <server>/socket.io/?EIO=4&transport=polling` opens a session. The answer is `0` and a JSON object; keep its `sid`, which goes in the query of every later request (`&sid=<sid>`). Ignore its `upgrades`.
2. `POST 40` (body `text/plain`) joins the default namespace.
3. `GET` polls. The server holds each poll until it has something to say, or until its `pingInterval` (Kuma's is 25 s) passes, and answers `2`, a ping: `POST 3` back and poll again. A payload can hold several packets, separated by the byte `0x1e`. Wait for `42["loginRequired"]`.
4. `POST 42<n>["login",{"username":"…","password":"…","token":""}]` with the account `credential::reveal()` hands you, and poll until the ack `43<n>[{"ok":true,…}]`. `"ok":false` is the reader's credential: `SourceError::Unauthorized`.
5. Every write is an event with the next ack id, `42<n+1>[...]`, and its ack. Skip the other packets the server pushes meanwhile.

Keep the session, its `sid` and the next ack id, in the kept memory under a name of your own, so the next call skips steps 1 to 4. A server that no longer knows a session answers `400` (`Session ID unknown`): it restarted, or its ping timeout passed between your calls, since nobody answers its pings while no call runs. Remove the kept session, sign in once more and try again, once. Only when the write's own `POST` was refused: a `400` on a poll after it means the server took the write and then dropped the session, and the write may have been acted on, so fail it rather than send it twice. The kept memory is dropped when the reader edits the credential, so a new password never meets an old session. A password changed in the product is not such an edit: a server that answers the dead session as the guest, with `200`, gives no status to go by, so check who answered as above.

A held poll is no problem for the host: a request is answered for up to 30 s before its head, and the call's deadline does not count the time you wait on it ([http.md](http.md#pacing-and-time)). Do not ask for a first-byte timeout under the server's ping interval.

The fixture does this: `crates/knobas-wasm-fixture/src/long_poll.rs` books a repair through such a session, and `crates/knobas-wasm-host/tests/it/long_poll.rs`, against a listener that answers as Kuma's server does, is the witness.

## What the host still does

- **Your `Authorization` stays.** On a request to the source's own address that carries an `Authorization` you set, the host leaves it and attaches nothing of its own. A request without one gets the host's credential as before. Without the permission, your `Authorization` is removed, whatever you set.
- **The allowlist decides.** The manifest's hosts are the only places any request goes. Holding the credential widens nothing.
- **The redactor still runs.** Every spelling of the secret, and the account's password, is taken out of what the source's address answers, out of your log lines and out of the errors you return. Never log the credential: a line that holds it reaches the reader's log as `[redacted]`.
- **No disk.** The pass lives in the kept memory, in knobas' memory only, gone when knobas quits.

## Without the permission

`reveal()` returns an error, `this adapter does not hold the "credential" permission, ...`, and never an empty credential. `credential::facts()` still answers whether a secret and an account are set, and by which method, revealing none of it.

When the manifest marks the permission optional and the reader goes without it, offer less and say why. Ask `permissions::holds(permissions::CREDENTIAL)` in `descriptor`, declare no write you cannot sign in for, and give each its reason in [`undeclared_reasons`](reference/descriptor.md#undeclared_reasons): the app draws those writes disabled with your words, and the write queue refuses them in your words. The fixture's `gate` does this.

```rust
use knobas_adapter_sdk::permissions::{holds, CREDENTIAL};

if !holds(CREDENTIAL) {
    for op in descriptor.write_ops.drain(..) {
        descriptor.undeclared_reasons.insert(op, "Allow this adapter to see your account in Settings to write.".into());
    }
    descriptor.capabilities.retain(|c| *c != Capability::Write);
    descriptor.source_actions.clear();
}
```

The same works for a write you offer only with an account set: ask `credential::facts().account`.

Source: `credential::Host` in `crates/knobas-wasm-host/src/family/credentials.rs`; `attach` in `crates/knobas-wasm-host/src/net.rs`; `knobas_adapter_sdk::credential`; [reference/interface.md](reference/interface.md#interface-credential-imported-since-180).
