# Building an external adapter

An **external adapter** is how a system knobas has no built-in adapter for gets into knobas: one WebAssembly component, published as a release on a forge, that a reader installs from inside the app. People looking for this often search for "knobas plugins"; the glossary's word is external adapter ([`CONTEXT.md`](../../CONTEXT.md#external-adapter)), and these pages use it.

The component runs in a sandbox with no disk, no environment and no keychain. Its one way out is HTTP to the hosts its manifest declares. knobas attaches the reader's credential to those requests itself, so the component never holds a secret unless the reader grants it the `credential` permission at install ([signing-in.md](signing-in.md), [ADR-0028](../adr/0028-an-external-adapter-is-a-sandboxed-wasm-component-installed-from-a-release.md)). Inside the sandbox it is an ordinary source: it syncs items into the mirror, answers live reads, performs writes, and fills the [roles](../../CONTEXT.md#role) it claims, so its items appear on the same surfaces as Jira's or Confluence's.

The worked example is [BFoerschner/knobas-adapter-xwiki](https://github.com/BFoerschner/knobas-adapter-xwiki), an XWiki adapter that fills the wiki role, writes back, and is checked against a real XWiki. Every guide below points into it.

## Reading order

| Page | Read it when |
|---|---|
| [quickstart.md](quickstart.md) | you start: a crate, a component, a manifest, an install |
| [concepts.md](concepts.md) | a word on another page means nothing to you yet |
| [sync.md](sync.md) | you write `sync` and `refresh`: items, cursors, deletions, errors |
| [http.md](http.md) | you write the first request: the SDK's client, and what the host does to each request |
| [signing-in.md](signing-in.md) | the server takes no token, only a sign-in with a username and a password |
| [writes.md](writes.md) | the adapter changes things in the source |
| [memory.md](memory.md) | the adapter asks the same thing on every call, or should read ahead behind a page: what to keep between calls, for how long, and follow-up calls |
| [docs-sources.md](docs-sources.md) | the adapter claims the wiki role |
| [pages.md](pages.md) | a custom role brings a page: its declaration, addresses, reads and draws, the rail, the blocks (a steps bar, a timeline, values by step, a picture and a form among them), a form's *Test* and a *Save* sent directly, a long item's windows, the watch, loose files, writes, a kind's address, the counts and expiry (1.9.0) |
| [testing.md](testing.md) | before every release: the checks knobas runs, and how to run them first |
| [release.md](release.md) | you publish: the manifest, the release, install and update |
| [checklist.md](checklist.md) | before you tag, and when an install is refused |

Two reference pages hold the exact shapes:

- [reference/interface.md](reference/interface.md): the `knobas:adapter` WIT world, version 1.22.0, every function and every JSON type, and how each `Source` method reaches an external adapter.
- [reference/descriptor.md](reference/descriptor.md): everything an adapter declares about itself, field by field, with the role minimums.

## What knobas gives you, and what it does not

| You get | From |
|---|---|
| The WIT world `knobas:adapter@1.22.0`: the functions of 1.7.0, and what 1.8.0, 1.9.0, 1.10.0, 1.11.0, 1.12.0, 1.13.0, 1.14.0, 1.15.0, 1.16.0, 1.17.0, 1.18.0, 1.19.0, 1.20.0, 1.21.0 and 1.22.0 add, listed once in [the interface's version history](reference/interface.md#version-history) | `crates/knobas-wasm-host/wit/` |
| A Rust SDK: bindings, the SPI types, one trait to implement, the export macro | `crates/knobas-adapter-sdk` |
| An HTTP client that reads answers as the built-in adapters' client does: redirects, a body cap, page walks, several requests at once (SDK 1.8.0) | `knobas_adapter_sdk::http`, [http.md](http.md#the-sdks-client) |
| The shared HTML reader, for docs sources | `knobas_adapter_sdk::html` |
| An HTML to Markdown converter, for a source that stores its prose as HTML (SDK 1.8.0) | `knobas_adapter_sdk::markdown`, [reference/descriptor.md](reference/descriptor.md#prose-stored-as-html) |
| The checks: install's static checks, the contract battery, the role data check, the docs contract | `knobas-wasm-host`, `knobas-source` |
| A reference component the host is tested with | `crates/knobas-wasm-fixture` |

knobas has no `knobas adapter` subcommand (#2029 was closed as not planned); the `knobas-adapter-check` binary runs install's static checks over a release, and with `--views` and an instance reads your pages and holds their views to the battery's view clauses ([testing.md](testing.md#static-what-install-checks)). The battery and the data checks run from a small host-side crate in your own repository; [testing.md](testing.md) shows it. Only the Rust SDK is maintained. Another language works if it builds a `wasm32-wasip2` component against the WIT and writes the JSON in the exact serde form ([reference/interface.md](reference/interface.md#building-without-the-rust-sdk)).

knobas cannot certify an external adapter against its real product, as [ADR-0013](../adr/0013-the-real-instance-is-the-witness-a-mock-certifies-nothing.md) does for the built-in ones. The checks prove the contract holds. That the adapter reads its product correctly is the author's claim, and the author's tests against a real instance are what back it.
