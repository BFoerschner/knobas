# HTTP

An external adapter's one way out is `wasi:http` 0.2's outgoing handler. There is no socket, no DNS of its own and no file system. The host decides, request by request, whether a request leaves, what it carries and how fast it goes. This page says what the host does, so the adapter does not do it twice or fight it.

Source: the module docs of `crates/knobas-wasm-host/src/net.rs`, `allow.rs` and `redact.rs`, and of the SDK's client, `crates/knobas-adapter-sdk/src/http/`.

## The SDK's client

Send your requests with `knobas_adapter_sdk::http` (from SDK 1.8.0). It does what the rest of this page says a component should do, and reads every answer as the built-in adapters' client does, so you write no client and no error mapping of your own:

```rust
use knobas_adapter_sdk::http::Client;

let client = Client::new(&instance.base_url);
let memos: Vec<Memo> = client.get_json("/memos.json")?;                 // GET, JSON decoded
let page = client.send(client.get("/search").query(&[("q", "tide")]))?;  // any request
client.send(client.post("/memos").json(&memo))?;                       // a write
let gone = matches!(client.send(client.get("/memos/7")), Err(e) if e.status() == Some(404));
```

| What | What the client does |
|---|---|
| A path | joined to the base URL with one slash, a prefix in the base URL kept; an absolute URL is sent as it is |
| A redirect | a read (`GET`, `HEAD`) follows it, up to 10, relative or not; your own `Authorization` is not carried to another origin. A write is never redirected: a `3xx` to a write is `Protocol` with that status, naming where it pointed |
| A body | capped at 32 MiB (`Client::with_max_body`). Past it the read fails, `Protocol` naming the cap |
| A status | `2xx` is an answer; 401 and 403 are `Unauthorized` with the status; every other is `Protocol` with the status and the body's first 400 bytes. `Client::exchange` hands back any status instead, for a caller that reads one itself. `with_body_message` lifts a server's error envelope into the message; `with_forbidden_reading` reads a 403 that refuses the request rather than the token as `Protocol` |
| No answer | as [Errors from the transport](#errors-from-the-transport) says, the unconfirmed write included |
| Headers | `Accept: application/json` unless you set one; a `Content-Length` for a body and for every write |
| Several requests | `Client::send_all` hands them all over before it waits on any, and answers each in the order given: one's failure does not lose the others' answers. [sync.md](sync.md#several-requests-at-once) |
| A listing a page at a time | `http::walk`: `PageNumber` (`page` and a limit), `Offset` (`startAt` and a total) and `NextLink` (the server's own link), the built-ins' end rules (a short page is not the end, an empty one is) and a cap on pages |

It retries nothing and paces nothing: the host does both, below. Off `wasm32-wasip2`, where `cargo test` runs, every request fails as `Unreachable`, so test your pure code there and the requests through knobas ([testing.md](testing.md)).

## Which hosts a request may reach

The manifest's `hosts` list is the allowlist. Each entry is one of:

- **a template**, the whole entry `{key}`: the value of `base_url` (the source's address) or of a property the descriptor's `config_schema` declares. A URL value allows its own scheme, host and port; a bare host allows `http` and `https` on the default ports.
- **a fixed host**, `api.example.com` or `api.example.com:8443`: that host on that port, or on the scheme's default port.

No paths, no wildcards, no `user@`, no template inside a longer entry. Matching is on the resolved host after URL parsing, never on text: `api.example.com` does not allow `api.example.com.evil.test`. A template that resolves to nothing usable allows nothing.

A request to any other host fails with `connection-refused` before a socket opens. The host also refuses a fixed **name** whose addresses are not public (loopback, private ranges), on every connection, so the owner of a declared domain cannot point it at the reader's machine. A template's value is one the reader typed, so `{base_url}` may be `http://127.0.0.1:8099`.

Most adapters need `["{base_url}"]` and nothing else. The reader sees the resolved list before confirming an install.

## The credential

Without the `credential` permission ([signing-in.md](signing-in.md)), the component never sees the secret. The host attaches it to every request whose origin (scheme, host and port) is the source's address, and to no other:

| `auth_methods` entry the reader picked | What the host sends |
|---|---|
| `Pat`, `ApiToken` | `Authorization: Bearer <secret>` |
| `UserPassword` | `Authorization: Basic`, from the config's `username` and the secret |
| `OAuth` | nothing: the source fails to build |

An `Authorization` header the component set on such a request is removed, unless the adapter holds the `credential` permission: then it stays and the host attaches nothing of its own ([signing-in.md](signing-in.md#what-the-host-still-does)). A `UserPassword` source whose config has no `username` fails to build, so declare `username` in `config_schema` when you offer that method.

### Where the server wants the token

A server that wants a token somewhere other than `Authorization: Bearer` says so in the descriptor's `credential_spelling` (from 1.8.0, [descriptor.md](reference/descriptor.md#credential_spelling)). The host attaches the token that way instead, still only to the source's own origin, and without the `credential` permission the component still never sees it:

| `credential_spelling` | What the host sends |
|---|---|
| absent | `Authorization: Bearer <secret>` |
| `{"scheme": "Token"}` | `Authorization: Token <secret>`: another scheme word |
| `{"basic": "api"}` | `Authorization: Basic` of `api:<secret>`: a given username and the token as the password |
| `{"basic": ""}` | `Authorization: Basic` of `:<secret>`: an empty username |
| `{"header": "X-Api-Key"}` | `X-Api-Key: <secret>`: a header of the server's own name, in place of one the component set |
| `{"query": "api_key"}` | `?api_key=<secret>` on the address, form-encoded, in place of a parameter of that name the component set; the component's other parameters stay as it wrote them |

The spelling applies to `Pat` and `ApiToken`. `UserPassword` is always `Basic` with the config's `username`. Without the `credential` permission, a component's own `Authorization` is removed whatever the spelling. The redactor covers every spelling: a server that echoes the address it was asked for hands the component `?api_key=[redacted]`, and the host's log lines never print a request's address. Install refuses a spelling that breaks its rules (the *credential spelling* rule), and a component built against 1.7.0 or earlier has its spelling dropped: its token goes as `Bearer`.

A server with no token to attach, where you sign in with a username and a password and get a pass back, is [signing-in.md](signing-in.md)'s.

## What comes back

- **Redacted.** Every response from the source's address reaches the component with each spelling of the secret replaced by `[redacted]`, in the body and in the headers, and a header holding one dropped whole. A server that echoes the request cannot hand the secret back. The replacement is textual: when the battery's test server for the [quickstart](quickstart.md) used the token `t`, every `t` in its JSON became `[redacted]` and no memo decoded. Use realistic secrets in tests.
- **Decoded.** The component's `Accept-Encoding` is dropped from requests to the source's address, so the body arrives uncompressed and the redactor can read it.
- **No redirects followed by the host.** A `3xx` reaches the component as it is; the SDK's client follows a read's, and each hop is held to the allowlist like any other request. XWiki answers an unauthenticated `bin/` URL with a `302` to its login page: that is an answer to classify, not a page to fetch, so read it with `Client::exchange`.
- **No cookies kept.** Each request stands alone, so a product that needs a session cookie needs the adapter to carry it between requests within one call.

## Pacing and time

Requests to the source's address wait on the instance's own quota, shared with every built-in client and every other source for the same origin; where they ask for different rates, the stricter governs. A naive adapter that pages as fast as it can sends no more than a built-in one would. Requests to other declared hosts are not paced. A `Retry-After` is yours to read and honour.

The rate comes from the same place as a built-in's, two config keys, `rate_per_sec` and `rate_burst`:

1. **The reader's setting** for the source, which its page in Settings offers as *Requests per second* and *Request burst*, as it does for a Jira source.
2. **Your descriptor's default**: the `default` of `rate_per_sec` and `rate_burst` in your `config_schema`. Declare them for a server that takes more, or less, than the default; the XWiki adapter's four requests a page go faster at a higher one.
3. **Five a second with a burst of ten** where your schema declares neither.

A key your schema does not declare is the host's: it adds it to the schema the source's page draws, and leaves it out of the `instance.config` your component is handed, so a strict config reader never meets it. A key you declare reaches you as any config key does.

The call's deadline (ten minutes by default) counts the time your component itself runs: its own code, its start, writing a request's body, and a timer it waits on. It does not count the time it waits on a request once the request's body is finished, a wait on the quota, or a wait on the sink, so a large sync is not stopped for the time it spends on the network or on the mirror. Code that runs while a request is in flight still counts: only the waiting is left out, and a timer you wait on meanwhile is left out with the request until the request ends. A component that loops is still stopped, and the source's health line says *stopped at its deadline of N s*.

Each request has the built-ins' own bounds instead: 30 s from the moment it leaves until its response's head is in (10 s of it to connect), and 30 s between two pieces of its body. A request that has neither by then fails with `ConnectionReadTimeout`. The component's `request-options` timeouts are honoured where they are shorter. A wait on the quota ends after 45 s, less the time it stood aside for a person's requests, with `ConnectionLimitReached`. An outgoing body is buffered whole before it leaves, so it counts against the memory cap.

The pacing sets a floor on wall time, not on the deadline. The XWiki adapter makes four requests per page (record, comments, tags, rendering), so a full sync of a thousand pages takes at least 800 s at five a second; almost none of it counts against its deadline.

## Errors from the transport

A transport failure reaches the component as a bare `wasi:http` error code, with no text quoting the request: `ConnectionRefused`, `DnsError`, `ConnectionTimeout` and so on. A request the allowlist refused looks like `ConnectionRefused`. The SDK's client reads them as the built-ins' client reads the same failure, and its message ends with the code:

| What happened | A read | A write |
|---|---|---|
| The connection never opened: `ConnectionRefused`, a DNS failure, `ConnectionTimeout`, TLS | `Unreachable` | `Unreachable`: it did nothing, and the write queue sends it again |
| knobas' own quota, or the cap on one call's requests, stopped it before it left (`ConnectionLimitReached`) | `Protocol`, no status | `Protocol`, no status: on the quota the host has marked the call as stopped by knobas, so the write queue sends it again rather than reading it as refused |
| It left and no answer came in time (`ConnectionReadTimeout`) | `Unreachable` | `Unconfirmed`: it may have landed, so the queue holds it for a person to check ([writes.md](writes.md)) |
| It left and the server hung up, or the answer broke the protocol (`HttpProtocolError`) | `Protocol`, no status | `Unconfirmed` |
| A gateway answered `502` or `504` | `Protocol` with the status | `Unconfirmed` with the status: the gateway cannot say whether the source acted |
| knobas refused the request itself (a body past the memory cap, `HttpRequestBodySize`) | `Protocol`, no status | `Protocol`, no status |

A component that sends without the client maps the codes the same way.

## What the host does for every request

As the built-in adapters' client does:

- **A read the server hung up on is sent once more.** A `GET` or `HEAD` whose connection the server closed before answering (a keep-alive connection its idle timeout closed as the request went out) goes out again on a fresh connection, once, through the quota like any request. A write never is: it may have been acted on, and you see the fault.
- **Idle write connections are dropped after 4 s**, before the commonest keep-alive timeout (Node's and Apache's 5 s) closes one under a write.
- **knobas' `User-Agent`**: `knobas/<version> (<adapter_kind>/<adapter_version>)`, from your descriptor, on every request to every host. One the component sets is replaced.
- **Compressed answers are decoded.** From the source's address the host asks for `gzip` and hands you the plain body; from another declared host a `gzip` answer is decoded and any other coding reaches you as it came.

## Checking who you are

A product that serves a failed login as a guest gives no status to classify. Find the response that names the authenticated user and compare it with the configured one. For XWiki it is the `XWiki-User` header, present on every authenticated response and on none other. Check it on every answer you act on, every listing above all, not only on a who-am-I at the start: a who-am-I kept between calls outlives a password changed in the product ([memory.md](memory.md)). A guest answer is `Unauthorized`. The XWiki adapter's v0.2.1 holds every listing to that header.

Be careful with wrong passwords in tests. XWiki locks an account behind a captcha after three failed logins in five minutes, and basic auth cannot answer a captcha: every later request is the guest's, the right password included. The XWiki adapter's check runs the battery's unauthorized case as a user that does not exist, so it never locks out the real one.
