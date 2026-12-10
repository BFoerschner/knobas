---
status: accepted
---

# The app keeps live reads in memory, keyed by what they stand at

*Amended 2026-11-09 by [ADR-0042](0042-a-page-shows-what-knobas-last-read-and-reads-the-source-behind-it.md): a page's reads are also held between sessions in `sync.held_read`, never in the mirror's tables, and a page's read of a live view is kept and read again behind as a moving one is. "Never in the database or on disk" below reads "never in the mirror's tables".*

*Amended 2026-11-29 by [ADR-0065](0065-an-external-adapter-does-what-a-built-in-can-under-permissions-the-reader-grants.md) (#2652, its section "How a pure answer crosses"): a standing may come with the answer. An external adapter cannot be asked anything before a read, so it says `live`, `fixed` or `moving` with its answer (`Source::refused_writes_with_standing` for a write's grants; `Source::view_with_standing` for a view, #2674, whose standing a read held between sessions keeps with it; `Source::file_bytes_with_standing` for a file's bytes, kept only when fixed, #2672). The app keeps that standing beside the answer, and looks in memory before it asks the source anything: the first ask is read, and the next ones are answered as the kept standing says. Where the answer says nothing, the standing method asked before the read decides, which is how every built-in adapter says it; "The adapter says which, before the read" below holds for them. The rejected "key the read by the response" stands: the key is still the ask, and only the standing comes after.*

*Amended 2026-12-10 by spec #2838 (#2844, [ADR-0069](0069-a-loose-file-is-named-in-a-view-and-read-on-a-press.md)): kept runs by key. A [loose file](../../CONTEXT.md#loose-file) its view marks as never changing has its bytes and each pipeline run over them kept for the session, by the built source, the loose file's key and the steps: the second kind of kept pipeline run, beside the one at an entity, a path and a commit. The view says it never changes, so nothing is asked before the read. Only bytes are kept, read now or kept by the source; an answer with none (too large, no longer there) is asked again. A loose file not so marked is read again on each press and its runs are kept by nothing. Nothing about a loose file goes to `sync.held_read`, a table, a log or a backup: the bytes are dropped at quit, and with the built source when its address, configuration or credential changes, as everything below is.*

A [source view](../../CONTEXT.md#source-view) was a live read that was never stored: opening a file twice at one commit cost Gitea the same round trips twice. Decided 2026-10-30 (Björn, Code-area speed grilling, spec #2234 *Step 1*): **the app process keeps live reads in memory, never in the database or on disk, keyed by what they stand at.**

- **Fixed reads are kept for the session.** A read that names a whole commit sha (a file or a directory at the commit, a commit's diff, later a compare between two shas and a pull request's diff at its head) cannot change, so the same ask is answered from memory with no request to the source. A pull request's *Files* carries its reviews' threads, which move, so it cannot be a fixed view: its diff is kept by the built source instead, bounded by bytes and dropped with the source, keyed by what the `.diff` stands at, not by the record's head: the merge base the record names and the newest commit of the pull request's commits listing, which follows `refs/pull/N/head` as the `.diff` does. Forgejo's record names a pushed head seconds before its queue moves that ref, so a diff is kept only when the listing's head is the record's head before and after the `.diff` is read (amended 2026-10-30, #2321, measured on Gitea 1.27 and Forgejo 17; Gitea's `view::pr::diffs`).
- **Moving reads are served stale and read again behind.** A read keyed by a branch name or another moving reference answers from memory when it is there and is re-read in the background; the next read gets the fresh answer (#2242).
- **Everything else is live, as before.** The default.
- **The adapter says which, before the read.** `Source::view_standing(entity, section)` answers *Fixed*, *Moving* or *Live*, reading nothing; its default is *Live*, so an adapter, an external one included, keeps nothing until it says so. The app parses no adapter's ids. A write's grants are kept the same way where `Source::refusal_standing(ask)` says they move (amended 2026-10-30, #2241, #2242): a moved view is told to the shell (`view:fresh`), a moved grant is the next ask's. A file's bytes are kept where `Source::bytes_standing(entity, path, commit)` says *Fixed* (amended 2026-10-30, #2256), measured by their length, never read behind.
- **What is kept is the adapter's answer.** The app's own work on it (rule 7's check against the mirror, a row's commit hint) is done on every read, because the mirror moves under a fixed view.
- **Bounded by bytes, least recently used out first.** A dropped read is read again on demand. A read larger than the bound is answered and not kept.
- **Keyed by the built source.** Each source is built once and lent to every live read (#2240). Rebuilding it (a new address, configuration or credential, a removal) drops what was read through it: a new address may be another server, and a new credential may read less.

## Rejected

- Store the reads in the database. Live reads stay out of the [mirror](../../CONTEXT.md#mirror): it is written by sync alone (ADR-0031), and a disk cache would outlive the credential that read it.
- An HTTP-level cache in `knobas-http`. Only the adapter knows which of its URLs name a fixed commit, and a cache under the adapter could not skip the repository lookups a view makes around the file.
- Key the read by the response, after reading. The point is to send nothing.

## Consequences

- ADR-0020 rule 1 is amended: *never stored* now reads *never written to the mirror or disk*, which it already said of the shell's own memory.
- A fixed view must carry nothing that moves: Gitea's file at a commit offers no *Commit change…*, and a commit's overview (its checks move) and its whole view (its toolbar reads the repository) stay live.
- Round-trip budgets are asserted through the HTTP client's request counter, a `test-util` hook (`knobas_http::counted`).
