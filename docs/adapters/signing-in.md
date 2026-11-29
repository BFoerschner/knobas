# Signing in your own way

Most servers take a token on every request, and the host attaches it for you, spelled where the server wants it ([http.md](http.md#where-the-server-wants-the-token)). Your component never sees it. Some servers have no token to attach. You sign in with a username and a password, get a pass back (a bearer token, a session id), and send that on the next requests. Pleasant Password Server and Uptime Kuma both work like this. The host cannot build that request for you: from interface 1.8.0 your component builds it, with the reader's permission to see the credential ([ADR-0065](../adr/0065-an-external-adapter-does-what-a-built-in-can-under-permissions-the-reader-grants.md), *Credentials without the permission*).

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
