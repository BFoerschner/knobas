---
status: accepted, widened by ADR-0065
---

# An external adapter is a sandboxed WASM component installed from a release

Widened 2026-11-29 by [ADR-0065](0065-an-external-adapter-does-what-a-built-in-can-under-permissions-the-reader-grants.md) (spec #2638): an external adapter does what a built-in can, and a power beyond the sandbox below is a [permission](../../CONTEXT.md#permission) the reader grants at install. The sandbox stays the default. The sentences below on the credential, on state, on Uptime Kuma and on the interface being a transcription of the trait are amended in place by the tickets that change that behaviour.

Spec §3a made adapters compile-time Rust crates with "out of process later". A plugin pulled from someone else's repository runs on the machine that holds every credential knobas has. Decided 2026-10-18 (Björn, custom-sources grilling): **an [external adapter](../../CONTEXT.md#external-adapter) is one WASM component that knobas runs under wasmtime, installed from a release named by a manifest.**

- **The interface is a versioned WIT world** (`knobas:adapter@<semver>`), a transcription of the `Source` trait and its serde types (*Amended 2026-11-29: the interface and the trait*, below). A knobas release hosts one major version. A minor version is additive and a §10.8 entry. The manifest states the version and install refuses one knobas cannot host.
- **The sandbox grants no disk and no keychain.** The only way out is an HTTP capability limited to the hosts the manifest declares, fixed or derived from config (`{base_url}`), shown to the reader at install. The host refuses any other host. **The adapter never sees the credential** unless the reader grants it the `credential` permission (*Amended 2026-11-29: the credential*, below): the host attaches it only to requests that go to the configured instance. No OAuth until an adapter needs it.
- **Every call has a deadline and a memory cap.** An adapter that passes either is stopped, its run ends failed (ADR-0005), and the source's health line says why.
- **What you point knobas at is a manifest URL.** A GitHub repository URL resolves to its latest release's `knobas-adapter.json`. A local file is allowed for development. Install records the repository, the tag and the artifact's hash. knobas never updates on its own; it says a newer release exists, and updating re-runs the static checks. A backup records an external adapter as repository, tag and hash, never as the `.wasm`, and restore refuses an artifact whose hash changed.
- **Uninstalling an adapter that sources still use** asks per source what *Remove source and its items* asks: purge, or keep the items disabled.
- **The checks.** At install and update, the static checks: the descriptor is well formed, its kinds and declared paths cover every [role](../../CONTEXT.md#role) it claims, and its WIT version is supported. A failed check refuses the install. On each source's first sync, the data checks: the declared paths resolve on real records. A failed data check does not stop the sync; the shell does not draw that role's surface and the health line names the path that missed. The [adapter standard](../../CONTEXT.md#adapter-standard) ships an SDK and `knobas adapter check <file.wasm>`, which runs the contract suite as the author's local gate.
- **The built-in adapters stay compiled in**, held to the same role contracts without crossing the WIT boundary. Uptime Kuma could cross it too: its socket.io client speaks HTTP long polling, which a component can speak once it may sign in and keep the session (*Amended 2026-11-29: Uptime Kuma*, below).

## Rejected

- Clone the repository and build it locally. Every reader would need a Rust toolchain, and an installed app cannot link a new crate into itself.
- A native executable from the release over JSON-RPC on stdio. It runs with the reader's disk and keychain, needs one build per OS and architecture, and macOS quarantines it.
- A declarative adapter mapping a REST API to items. Cursors, pagination and auth quirks are most of every adapter, and a mapping language that covers them is a programming language with no debugger.

## Consequences

- ADR-0013 still binds the built-in adapters. knobas cannot certify an external adapter against its real product: the author vouches for correctness and the checks prove only that the contract holds. No external adapter ships with knobas; a fixture component is what the host is tested with.
- The secrets crate keeps every external adapter's credential under one namespace per installed source, as for any source.
- Amends spec §3a.

## Amended 2026-11-29: the credential (#2662, #2663, #2664)

"The adapter never sees the credential" still holds by default, and is no longer the only case. Without the `credential` [permission](../../CONTEXT.md#permission) the component never sees the secret or the account: the host attaches the credential to requests for the configured instance, now spelled where the server wants it (another scheme word, Basic with a given or an empty username, a header of its own name, or a query parameter, as the descriptor's `credential_spelling` says), and redacts every spelling. The component may learn whether a secret and an account are set, and by which method, through the `credential` import, which reveals nothing of either. With the permission, which the reader grants at install, the import hands the component the secret and the account, for a sign-in it builds itself (a password grant, a session). The host then leaves the component's own `Authorization` in place on a request for the instance; the allowlist still decides where any request may go, and the redactor still takes the secret out of what the instance answers, the component's log lines and its errors. Still no OAuth and no host-run login from a manifest template ([ADR-0065](0065-an-external-adapter-does-what-a-built-in-can-under-permissions-the-reader-grants.md), *Credentials without the permission*).

## Amended 2026-11-29: state between calls (#2665)

Every call still runs in a fresh instance, and the sandbox still grants no disk. What changed is that an adapter may now keep values between calls: the host keeps a store of named values for each built source, in memory, which every call of that source reads and writes through the `memory` import. It is bounded by the manifest's `limits.kept_kib`, needs no permission, is dropped when the source is built again with another config, credential or permission, when the adapter is replaced and when knobas quits, and is never written to disk or to a backup ([ADR-0065](0065-an-external-adapter-does-what-a-built-in-can-under-permissions-the-reader-grants.md), *The kept memory*).

## Amended 2026-11-29: Uptime Kuma (#2667)

"Uptime Kuma could not: it reads over socket.io and the sandbox has no raw sockets" was wrong about Kuma. Its client speaks socket.io over HTTP long polling and never opens a websocket, so the reason was never the missing sockets: it was the sign-in and the session, which a component could not build or keep. With the `credential` permission and the kept memory it can. The fixture opens a socket.io session over polling, waits on held polls (25 s, Kuma's ping interval) until the server asks for a login, logs in with the account the host reveals and writes through the session, keeping it for the next call (`crates/knobas-wasm-host/tests/it/long_poll.rs`). The sandbox still grants no socket and no websocket; HTTP stays the only channel ([ADR-0065](0065-an-external-adapter-does-what-a-built-in-can-under-permissions-the-reader-grants.md), *No disk, no other channel*). Kuma stays compiled in: moving a built-in out of the binary is not in scope.

## Amended 2026-11-29: the interface and the trait (#2652, #2654, #2663, #2672, #2674 to #2679)

"A transcription of the `Source` trait" no longer describes the whole interface. A method that reads the network still has a WIT function of the same shape. A method that reads nothing crosses in one of three ways ([ADR-0065](0065-an-external-adapter-does-what-a-built-in-can-under-permissions-the-reader-grants.md), *How a pure answer crosses*): a constant in the descriptor (the tree shape, the held shape, the tree sections, the search aliases, the editor name's path, the mirror listings' kinds, the reasons for undeclared writes), a standing carried by the answer it describes in place of `refusal_standing`, `view_standing` and `bytes_standing`, or a guest call with no network (the tree view and ask, which also answers the tip branch, and the mirror view and listing). So no trait method lacks a route, and some routes are not functions. The parity guard, `crates/knobas-wasm-host/tests/it/parity.rs`, holds every `Source` and `Sink` method to one: its open list is empty, and a new method crosses in the same change or is excepted under an ADR (contract §10.8).

## Amended 2026-11-30: interface 1.9.0 and a page in the install preview (#2721, #2725)

The host now hosts `knobas:adapter` 1.x up to 1.9.0, and the SDK keeps 1.8.0 frozen beside the older worlds (`wit-1.8.0/`, the whole folder of the v3.3.0 release). 1.9.0 adds the pages family ([ADR-0066](0066-a-custom-role-may-have-a-page-which-its-adapter-composes-from-blocks.md)). Its first piece is a constant in the descriptor: a custom role's claim may name the role's page. The host reads it from a 1.9.0 component and drops it from an older one, which keeps loading with no page. Install shows the page's name before the reader confirms. The confirm is held to the artifact's hash, and the descriptor is read from that artifact, so the confirm covers the page too. An update that adds, renames or drops a page is said in the update dialog, which then asks first, as it does for a new host. Install checks the declaration as the *pages* rule, before the role claims: a page only on the adapter's own custom role, one per role, and a name that is not blank and at most 32 characters. A page is no permission.

## Amended 2026-12-04: interface 1.10.0 (#2778)

The host now hosts `knobas:adapter` 1.x up to 1.10.0, and the SDK keeps 1.9.0 frozen beside the older worlds (`wit-1.9.0/`, the whole folder of the v3.4.0-rc1 release). 1.10.0 adds the payloads family, `wit/payloads.wit`, whose one export, `payload-refresh.refresh-with-payload`, is a refresh handed the payload the mirror holds ([ADR-0031](0031-refresh-is-an-optional-read-of-one-item-serialized-behind-the-run.md), amended 2026-12-04). A component built against 1.9.0 or earlier does not export it and is asked `refresh` as before.
