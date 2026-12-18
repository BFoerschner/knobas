# What a guest call costs, and what the host's HTTP does for a guest (2026-11-29)

Spec #2638 left four facts unverified that decide how later tickets are built (*Not yet verified*, and milestone 0). #2650
measured each with the fixture component through the host. Every call still gets a fresh instance, and none of the four
asks the host to change before the drawing calls land.

**Machine:** Apple M2 Pro, 12 cores, 16 GiB, macOS 27.0.1, on AC power, Rust 1.99.1, wasmtime 49.0.2. The fixture
component is 1.8 MiB (`wasm32-wasip2`, release). Up to three other Rust builds ran beside the timing runs; the load line
from `scripts/machine-load.sh` is given before and after each run.

## 1. A fresh instance costs about a quarter of a millisecond a call

Three calls, each through the host's public surface, release profile:

- **nothing, source:** `test_connection` on a built source whose config names no fetch. This is the path every network
  call takes: a store, the component instantiated, its `adapter` constructed from the instance, one call.
- **nothing, docs:** the docs projection of a kind the fixture draws no page for (`WasmAdapter::project`). This is the
  path a pure call takes today: no host reachable, a thread and a current-thread runtime of its own, a store, the
  component instantiated, one call.
- **page, docs:** the projection of a small page (a heading, three paragraphs, a list): a drawing call that does some
  work.

*Cold* is the first call of a freshly loaded adapter and source. That is what the first page open after a start or a
rebuild pays; the load has already instantiated the component for its probes. *Warm* is every call after the first 20.
Cold is 20 samples, warm 500.

Run 1 (load line before: `load1 5.67 load5 11.66 cores 12/12 power AC 80% -- settled`; after: `load1 7.96 load5 11.96
-- settled`):

| call | samples | median ms | p95 ms | max ms |
|---|---|---|---|---|
| load (compile and probes) | 5 | 123.3 | 172.0 | 172.0 |
| nothing, source, cold | 20 | 0.348 | 0.763 | 0.772 |
| nothing, source, warm | 500 | 0.229 | 0.300 | 1.139 |
| nothing, docs, cold | 20 | 0.128 | 0.356 | 0.413 |
| nothing, docs, warm | 500 | 0.069 | 0.138 | 0.207 |
| page, docs, cold | 20 | 0.205 | 0.264 | 1.776 |
| page, docs, warm | 500 | 0.125 | 0.321 | 0.708 |

Run 2 (before: `load1 7.96 load5 11.96 -- settled`; after: `load1 11.10 load5 12.50 -- over`):

| call | samples | median ms | p95 ms | max ms |
|---|---|---|---|---|
| load (compile and probes) | 5 | 150.4 | 210.5 | 210.5 |
| nothing, source, cold | 20 | 0.290 | 0.333 | 0.476 |
| nothing, source, warm | 500 | 0.226 | 0.243 | 0.318 |
| nothing, docs, cold | 20 | 0.111 | 0.197 | 0.198 |
| nothing, docs, warm | 500 | 0.065 | 0.095 | 0.134 |
| page, docs, cold | 20 | 0.247 | 0.530 | 0.876 |
| page, docs, warm | 500 | 0.095 | 0.135 | 0.200 |

Run 4 (before: `load1 9.27 load5 11.76 -- settled`; after: `load1 9.19 load5 11.65 -- settled`):

| call | samples | median ms | p95 ms | max ms |
|---|---|---|---|---|
| load (compile and probes) | 5 | 122.1 | 181.5 | 181.5 |
| nothing, source, cold | 20 | 0.300 | 0.354 | 0.379 |
| nothing, source, warm | 500 | 0.233 | 0.271 | 0.321 |
| nothing, docs, cold | 20 | 0.110 | 0.144 | 0.363 |
| nothing, docs, warm | 500 | 0.069 | 0.078 | 0.121 |
| page, docs, cold | 20 | 0.204 | 0.233 | 1.494 |
| page, docs, warm | 500 | 0.084 | 0.097 | 0.165 |

Run 3 started over the load line (`load1 11.10 load5 12.50 -- over`) and is not counted. Its medians matched the others
within 0.03 ms, and its warm source call had one 24.5 ms outlier.

**Against the open budget.** A page must be usable within 100 ms at CPU 1x, 200 at 4x and 300 at 6x (`just open-budget`,
`docs/specs/2026-10-15-ticket-first-design-system.md`). Chrome's throttle
slows the page, not the backend, so a guest call costs the same at every throttle. A page that makes five pure calls in a
row before its view pays, at the worst p95 of the counted runs:

