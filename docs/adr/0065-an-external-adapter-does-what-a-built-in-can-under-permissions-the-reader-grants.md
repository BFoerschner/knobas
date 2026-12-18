---
status: accepted
---

# An external adapter does what a built-in can, under permissions the reader grants

Widens [ADR-0028](0028-an-external-adapter-is-a-sandboxed-wasm-component-installed-from-a-release.md). Spec #2638, umbrella #2445, guard #2636, grilling of 2026-11-28. Accepted with #2647 (2026-11-29).

Björn, 2026-11-28: "I want full parity", "everything has to work in the end", and on permissions: "everything is possible as long as the user grants the permissions and knows what a plugin can/can't do. But it should never become a hindrance to implementation details for the plugin."

## Why

ADR-0028 built the sandbox as if every author were hostile. A power the sandbox could not give every adapter, it gave none. So an [external adapter](../../CONTEXT.md#external-adapter) cannot sign in with a username and a password, cannot keep a session between two calls and cannot fill the passwords role. At `27c8d1c86`, 24 of the 43 `Source` methods and 3 of the 5 `Sink` methods had no counterpart in the WIT world, and 18 more capabilities sat outside the trait. A code host, a CI server, a ticket system with attachments, a password manager or a monitor behind a login could not be written as an external adapter at all.

## Decided

### Parity

- **Every capability a built-in adapter has gets a route for an external adapter, or an exception recorded in an ADR.** No exception is planned.
- **The fixture component is the proof.** Each capability is built into it and called through the host. The built-in adapters stay compiled in, and none is ported.
- **The guard holds parity** (#2636, contract §10.8). A PR that adds a `Source` or `Sink` method carries it across the WIT in the same PR, or an ADR records why it does not cross and the method is listed as excepted under that ADR. `crates/knobas-wasm-host/tests/it/parity.rs` holds three lists, carried, open and excepted, and fails on a method in none of them. The open list only shrinks; a new method never goes into it. Parity is done when the open list is empty and every gap outside the trait is closed.
- **Nothing assumes the set of pages or roles is closed.** An adapter that brings its own page (#2635) comes later.

### Informed consent is the basis

- **The sandbox's default stays as ADR-0028 set it**: no disk, no keychain, HTTP only to the declared hosts, the credential attached by the host and never seen.
- **A power beyond that default is a [permission](../../CONTEXT.md#permission).** The adapter's manifest asks for it, install shows it in plain words, and the reader grants it or not. The reader's informed choice replaces the assumption of a hostile author: the reader knows what the adapter holds and where it may send it, and decides.
- **The manifest lists each permission with its id, whether it is required or optional, and one sentence on what stops working without it.**
- **The choice is per adapter, covers every source of it, and is made at install.** The install preview carries the permissions beside the hosts, and the confirm hash covers them, so what installs is what the reader confirmed. A required permission is a statement: declining it means not installing. An optional one has a switch and the author's sentence.
- **An update re-runs the preview.** A permission the adapter did not hold is shown and confirmed like a new host.
- **An optional permission can be switched in Settings afterwards.** A switch rebuilds the adapter's sources.
- **A host import tells the component which permissions it holds**, so it offers less where one was denied.
- **The host enforces a denial. It does not judge the author's sentence, and the dialog says so.**
- **No per-source choice.** It can be added later as an override.

### The two permissions

This spec defines two. The kept memory and follow-up calls need none.

- **Seeing the source's credential.** With it, a host import hands the component the source's secret and its account (username and password), so it can build a sign-in its server wants. The host then leaves the component's own `Authorization` header in place. The allowlist still decides where any request may go. Without it, the component sees no credential, as before.
- **Filling the passwords role.** Install stops refusing a component that claims the role, provided it asks for this permission and the reader granted it. The component exports the secret read and the passwords write and sends one-time-code keys through the sink. The app keeps every rule of [ADR-0056](0056-passwords-are-a-role-and-a-secret-never-rests.md). While a secret read runs, the host drops the component's log lines, and what the read returned joins the redactor for that call. Such an adapter is not confined to one host.

### Credentials without the permission

- **The default path is unchanged.** The host attaches the credential to requests to the source's own origin, and the component never sees it.
- **The descriptor says how the credential is spelled**: a scheme word, Basic with a given or an empty username, a header of another name, or a query parameter.
- **A host import says whether a secret is set, whether an account is set, and by which method.** It reveals nothing else.
- **No host-run login from a template, and no OAuth** (see *Rejected*).

### The kept memory

- **The host keeps a store of named values per built source, in memory.** A component reads, writes and removes values through a host import. Every call still gets a fresh instance.
- **The store is shared by concurrent calls** of the same source.
- **It is bounded by a size the manifest declares with its other limits.** A write past the bound is refused to the component.
- **It is dropped when the source is rebuilt** (its config, its credential or a permission changed) **or the process ends**, and never written to disk or to a backup.
- **A secret call keeps it** (amended 2026-11-29, early review of spec #2638). `read-secret` and `passwords-write` run with the log silenced, each request sent once and follow-up notes dropped, but with the kept memory writable: a password manager's session lives there, so a read need not sign in again each time. The guide tells an author never to keep a protected value there (`docs/adapters/memory.md`, *Do not keep*); the host does not police it, as it cannot tell a session from a password.

### Follow-up calls

- **An answer may carry a note.** After the call returns, the host calls a follow-up export in a fresh instance with that note, under the usual limits. Nobody waits on it. Its result goes into the kept memory.
- **A follow-up may leave a note of its own, up to a fixed cap on depth and count**, so an adapter cannot keep ordering more work forever.

### How a pure answer crosses

A `Source` method that reads nothing from the network crosses in one of three ways.

- **A constant goes into the descriptor**: the tree shape, the held shape, the tree sections, the search aliases, the path to a page's editor name, the map from a kind and section to the kind its mirror listing holds, and for each write op the adapter does not declare, an optional reason. The host asks for the descriptor per source instance, so a reason may depend on whether an account is set.
- **A standing travels with the answer it describes.** A view, a byte read and a refused-writes answer each say `live`, `fixed` or `moving`. The app's kept-read layer takes the standing from the answer where the source gives one ([ADR-0032](0032-the-app-keeps-live-reads-in-memory-keyed-by-what-they-stand-at.md)). No guest call runs before a read. The built-in adapters keep their three standing methods.
- **Drawing and parsing are guest calls with no network.** The tree view, the mirror view, the mirror listing, the tree ask and the tip branch get no HTTP and a short deadline, as the docs projection does.

### The deadline and the other limits

- **The deadline counts the time the component itself runs.** A request in flight, a pacing wait and a wait on the sink do not count; its own code, its start and a timer it waits on do. A request is left out only while the component waits on it: its own code counts while a request is in flight or a read of a body has found nothing yet, and such a read stops being left out at its stall timeout (#2694). A timer the component waits on while a request is in flight is left out with the request: that request's own bounds end it, so only a component that keeps sending requests keeps it up, as a large sync does. An adapter that hangs or loops is still stopped, its run ends failed, and the health line says why.
- **Each request keeps the per-request timeout of the built-ins' client.** The docs projection keeps its 5 s.
- **The host paces a component's requests at the source's configured rate.** The descriptor gives the default, and the reader's setting overrides it, as for a built-in. The per-origin limiter and its lanes stay as they are. *Amended 2026-12-18 (#2926): a component's requests share the limiter's two caps on a sync's requests in flight to one server, as a built-in's do: two while a person reads that server and for five seconds after, eight while nobody does.*
- **The memory cap stays as the manifest declares it.**

### No disk, no other channel

- **A component gets no disk.** Bytes cross as bytes into a host-owned sink, and the host holds the cap. A repository archive streams to the host, which unpacks it and picks the files.
- **HTTP requests are the only channel.** No socket and no websocket is granted. Uptime Kuma's socket.io client is HTTP long polling and never opens a websocket, so a component can speak it once it can sign in and keep the session.

### The interface

- **One new version, `knobas:adapter@1.8.0`, for the whole spec, and every change is additive**: new descriptor keys, new optional exports, new host imports. The `instance` record does not change. 1.7.0 is kept byte for byte beside the older worlds.
- **A component built against 1.0 to 1.7 keeps loading.** The host drops from it what it could not have declared.
- **A check a knobas release adds does not refuse an installed adapter.** It loads, and Settings names what it fails.

## Rejected

- **A login the host runs from a manifest template.** No built-in adapter declares one, and a template covers only the sign-ins it was designed for. With the credential permission, the adapter builds the sign-in its server wants.
- **A long-lived instance per source.** The kept memory gives a session what it needs while every call still starts fresh, so the deadline and memory cap bound each call and the host sees everything that is kept.
- **A scratch directory for a component.** The archive read streams to the host, which unpacks it, so nothing in this spec needs one. It can be added later as a permission.
- **Porting a built-in adapter as proof.** The fixture calls every capability through the host, which is the proof the host needs. A real product stays the witness that an adapter works ([ADR-0013](0013-the-real-instance-is-the-witness-a-mock-certifies-nothing.md)), and moving a built-in out of the binary is not in scope.
- **`knobas:adapter@2.0.0`.** Björn allowed one break; it stays unused, because every change fits as an addition and an installed adapter (XWiki 0.1.0, built on 1.5.0) must keep loading. A ticket that finds it needs a break stops and takes it to Björn.

## Consequences

- ADR-0028 keeps its sandbox as the default. Its single sentences on the credential, on state, on Uptime Kuma and on the interface being a transcription of the trait are amended in place by the tickets that change that behaviour, each with a dated note.
- ADR-0056 (who may fill the passwords role), ADR-0032 (where a standing comes from), ADR-0007 (the payload reads that become declared paths), and ADR-0047 and ADR-0064 (where they say the WIT is untouched) are amended in the milestone that changes each.
- Migrations gain one for an installed adapter's permissions and the reader's choices. The IPC schema gains permissions in the install preview, one command that switches an optional permission, and what an adapter holds and fails in its facts read (contract §10.8).
- The author guide lists every function at 1.8.0. Its list of what an external adapter cannot do shrinks to nothing.
- Not yet measured: what a fresh instance costs per call, and whether the host drives two of a component's requests at once. The first ticket on the branch records both under `docs/decisions/`.

## Amended 2026-11-30: 1.9.0 and the install preview (#2721, #2725)

The interface's next minor is 1.9.0 (spec #2719), additive, with 1.8.0 frozen in the SDK. The first thing it carries is a constant in the descriptor, the first of this decision's three ways: a custom role's claim names its page (`RoleClaim.page`). The host reads it from 1.9.0 on and drops it from an older component. The install preview, which this decision made the place where permissions are shown, now also says that the adapter adds a page and what it is called. A page is not a permission: it asks for nothing, no switch is drawn for it, and the permissions list stays the manifest's alone. The confirm hash is unchanged. It covers the artifact, which the page is read from.

## Amended 2026-12-11: the direct action, for every adapter (spec #2870, #2874)

1.15.0 carries one new trait method, `Source::direct_action`, as `direct-actions.direct-action` in `pages.wit`: a source action sent at once, never queued, with every field of the form it was pressed on, a secret's value in the type a password travels in. A form's *Test* is the first use (a direct call, a check), and a *Save* that changes a secret the second (a direct write, #2875). It is carried for **every adapter, with no permission**: a source action needs none, and this is one sent sooner. What it gets instead is the host's treatment of a password write: every log line the component writes during the call dropped, none of its requests sent twice, and every secret value it carried redacted from the error it answers. The host calls it only for an action the descriptor's `direct_actions` declares, and refuses any other by name without a call, so a component built against 1.14.0, which exports none, declares none.

## Amended 2026-12-12: a direct answer's words are redacted too (spec #2870, early review)

The note above lists what the host redacts as the error a direct action answers. A direct action also answers in words the app draws beside the form: a *done* answer's `line` and a *refused* answer's `reason`. A careless adapter may repeat a secret it was handed there as easily as in an error, so the host takes every secret value the action carried out of those words too, before the answer leaves it, and clears the words as the component wrote them (`pages::direct_action`). This goes past a password write's treatment, whose answer holds no words the app draws, and keeps the intent of the spec's story 50: a mistake of the adapter's can't leak a secret. The redaction is textual, as the HTTP redactor's is.
