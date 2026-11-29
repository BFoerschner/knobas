# HTTP

An external adapter's one way out is `wasi:http` 0.2's outgoing handler. There is no socket, no DNS of its own and no file system. The host decides, request by request, whether a request leaves, what it carries and how fast it goes. This page says what the host does, so the adapter does not do it twice or fight it.

Source: the module docs of `crates/knobas-wasm-host/src/net.rs`, `allow.rs` and `redact.rs`. A working client is the XWiki adapter's [`adapter/src/http.rs`](https://github.com/BFoerschner/knobas-adapter-xwiki/blob/main/adapter/src/http.rs), about 150 lines over the `wasip2` crate (`wasip2 = "=1.0.4"`, the copy Rust's std for `wasm32-wasip2` resolves).

## Which hosts a request may reach

The manifest's `hosts` list is the allowlist. Each entry is one of:

- **a template**, the whole entry `{key}`: the value of `base_url` (the source's address) or of a property the descriptor's `config_schema` declares. A URL value allows its own scheme, host and port; a bare host allows `http` and `https` on the default ports.
- **a fixed host**, `api.example.com` or `api.example.com:8443`: that host on that port, or on the scheme's default port.

No paths, no wildcards, no `user@`, no template inside a longer entry. Matching is on the resolved host after URL parsing, never on text: `api.example.com` does not allow `api.example.com.evil.test`. A template that resolves to nothing usable allows nothing.

A request to any other host fails with `connection-refused` before a socket opens. The host also refuses a fixed **name** whose addresses are not public (loopback, private ranges), on every connection, so the owner of a declared domain cannot point it at the reader's machine. A template's value is one the reader typed, so `{base_url}` may be `http://127.0.0.1:8099`.

Most adapters need `["{base_url}"]` and nothing else. The reader sees the resolved list before confirming an install.

## The credential

The component never sees the secret. The host attaches it to every request whose origin (scheme, host and port) is the source's address, and to no other:

| `auth_methods` entry the reader picked | What the host sends |
|---|---|
| `Pat`, `ApiToken` | `Authorization: Bearer <secret>` |
| `UserPassword` | `Authorization: Basic`, from the config's `username` and the secret |
| `OAuth` | nothing: the source fails to build |

An `Authorization` header the component set on such a request is removed. A `UserPassword` source whose config has no `username` fails to build, so declare `username` in `config_schema` when you offer that method.

### Where the server wants the token

A server that wants a token somewhere other than `Authorization: Bearer` says so in the descriptor's `credential_spelling` (from 1.8.0, [descriptor.md](reference/descriptor.md#credential_spelling)). The host attaches the token that way instead, still only to the source's own origin, and the component still never sees it:

| `credential_spelling` | What the host sends |
|---|---|
| absent | `Authorization: Bearer <secret>` |
| `{"scheme": "Token"}` | `Authorization: Token <secret>`: another scheme word |
| `{"basic": "api"}` | `Authorization: Basic` of `api:<secret>`: a given username and the token as the password |
| `{"basic": ""}` | `Authorization: Basic` of `:<secret>`: an empty username |
| `{"header": "X-Api-Key"}` | `X-Api-Key: <secret>`: a header of the server's own name, in place of one the component set |
| `{"query": "api_key"}` | `?api_key=<secret>` on the address, form-encoded, in place of a parameter of that name the component set; the component's other parameters stay as it wrote them |

The spelling applies to `Pat` and `ApiToken`. `UserPassword` is always `Basic` with the config's `username`. A component's own `Authorization` is removed whatever the spelling. The redactor covers every spelling: a server that echoes the address it was asked for hands the component `?api_key=[redacted]`, and the host's log lines never print a request's address. Install refuses a spelling that breaks its rules (the *credential spelling* rule), and a component built against 1.7.0 or earlier has its spelling dropped: its token goes as `Bearer`.

A server with no token to attach, where you sign in with a username and a password and get a pass back, is [signing-in.md](signing-in.md)'s.

## What comes back

- **Redacted.** Every response from the source's address reaches the component with each spelling of the secret replaced by `[redacted]`, in the body and in the headers, and a header holding one dropped whole. A server that echoes the request cannot hand the secret back. The replacement is textual: when the battery's test server for the [quickstart](quickstart.md) used the token `t`, every `t` in its JSON became `[redacted]` and no memo decoded. Use realistic secrets in tests.
- **Decoded.** The component's `Accept-Encoding` is dropped from requests to the source's address, so the body arrives uncompressed and the redactor can read it.
- **No redirects followed.** A `3xx` reaches the component as it is. Follow it yourself if you want to; the next request is held to the allowlist like any other. XWiki answers an unauthenticated `bin/` URL with a `302` to its login page: that is an answer to classify, not a page to fetch.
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

A transport failure reaches the component as a bare `wasi:http` error code, with no text quoting the request: `ConnectionRefused`, `DnsError`, `ConnectionTimeout` and so on. A request the allowlist refused looks like `ConnectionRefused`. Map them as [sync.md](sync.md#errors) says, with one difference for writes:

- a write whose connection never opened (`ConnectionRefused`, a DNS failure, a connect timeout, TLS) did nothing: `Unreachable`, and the write queue sends it again;
- a write that left and got no answer may have landed: `Unconfirmed`, and the queue holds it for a person to check. [writes.md](writes.md);
- a write knobas' own quota stopped before it left (`ConnectionLimitReached`) did nothing either. Answer `Protocol` with no status, as a built-in does: the host has marked the call as stopped by knobas' quota, so the write queue sends it again rather than reading it as refused. `Unreachable` works too.

## What the host does for every request

As the built-in adapters' client does:

- **A read the server hung up on is sent once more.** A `GET` or `HEAD` whose connection the server closed before answering (a keep-alive connection its idle timeout closed as the request went out) goes out again on a fresh connection, once, through the quota like any request. A write never is: it may have been acted on, and you see the fault.
- **Idle write connections are dropped after 4 s**, before the commonest keep-alive timeout (Node's and Apache's 5 s) closes one under a write.
- **knobas' `User-Agent`**: `knobas/<version> (<adapter_kind>/<adapter_version>)`, from your descriptor, on every request to every host. One the component sets is replaced.
- **Compressed answers are decoded.** From the source's address the host asks for `gzip` and hands you the plain body; from another declared host a `gzip` answer is decoded and any other coding reaches you as it came.

## Checking who you are

A product that serves a failed login as a guest gives no status to classify. Find the response that names the authenticated user and compare it with the configured one. For XWiki it is the `XWiki-User` header, present on every authenticated response and on none other. The cheapest request that carries it is the adapter's who-am-I. A guest answer is `Unauthorized`.

Be careful with wrong passwords in tests. XWiki locks an account behind a captcha after three failed logins in five minutes, and basic auth cannot answer a captcha: every later request is the guest's, the right password included. The XWiki adapter's check runs the battery's unauthorized case as a user that does not exist, so it never locks out the real one.