- warm: 5 × 0.32 ms ≈ 1.6 ms, under 2 % of 100 ms;
- cold: 5 × 0.76 ms ≈ 3.8 ms, under 4 %.

Even at the source path's cost (the dearer one, which constructs the adapter from the instance), five calls stay under
2 ms warm. **The drawing calls of the code tickets (#2676, #2677) fit as the host is.** No sub-issue is filed; the
three-way split in the spec stands. The projection's own path (thread, runtime, store) is the cheaper of the two, so the
pure calls can take it as they are.

Two limits on what this shows. A real adapter with a larger component (more data segments to copy at instantiation) costs
more per instance than the 1.8 MiB fixture; the run says how to measure one. And this is the M2 Pro; Björn's WSL and
Windows boxes were not measured.

## 2. The host drives several of a component's requests at once

A component that sends several requests before it waits on any (`outgoing-handler.handle` for each, then each response's
pollable) has them in flight together: `wasmtime-wasi-http` spawns each send as a task when `handle` is called, and the
host's `send` holds nothing across requests.

- Two requests to the instance, interactive lane: both reached the server before the first was answered (the server held
  each 600 ms).
- Four requests to another declared host: all four arrived together. That host is not paced.
- **In a sync's lane (`Lane::Background`), two at a time to the instance.** A guest's request holds a place among the
  origin's background requests as a built-in's does (`knobas_http::BACKGROUND_IN_FLIGHT`, 2): of three sent at once, two
  arrived together and the third only once one of them was answered. This is the built-ins' behaviour, not a defect, and
  the pacing (five a second, a burst of ten) applies on top. *Amended 2026-12-18 (#2926): two while a person reads the
  server and for 5 s after, eight while nobody does, for a guest's requests as for a built-in's.*

So #2689 has nothing to change in the host. The SDK's client only has to send a set with `handle` and then wait on each
response's pollable (or `wasi:io/poll.poll` over them all).

## 3. A gzipped answer reaches the component decoded

The host's transport is the workspace's reqwest with its `gzip` feature, and it follows the built-ins' client here.

- **From the instance:** the host drops the component's `Accept-Encoding` (so the redactor reads a decoded body), the
  transport sends `accept-encoding: gzip` and decodes a gzipped answer, and the component reads the plain body with no
  `content-encoding` and no `content-length`.
- **From the instance, a coding the transport does not decode** (`br` was tested; `deflate` and `zstd` take the same
  branch in `net::send`): refused with
  `HTTP-response-content-coding`, since the redactor could not read it. The transport asks only for `gzip`, so only a
  server that ignores `Accept-Encoding` sends one. This is not counted as a defect: the built-ins' client would not decode
  it either, and decoding it unread would let the secret past the redactor.
- **From another declared host:** gzip is decoded the same way. A coding the transport does not decode reaches the
  component as it came, with its `content-encoding`; a component that asked for `br` there decodes it itself.

No compressed answer is refused that a well-behaved server sends, so #2657 has no compression fix to make.

## 4. A request held 25 s is answered

A request the server holds for 25 s before it answers (socket.io's `pingInterval`, which Uptime Kuma keeps) is answered,
both with no timeout of the component's own and with a first-byte timeout of 30 s, as long as the built-ins'
`request_timeout`. That one times the whole request rather than its head; for the test's four-byte answer the two come to
the same.

What a component's request is held to today:

- the call's deadline, wall-clock over the whole call (600 s unless the manifest asks for another, 1 to 3600 s);
- the timeouts it set in `request-options`: connect and first-byte together bound the wait for the head, between-bytes
  each wait for the next frame;
- the transport's 30 s connect timeout.

There is no per-request timeout of the host's own yet. The spec gives each request the built-ins' 30 s and makes the
deadline count only the component's own time (*Limits*, milestone 1). That leaves a 25 s long poll 5 s of room. Until
then, a manifest that asks for a deadline under 25 s would cut a long poll. The suite's
`a_request_the_server_holds_for_25_s_is_answered` must stay green through that change, and #2667 can rely on a 25 s hold.

## Defects found

None. Each finding is the host doing what the built-ins' client does.

## Running them again

Findings 2 to 4 are in the host's suite (`crates/knobas-wasm-host/tests/it/guest_http.rs`); the fixture sends its fetch's
repeats at once with `"fetch_at_once": true`:

```text
cargo test -p knobas-wasm-host --test it guest_http
```

Finding 1 is an ignored timing run that prints the table (`crates/knobas-wasm-host/tests/it/guest_cost.rs`). Run it in the
release profile, while `scripts/machine-load.sh` prints `settled`:

```text
cargo test --release -p knobas-wasm-host --test it guest_cost -- --ignored --nocapture
```
