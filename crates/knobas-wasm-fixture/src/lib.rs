//! The fixture external adapter (issue #1198, ADR-0028).
//!
//! A test adapter built to a WASM component against
//! `knobas:adapter@1.22.0` (and, with a feature, each frozen world before it). It serves three surveys, a pipeline with one
//! run ([`builds`], #1205), and two docs pages ([`docs`], #2442), so that the host can be tested with the contract
//! battery, every live read, and through the sync engine into the mirror,
//! without a real product behind it. No external
//! adapter ships with knobas; this is what the host is tested with.
//!
//! It is the adapter SDK's first user (#2028): it implements
//! [`knobas_adapter_sdk::Adapter`] and exports it with
//! `knobas_adapter_sdk::export!`, and writes no binding or WIT conversion
//! of its own.
//!
//! * **The corpus** is [`SURVEYS`]. Every survey carries the word `quaywright`
//!   in its body, a token nothing else in knobas' fixtures spells, so a
//!   search for it finds these and only these.
//! * **The cursor** is the number of items already emitted, as a decimal
//!   string: the surveys, then the pipeline, then the run. A full sync emits
//!   all five and returns `"5"`; a sync from `"5"` emits nothing and returns
//!   `"5"`, as the battery's clause 2 asks.
//! * **The config** is `{"fault": "none" | "unauthorized" | "unreachable"}`,
//!   the battery's `Fault`. A faulted fixture fails `test_connection` and
//!   `sync` with the mapped error. A config it cannot read fails every call
//!   with a protocol error naming it.
//! * **The roles** are the custom role [`ROLE`], whose survey's view is two
//!   blocks: who surveyed it, and its body (#1202); and CI, for the Builds
//!   frame, with every optional read (#1205).
//! * **The writes** are one source action, [`BOOK_REPAIR`] (#1407): a
//!   custom role's writes are all source actions (#1194), and a survey's
//!   view offers this one, with one field, the day. The fixture performs it
//!   on a survey by answering a receipt and changing nothing, and refuses
//!   every other write with a protocol error, as battery clause 11 asks.
//!   The 1.5.0 build also writes pages (#2443): `update_page` is `PUT
//!   <base_url>/pages/<key>` and `create_page` `POST <base_url>/pages`, the
//!   op's fields as JSON, and a created page's id is the answer's body; the
//!   markup they carry is the docs writes' ([`docs::edit_section`]). A
//!   page write knobas' own quota stopped (`connection-limit-reached`) is
//!   a status-less `Protocol`, as a built-in reports it (#2657).
//! * **Built with `--features v1_0`** it is the same adapter against the
//!   frozen 1.0.0 world (the SDK's `v1_0`), which has no `downloads`, `query` or
//!   `sink.walked`: what the host's hold on 1.0.0 components is tested with.
//! * **Built with `--features v1_3`** it is the same adapter against the
//!   frozen 1.3.0 world (the SDK's `v1_3`), the minor before `refresh`: it
//!   exports no `refresh` and declares no `Capability::Refresh`, so its
//!   source falls back to a run after a landed write (#2101).
//! * **The docs source** (1.5.0, #2442, ADR-0040): two pages of the
//!   *Harbour* space after the run, the wiki claim, and the projection that
//!   draws every block of the docs vocabulary from them ([`docs`]). The
//!   1.0.0 and 1.3.0 builds have neither pages nor claim, so they sync the
//!   five items they always did; a test byte-patches this build's `docs`
//!   export away for a wiki claim without the export.
//!   **`"docs_breach": "<how>"`** has the pages break the docs contract
//!   (#2444) that way, for the docs contract's tests ([`docs`] names them).
//! * **The refresh** (1.4.0, #2101, ADR-0031): `refresh` reads one item by
//!   id as the sync emits it, every kind, and the older run `older_runs`
//!   answers; an id of this source it does not hold is *gone*.
//!   **`"deleted": "<key>"`** is that survey deleted at the source: the sync
//!   no longer emits it, and a refresh of it answers *gone*.
//!   **`"declares_refresh": <bool>`** overrides whether the descriptor
//!   declares `Capability::Refresh` (by default: whether this build exports
//!   `refresh`), for a component that claims a read it does not export.
//! * **The walk** (1.3.0, #1380): the outer unit is the item itself, as the
//!   mock's is. A sync reports `walked` before each item it hands and once
//!   after the last, `of` the items this run hands (`"items"`), so a sync
//!   from a cursor that hands nothing still reports `0 of 0`. The 1.0.0
//!   build reports nothing.
//! * **The sink notes** (1.8.0, #2653, [`family::sink_notes`]):
//!   **`"walk_whole": "<kind>"`** has a sync handed a cursor walk that kind
//!   whole again before what lies past the cursor, and say
//!   `sink.walked-whole` once the walk has ended; with `"deleted"` that is
//!   the survey the engine retires. **`"left_out": ["<why>", ...]`** has
//!   it say each line after the walk, in order. The older builds read
//!   neither and sync as they always did. **`"refuses_position": "<why>"`**
//!   has a sync handed a cursor fail, `protocol` with that line, after it
//!   said `sink.position-refused` (1.22.0, #3145). The 1.8.0 to 1.21.0
//!   builds fail the same and have nothing to say it with. A sync with no
//!   cursor and a backfill walk as ever.
//! * **`"fault": "swallow_sink"`** is a misbehaving adapter: it ignores what
//!   `sink.item` answers and returns its cursor anyway, so the host's own
//!   hold on a refused item is witnessed. Every refusal a sink answers,
//!   an item's or a download's, is logged at `warn` first, so a test sees
//!   that the SDK handed it to the adapter (#2037).
//! * **`"fault": "spin"` and `"fault": "hog"`** are adapters that pass a
//!   limit (#1204): `sync` spins forever, or allocates a MiB at a time and
//!   never lets go, so the host's deadline and memory cap are witnessed.
//! * **`"fetch": "<url>"`** makes `test_connection` `GET` that URL through
//!   `wasi:http`, following redirects itself, and answer everything it was
//!   handed (its instance record, every hop's status, headers and body, the
//!   error that ended the walk) as JSON: in `detail` when the walk ended on
//!   a response, in an `Unreachable` error when it did not (#1203).
//!   `"first_byte_ms"`, `"post_mib"` and `"hold_body"` bend that request
//!   ([`fetch::Options`]), and `"spin_beside": "in_flight" | "read_pending"
//!   | "read_pending_sleep"` hands it over and spins with it in flight, or
//!   with a body read that found nothing left pending, or sleeps an hour on
//!   a timer after that read and then spins (#2694); `"fetch_times"` runs
//!   the fetch that many times in a row, as fast as the host lets it, and
//!   answers the last one: a naive adapter, for the host's pacing (#1631);
//!   with `"fetch_at_once": true` it sends them all before it waits on any
//!   and answers every one, for whether the host drives them together
//!   (#2650).
//!   `mirror` and `username` are config keys it declares and never reads,
//!   for a manifest's host template and the host's basic auth.
//! * **The SDK's HTTP client by name** (#2688, #2689, [`client`]):
//!   `"client_send"`, `"client_walk"`, `"client_at_once"` and
//!   `"sync_at_once"`.
//! * **`"sync_fetch": "<url>"`** makes `sync` `GET` that URL once before
//!   it hands each item, as an adapter that reads a record per item does:
//!   a sync whose time goes on requests and pacing, for the host's
//!   deadline (#2656).
//! * **The rate** (#2655): the 1.8.0 build's descriptor declares
//!   `rate_per_sec` and `rate_burst` with defaults of eight and four, so
//!   the host paces its sources at those unless the config sets them; an
//!   older build declares neither and refuses either as an unknown key.
//! * **The permissions** (1.8.0, #2659): `test_connection`, when it fetches
//!   nothing, answers in `detail` `{"permissions": [...]}`, the ids the host's
//!   `permissions` import says the adapter holds. The older builds answer no
//!   `detail`.
//! * **`"log_flood": <n>`** makes `test_connection` log one 256 KiB
//!   message `n` times before it answers: an adapter that floods the
//!   reader's log, for the host's bound on its lines (#1641).
//! * **`"download_mib"`** is how many MiB a download of every artifact
//!   streams (default 1).
//! * **`"descriptor_dwell_ms"`** makes `descriptor` wait that long on the
//!   host's clock before it answers: a component slow to describe itself,
//!   for the callers that build one off the runtime (#1705). The descriptor
//!   read at load is of an empty config, so it never waits.
//! * **`"performs_undeclared": true`** is a guest that declares fewer
//!   writes than it implements: `write` performs every op it is handed,
//!   declared or not, and answers a receipt naming it. What the host's own
//!   refusal of an undeclared op is witnessed with (#1950). From the 1.15.0
//!   build, `direct_action` answers every action too.
//! * **`"test_asks": "<url>"`** (1.15.0, #2874) makes a lane's *Test* ask
//!   `GET <url>/yard/<lane>` and then `PUT <url>/yard/<lane>/test` with the
//!   values first, each once: a stand-in yard a host test watches.
//! * **`"quotes_secrets": true`** (1.15.0, spec #2870) is a careless guest:
//!   a lane's direct *Test* and *Save* repeat the gate code typed at the end
//!   of their *Done* line and their refusal's reason, which the host redacts
//!   before the answer leaves it.
//! * **The tickets** (ADR-0054, [`tickets`]): with `"tickets": true` two berth
//!   tickets follow the pages. The 1.5.0 build (`--features v1_5`) moves them
//!   and offers no edits; the 1.6.0 build edits them too. Neither the 1.0.0
//!   nor the 1.3.0 build has tickets. The 1.8.0 build adds their board, a
//!   saved view listing two of them and two tickets of the `DOCK` harbour,
//!   which the source does not sync: **`"harbours"`** lists the harbours it
//!   does, the config key the board declares as naming its projects (#2686).
//! * **The monitor** (1.8.0, #2686, [`monitors`]): with `"monitor": true` a
//!   quay lamp, whose declared address is at `beam.on`.
//! * **The yard** (1.8.0, #2724, [`lanes`]): with `"lanes": true` three lanes
//!   follow the rest, and the transfers under them start, walk their steps
//!   and end by the clock the component reads, or the instant **`"now"`**
//!   pins. Its sync keeps what is running or asks for a person and the newest
//!   few of each lane, and a run from a cursor (`<items>@<seconds>`) reads
//!   the running ones again until they have ended. The older builds have
//!   neither. From the 1.15.0 build, **`"form_fields"`** widens each lane's
//!   *Settings* form to that many fields with a bay a field
//!   ([`lane_settings::widen`], #2878): the form of 40 fields the speed
//!   budgets type into. From the 1.16.0 build, **`"form_message_lines"`**
//!   makes the invoice of a waiting transfer's *Recover with changes…* form
//!   a long one of that many lines of goods ([`messages::long_file`],
//!   #2886): the 1 MB message the keys budget types into.
//!   **`"breaks_view"`** breaks the *Settings* tab for
//!   the local check's view mode to fail ([`lane_settings::broken`]).
//!   From the 1.16.0 build, **`"traces": true`** keeps each ended
//!   transfer's trace as an item of its own under it ([`traces`], #2937),
//!   which a read and a draw of the transfer's address are handed.
//!   From the 1.21.0 build, **`"slips": true`** hands each ended transfer's
//!   slip, an item under it that leaves the mirror with it ([`slips`],
//!   #2855), and **`"zone"`** (`"UTC"`) names the zone every view of the
//!   page says its times in, read or drawn from the mirror (#3002).
//!   **`"draw_handed": true`** adds a section `handed` to every page drawn
//!   from the mirror, a text of the ids of the records the draw was handed,
//!   one a line, in their order (#3054): what a test reads the draw's
//!   records from, since a draw runs where no host call reaches. From the
//!   1.20.0 build, a read handed items beside its payload lists their ids
//!   in the same section (#3066), and a transfer that waits on a channel is
//!   handed that channel beside it (`opens_at.beside`). A read handed its
//!   payload alone has the section with no block. **`"opens_bare": true`** (1.20.0
//!   build) makes the transfer declare neither children nor items beside
//!   it, so its address is read handed its payload alone (#3066's final
//!   review).
//!   **`"page_fetch": "<url>"`** makes every read of a page, and of its
//!   rail, `GET <url>/1` and then `GET <url>/2`, one after the other, before
//!   it answers
//!   (#3057): a read whose requests a host test counts, for a read called
//!   off between them.
//! * **The refused writes** (1.8.0, #2652, [`family::refusals`]): its login
//!   may not edit the rules page, and says so with a reason. With a base URL
//!   it asks the instance about every other page's edit with an
//!   empty-bodied `PUT <base_url>/pages/<key>`, which a server refuses
//!   before it changes anything: a `403` refuses the edit with the
//!   answer's words. **`"refusal_standing"`** is what the answer says it
//!   stands at: `"moving"` (the default), `"live"`, `"fixed"`, or
//!   `"unsaid"` for no standing.
//! * **A view's standing** (1.8.0, #2674, [`family::code_reads`]): every
//!   view says what **`"view_standing"`** says, the same four words; left
//!   out, no standing. With a base URL and the key set, a view first sends
//!   `GET <base_url>/views/<key>`, which a test counts.
//! * **The code host** (#2671, [`code`]): with `"code": true` a repository,
//!   two branches, a pull request and two commits follow the rest, and the
//!   role's reads are answered through `view`. Only the 1.8.0 build has them
//!   and claims the role; every older build claims neither. Its file bytes
//!   cross through the host's byte sink (#2672, [`family::byte_reads`]): the
//!   README's text, a real PNG and a real PDF, `fixed` at a full sha and
//!   `moving` at a branch. With a base URL each byte read first sends
//!   `GET <base_url>/raw/<reference>/<path>`, which a test counts.
//!   **`"large_file_mib"`** adds `docs/hull-scan.bin`, that many MiB streamed
//!   with no size, which only a byte read finds. The blob read and the
//!   archive read (#2680) write the same files; with a base URL they send
//!   `GET <base_url>/raw/<sha>/<path>` and `GET <base_url>/archive/<sha>`.
//!   **`"archive"`**: `"plain"` sends a tar, not gzipped, `"none"` has no
//!   archive, `"broken"` sends bytes that are no archive.
//! * **The stored tree** (#2675, [`family::code_reads`]): the 1.8.0 build
//!   declares the code host's `tree_shape` and reads a commit's tree, only
//!   the levels knobas does not hold; the config's **`"tree"`** object
//!   bends the read (`wide_files`, `extra_gets`, `spin`). It draws a tree
//!   section from the stored levels as its own read does (#2676), and reads
//!   a branch's view at a given tip (#2678); `code::MOVED_SHA` is a third
//!   commit `crane-telemetry` can be moved to, which no sync emits.
//! * **The held sections** (#2679, [`family::code_reads`]): the 1.8.0
//!   build declares a `held_shape`, each open pull request's *Files*
//!   (`diff`), planned from its `base_sha`, `head_sha` and `comments`.
//!   **`"pulls"`** holds that many pull requests open (one by default), and
//!   **`"diff_gets"`** makes each *Files* read first send that many
//!   `GET <base_url>/pulls/<n>/diff`, which a test counts.
//! * **The walk under a parent** (#2681, [`family::code_reads::walks`]):
//!   with **`"walks": true`** a page is walked with the pages under it
//!   rather than read by id, bringing what a landed `update_page` moved.
//!   Only the 1.8.0 build walks.
//! * **The kept memory** (#2665, [`family::memory`]): `"who_am_i": true`
//!   asks the listener who the login is once and keeps the answer, held
//!   to `"login"` where the config names one and refused when it is a
//!   guest's or an anonymous one, and a
//!   sync diffs the listener's survey listing for deletions only once that
//!   answer names the kept login (#2703);
//!   `"kept_script": true` runs a script against the kept memory through
//!   `reachable_transitions` of `kept:<script>` or `<source>:kept:<script>`;
//!   `set yard-ahead <seconds>` moves the yard's clock on (#2790). Only the
//!   1.8.0 build and later have either.
//! * **Follow-up calls** (#2666, [`family::follow_up`]): `"behind": true`
//!   reads a survey's view from the listener unless a follow-up kept it, and
//!   leaves the notes of `"notes"`. Only the 1.8.0 build has either.
//! * **A long-poll session** (#2667, [`long_poll`]): with `"long_poll":
//!   "<url>"` the 1.8.0 build performs [`BOOK_REPAIR`] through a socket.io
//!   session over HTTP long polling there, as Uptime Kuma's client does: it
//!   signs in with the account the host reveals (the `credential`
//!   permission) and keeps the session for the next write.
//! * **The vault** (#2668, [`family::passwords`]): the 1.8.0 build fills the
//!   passwords role once a test patches [`family::passwords::VAULT`] in its
//!   bytes to `passwords-role:yes`: two folders and two entries follow the
//!   rest, and a secret is read live, with a base URL as one
//!   `GET <base_url>/vault/<key>/<which>`. The gate's code key goes through
//!   the sink beside its entry, and `set_password` and `edit_entry` are `PUT`s
//!   under `<base_url>/vault/` (#2669).
//! * **`translate-query`** (#1208) reads a payload's `"survey_query"`
//!   string as one `label` condition and leaves nothing out; a payload
//!   without one it does not translate (`none`).

mod builds;
#[cfg(since_1_17)]
mod calls;
#[cfg(since_1_11)]
mod channels;
mod client;
#[cfg(since_1_8)]
mod code;
#[cfg(since_1_5)]
mod docs;
mod family;
mod fetch;
#[cfg(since_1_15)]
mod lane_settings;
#[cfg(since_1_8)]
mod lanes;
#[cfg(since_1_8)]
mod long_poll;
#[cfg(since_1_13)]
mod messages;
#[cfg(since_1_8)]
mod monitors;
#[cfg(since_1_14)]
mod pictures;
#[cfg(since_1_16)]
mod recovery;
#[cfg(since_1_21)]
mod slips;
#[cfg(since_1_5)]
mod tickets;
#[cfg(since_1_16)]
mod traces;
#[cfg(since_1_14)]
mod variables;
#[cfg(since_1_17)]
mod way_in;

use chrono::{TimeZone, Utc};
use knobas_adapter_sdk::log::{Level, log};
use knobas_adapter_sdk::spi::role::RoleClaim;
use knobas_adapter_sdk::spi::{
    AuthMethod, Capability, EntityRef, KindInfo, SOURCE_ACTION, pipeline, run, view,
};
use knobas_adapter_sdk::{
    Adapter, ConnectionInfo, Cursor, Instance, Sink, SourceDescriptor, SourceError, SyncItem,
    WriteOp, WriteReceipt,
};

/// The adapter kind this fixture is. A source's id is its own.
pub const KIND: &str = "wasm-fixture";

/// The custom role the fixture claims (ADR-0029): its surveys fit no built-in
/// role, so a survey opens the view `view` answers, and nothing else draws
/// them. Written out whole, not formatted from [`KIND`], so a test can find
/// the claim in the component's bytes (#1202's refusal of a role that is not
/// namespaced to the adapter).
pub const ROLE: &str = "wasm-fixture:survey-desk";

/// The name of [`ROLE`]'s adapter page (spec #2719, #2725): its nav entry's.
/// Declared by every build; the host reads it from a 1.9.0 component and
/// drops it from the older ones, which have no page.
pub const PAGE: &str = "Survey desk";

/// The keys of the page's view state (#2729), declared in every build with
/// the page (`family::pages`): `tab`, the yard's or a transfer's open tab;
/// `state`, `q` and `range`, its filters (#2734); `scope`, the lane the rail
/// picked (#2735). From 1.11.0, `entry`: the entry of a transfer's trace a
/// step of its steps bar opens (#2792). From 1.12.0, `in`: the field the
/// search reads (#2824). From 1.13.0, `message`: the message a transfer's
/// *Messages* tab picks (#2842). From 1.14.0, `from`: the entry of a long
/// trace its window begins at (#2861). From 1.16.0, `step`: the step a
/// transfer's *Variables* opens (spec #2939, #2942). From 1.17.0, `ask` in
/// `q`'s place: the yard narrows its list as the reader types, and `ask` is
/// what the reader asks the server for (#2974).
#[cfg(not(since_1_11))]
pub const PAGE_STATE_KEYS: [&str; 5] = ["tab", "state", "q", "range", "scope"];
/// [`PAGE_STATE_KEYS`] of the 1.11.0 build, with `entry` (#2792).
#[cfg(all(since_1_11, not(since_1_12)))]
pub const PAGE_STATE_KEYS: [&str; 6] = ["tab", "state", "q", "range", "scope", "entry"];
/// [`PAGE_STATE_KEYS`] of the 1.12.0 build, with `in` (#2824).
#[cfg(all(since_1_12, not(since_1_13)))]
pub const PAGE_STATE_KEYS: [&str; 7] = ["tab", "state", "q", "range", "scope", "entry", "in"];
/// [`PAGE_STATE_KEYS`] of the 1.13.0 build, with `message`: the message a
/// transfer's *Messages* tab picks (#2842).
#[cfg(all(since_1_13, not(since_1_14)))]
pub const PAGE_STATE_KEYS: [&str; 8] = [
    "tab", "state", "q", "range", "scope", "entry", "in", "message",
];
/// [`PAGE_STATE_KEYS`] of the 1.14.0 and 1.15.0 builds, with `from`: where
/// the window of a long trace begins (#2861).
#[cfg(all(since_1_14, not(since_1_16)))]
pub const PAGE_STATE_KEYS: [&str; 9] = [
    "tab", "state", "q", "range", "scope", "entry", "in", "message", "from",
];
/// [`PAGE_STATE_KEYS`] of the 1.16.0 build, with `step`: the step a
/// transfer's *Variables* opens in *Step by step* (spec #2939, #2942).
#[cfg(all(since_1_16, not(since_1_17)))]
pub const PAGE_STATE_KEYS: [&str; 10] = [
    "tab", "state", "q", "range", "scope", "entry", "in", "message", "from", "step",
];
/// [`PAGE_STATE_KEYS`] of the 1.17.0 build (#2974, #2973): `q` left out,
/// since the yard's list narrows as the reader types and the words are knobas'
/// own, `ask`, the words the reader asks the server for instead, and `value`,
/// the value a link opens in the dialog.
#[cfg(all(since_1_17, not(since_1_18)))]
pub const PAGE_STATE_KEYS: [&str; 11] = [
    "tab", "state", "ask", "range", "scope", "entry", "in", "message", "from", "step", "value",
];
/// [`PAGE_STATE_KEYS`] from the 1.18.0 build on (#3019), with `version`: the
/// earlier settings version a lane's *Settings* form previews.
#[cfg(since_1_18)]
pub const PAGE_STATE_KEYS: [&str; 12] = [
    "tab", "state", "ask", "range", "scope", "entry", "in", "message", "from", "step", "value",
    "version",
];

/// How often the page is read again while it is shown, by default (#2742):
/// every 5 seconds, the mockup's pace, which is not knobas' own fallback, so
/// the descriptor's default is the one a test sees.
pub const PAGE_PACE: knobas_adapter_sdk::spi::page::Pace =
    knobas_adapter_sdk::spi::page::Pace::FiveSeconds;

/// The fixture's one source action (#1407), declared in the descriptor's
/// `source_actions` and offered on every survey's view and on the page's
/// head. A `static`, not a `const`: a const is copied into each place that
/// uses it, and the install tests patch its one occurrence in the component
/// (`external_adapter_install::patched`).
pub static BOOK_REPAIR: &str = "book_repair";

/// Its website's front page, after the base URL (ux30, the descriptor's
/// `web_links`).
pub const WEB_HOME: &str = "/#/desk";

/// Where its website shows a survey, after the base URL: a fragment route,
/// as a single-page web vault's is (ux30).
pub const WEB_SURVEY: &str = "/#/desk?survey={key}";

/// `(key, title, body)` per survey. The kind is `survey`, not `note`: a note
/// is knobas' own (quick capture), and the launcher hides those on a setting.
pub const SURVEYS: [(&str, &str, &str); 3] = [
    (
        "survey-1",
        "Quay crane 4 inspection",
        "quaywright inspection of quay crane 4: hoist brake worn, booked for Tuesday",
    ),
    (
        "survey-2",
        "Berth 7 fender survey",
        "quaywright survey of the berth 7 fenders: two panels cracked",
    ),
    (
        "survey-3",
        "Reefer plug audit",
        "quaywright audit of the reefer plugs on stack C: all forty answer",
    ),
];

#[derive(Clone, Copy)]
enum Fault {
    None,
    Unauthorized,
    Unreachable,
    SwallowSink,
    Spin,
    Hog,
}

/// One instance, for one call.
pub struct Fixture {
    id: String,
    name: String,
    fault: Result<Fault, String>,
    /// The URL `test_connection` reads, when the config names one.
    fetch: Option<String>,
    fetch_options: fetch::Options,
    /// How many times in a row `test_connection` runs the fetch.
    fetch_times: u64,
    /// Whether those fetches are all sent before any is waited on (#2650).
    fetch_at_once: bool,
    /// The URL `sync` reads once before it hands each item (#2656).
    sync_fetch: Option<String>,
    /// What the config asks of the SDK's HTTP client by name (#2688).
    client: client::Asks,
    /// The instance record as the host handed it over, for the fetch answer.
    received: serde_json::Value,
    /// The MiB a download of every artifact streams.
    #[cfg_attr(not(since_1_3), allow(dead_code))]
    download_mib: u64,
    /// How many times `test_connection` logs [`FLOOD_BYTES`] bytes.
    log_flood: u64,
    /// How long `descriptor` waits before it answers, in milliseconds.
    descriptor_dwell_ms: u64,
    /// Whether `write` performs every op, declared or not (#1950).
    performs_undeclared: bool,
    /// Where a lane's *Test* asks the yard first (#2874); empty asks none.
    #[cfg_attr(not(since_1_15), allow(dead_code))]
    test_asks: String,
    /// Where a read of a page asks twice before it answers (#3057); empty
    /// asks nowhere.
    #[cfg_attr(not(since_1_9), allow(dead_code))]
    page_fetch: String,
    /// Whether a lane's direct answers quote the gate code typed (spec #2870).
    #[cfg_attr(not(since_1_15), allow(dead_code))]
    quotes_secrets: bool,
    /// The survey deleted at the source, which no read answers (#2101).
    deleted: Option<String>,
    /// What a sync tells the sink beside its items (#2653).
    sink_notes: family::sink_notes::Asks,
    /// Whether the descriptor declares `Capability::Refresh` (#2101).
    declares_refresh: bool,
    /// How the pages break the docs contract, if they do (#2444).
    #[cfg_attr(not(since_1_5), allow(dead_code))]
    docs_breach: Option<String>,
    /// Whether the corpus holds the berth tickets (ADR-0054).
    #[cfg_attr(not(since_1_5), allow(dead_code))]
    tickets: bool,
    /// Whether the corpus holds the quay lamp (#2686).
    #[cfg_attr(not(since_1_8), allow(dead_code))]
    monitor: bool,
    /// The instant the yard stands at, when the config says `"lanes": true`
    /// (#2724, [`lanes`]); `None` without the yard.
    #[cfg_attr(not(since_1_8), allow(dead_code))]
    lanes: Option<i64>,
    /// Whether a run hands each ended transfer's kept trace, when the
    /// config says `"traces": true` (#2937, [`traces`]), from the 1.16.0
    /// build on.
    #[cfg_attr(not(since_1_16), allow(dead_code))]
    traces: bool,
    /// Whether a run hands each ended transfer's slip, when the config says
    /// `"slips": true` (#2855, [`slips`]), from the 1.21.0 build on.
    #[cfg_attr(not(since_1_21), allow(dead_code))]
    slips: bool,
    /// How many fields a lane's *Settings* form holds when the config's
    /// `"form_fields"` asks for more than its own (#2878); 0 for its own.
    #[cfg_attr(not(since_1_15), allow(dead_code))]
    form_fields: usize,
    /// How many lines of goods the invoice a waiting transfer's recovery
    /// form holds when the config's `"form_message_lines"` asks for a long
    /// one (#2886, [`messages::long_file`]); 0 for the invoice as written.
    #[cfg_attr(not(since_1_16), allow(dead_code))]
    form_message_lines: usize,
    /// What the config's `"breaks_view"` breaks on a lane's *Settings* tab,
    /// for the local check's tests ([`lane_settings::broken`]); `None` for
    /// nothing.
    #[cfg_attr(not(since_1_15), allow(dead_code))]
    breaks_view: Option<String>,
    /// Whether a page drawn from the mirror says what it was handed
    /// (`"draw_handed"`, #3054).
    #[cfg_attr(not(since_1_9), allow(dead_code))]
    draw_handed: bool,
    /// The zone every view of the page says its times in (`"zone"`, #3002),
    /// read and drawn from the mirror alike, from the 1.21.0 build on;
    /// `None` names none.
    #[cfg_attr(not(since_1_21), allow(dead_code))]
    zone: Option<String>,
    /// Whether the transfer opens at its address handed nothing beside its
    /// payload: no `with`, no `beside` (`"opens_bare"`, 1.20.0 build).
    #[cfg_attr(not(since_1_20), allow(dead_code))]
    opens_bare: bool,
    /// Whether the corpus holds the code host's records (#2671).
    #[cfg_attr(not(since_1_8), allow(dead_code))]
    code: bool,
    /// Whether a page is walked under its parent rather than read by id
    /// (#2681, [`family::code_reads::walks`]).
    #[cfg_attr(not(since_1_8), allow(dead_code))]
    walks: bool,
    /// How many pull requests the code host holds open, numbered from 1
    /// (#2679): one by default.
    #[cfg_attr(not(since_1_8), allow(dead_code))]
    pulls: u64,
    /// How many `GET <base_url>/pulls/<n>/diff` a pull request's *Files*
    /// sends first (#2679, [`family::code_reads::diff_gets`]).
    #[cfg_attr(not(since_1_8), allow(dead_code))]
    diff_gets: u64,
    /// Whether a drawing call from the mirror first sends a request (#2677,
    /// [`family::code_reads::mirror`]), which the host refuses.
    #[cfg_attr(not(since_1_8), allow(dead_code))]
    mirror_fetch: bool,
    /// Whether the pull request's view leaves a note per changed file, whose
    /// follow-up fetches that file's diff and keeps it (#2677).
    #[cfg_attr(not(since_1_8), allow(dead_code))]
    diffs_behind: bool,
    /// Whether `sync`, `write` and `refresh` ask who the login is (#2665,
    /// [`family::memory`]).
    #[cfg_attr(not(since_1_8), allow(dead_code))]
    who_am_i: bool,
    /// The login the config names (`"login"`), which a who-am-I answer is
    /// held to (#2703).
    #[cfg_attr(not(since_1_8), allow(dead_code))]
    login: Option<String>,
    /// Whether `reachable_transitions` runs a `kept:` script (#2665).
    #[cfg_attr(not(since_1_8), allow(dead_code))]
    kept_script: bool,
    /// The notes a survey's view leaves under `"behind"`, or `None` when it
    /// reads no body from the listener (#2666, [`family::follow_up`]).
    #[cfg_attr(not(since_1_8), allow(dead_code))]
    behind: Option<Vec<String>>,
    /// The instance's address, where a page write is sent (#2443).
    #[cfg_attr(not(since_1_5), allow(dead_code))]
    base_url: String,
    /// What its refused-writes answer says it stands at (#2652).
    #[cfg_attr(not(since_1_8), allow(dead_code))]
    refusal_standing: String,
    /// How its descriptor says the credential is spelled (#2662), from the
    /// config's `"credential_spelling"`, in every build.
    credential_spelling: Option<knobas_adapter_sdk::spi::credential::Spelling>,
    /// Where `test_connection` signs in by a password grant before it
    /// fetches (#2664, [`family::credentials`]).
    #[cfg_attr(not(since_1_8), allow(dead_code))]
    sign_in: Option<String>,
    /// Where [`BOOK_REPAIR`] goes through a sign-in session over HTTP long
    /// polling (#2667, [`long_poll`]).
    #[cfg_attr(not(since_1_8), allow(dead_code))]
    long_poll: Option<String>,
    /// Whether the sign-in logs the password it was handed, for the host's
    /// redactor (#2664).
    #[cfg_attr(not(since_1_8), allow(dead_code))]
    log_revealed: bool,
    /// What every view says it stands at (#2674); empty where the config
    /// does not say, which says no standing and asks the instance nothing.
    #[cfg_attr(not(since_1_8), allow(dead_code))]
    view_standing: String,
    /// The MiB of the file only a byte read finds (#2672); none at 0.
    #[cfg_attr(not(since_1_8), allow(dead_code))]
    large_file_mib: u64,
    /// How the archive read answers (#2680): the config's `"archive"`,
    /// `""` (a `.tar.gz`) where it says none, `"plain"` (a tar), `"none"`
    /// (no archive) or `"broken"` (bytes that are no archive).
    #[cfg_attr(not(since_1_8), allow(dead_code))]
    archive: String,
    /// How the stored tree's read bends (#2675): the config's `"tree"`
    /// object, `{}` where it says none.
    #[cfg_attr(not(since_1_8), allow(dead_code))]
    tree: serde_json::Value,
}

/// The size of one message of a log flood.
const FLOOD_BYTES: usize = 256 << 10;

/// Log a 256 KiB message `times` times. Two-byte characters after a
/// seven-byte head, so a cut at an even size falls inside a character.
fn flood(times: u64) {
    let mut message = String::from("flood: ");
    while message.len() + 'ä'.len_utf8() <= FLOOD_BYTES {
        message.push('ä');
    }
    for _ in 0..times {
        log(Level::Info, &message);
    }
}

/// A sink's refusal, handed back as it came and logged first: the host
/// fails the call on a refusal whatever the component answers, so the log
/// is where a test sees that the SDK told the adapter (#2037).
fn refused(error: SourceError) -> SourceError {
    log(Level::Warn, &format!("the sink refused: {error}"));
    error
}

/// One of the fixture's reads, written as its JSON, as the SPI type it is.
fn decoded<T: serde::de::DeserializeOwned>(value: serde_json::Value) -> T {
    serde_json::from_value(value).expect("the fixture's own read decodes")
}

fn read_fault(value: &serde_json::Value) -> Result<Fault, String> {
    let object = value
        .as_object()
        .ok_or_else(|| format!("config must be an object, got {value}"))?;
    // The rate's two keys are this build's own only where its descriptor
    // declares them (#2655): an older build refuses them as any unknown key,
    // which is how a test sees the host leave them out.
    let rate_keys: &[&str] = if cfg!(not(since_1_8)) {
        &[]
    } else {
        &["rate_per_sec", "rate_burst"]
    };
    if let Some(key) = object.keys().find(|k| {
        !rate_keys.contains(&k.as_str())
            && ![
                "fault",
                "fetch",
                "first_byte_ms",
                "post_mib",
                "hold_body",
                "spin_beside",
                "fetch_times",
                "fetch_at_once",
                "sync_fetch",
                "download_mib",
                "log_flood",
                "descriptor_dwell_ms",
                "performs_undeclared",
                "test_asks",
                "page_fetch",
                "quotes_secrets",
                "deleted",
                "walk_whole",
                "left_out",
                "refuses_position",
                "declares_refresh",
                "docs_breach",
                "tickets",
                "monitor",
                "lanes",
                "traces",
                "slips",
                "form_fields",
                "form_message_lines",
                "breaks_view",
                "draw_handed",
                "zone",
                "opens_bare",
                "now",
                "harbours",
                "refusal_standing",
                "view_standing",
                "mirror_fetch",
                "diffs_behind",
                "large_file_mib",
                "archive",
                "code",
                "walks",
                "pulls",
                "diff_gets",
                "who_am_i",
                "login",
                "kept_script",
                "behind",
                "notes",
                "mirror",
                "username",
                "tree",
                "credential_spelling",
                "own_authorization",
                "sign_in",
                "long_poll",
                "log_revealed",
            ]
            .contains(&k.as_str())
            && !client::KEYS.contains(&k.as_str())
    }) {
        return Err(format!(
            "config has a key the fixture does not know: {key:?}"
        ));
    }
    match object.get("fault").and_then(serde_json::Value::as_str) {
        None | Some("none") => Ok(Fault::None),
        Some("unauthorized") => Ok(Fault::Unauthorized),
        Some("unreachable") => Ok(Fault::Unreachable),
        Some("swallow_sink") => Ok(Fault::SwallowSink),
        Some("spin") => Ok(Fault::Spin),
        Some("hog") => Ok(Fault::Hog),
        Some(other) => Err(format!(
            "config fault {other:?} is not one the fixture knows"
        )),
    }
}

/// The instant the yard stands at (#2724): `None` without `"lanes": true`
/// or in a build older than 1.8.0, and an error naming a `"now"` that is no
/// instant.
fn yard_clock(config: &serde_json::Value) -> Result<Option<i64>, String> {
    if !config
        .get("lanes")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false)
    {
        return Ok(None);
    }
    #[cfg(since_1_8)]
    return lanes::now(config).map(Some);
    #[cfg(not(since_1_8))]
    Ok(None)
}

impl Fixture {
    /// The fault to answer with, or `None` for a healthy fixture.
    fn faulted(&self) -> Result<Option<SourceError>, SourceError> {
        match &self.fault {
            Err(message) => Err(SourceError::protocol(message.clone())),
            Ok(Fault::None | Fault::SwallowSink | Fault::Spin | Fault::Hog) => Ok(None),
            Ok(Fault::Unauthorized) => Ok(Some(SourceError::Unauthorized { status: Some(401) })),
            Ok(Fault::Unreachable) => Ok(Some(SourceError::Unreachable(
                "the fixture was told to be unreachable".into(),
            ))),
        }
    }

    /// Whether it comments (#2663): only with an account set, and only in
    /// a build whose host can say so.
    fn comments(&self) -> bool {
        #[cfg(since_1_8)]
        return family::credentials::comments(self);
        #[cfg(not(since_1_8))]
        false
    }

    fn healthy(&self) -> Result<(), SourceError> {
        match self.faulted()? {
            None => Ok(()),
            Some(error) => Err(error),
        }
    }

    fn survey(&self, (key, title, body): (&str, &str, &str)) -> SyncItem {
        SyncItem {
            entity: EntityRef::new(&self.id, key),
            kind: "survey".into(),
            title: title.into(),
            body_text: body.into(),
            author: Some("harbourmaster".into()),
            updated_at: Utc.with_ymd_and_hms(2026, 10, 18, 9, 0, 0).single(),
            payload: serde_json::json!({ "key": key, "title": title }),
            web_url: None,
            deleted: false,
        }
    }

    /// A frame item: the pipeline, or a run of it.
    fn frame_item(
        &self,
        key: &str,
        kind: &str,
        title: &str,
        payload: serde_json::Value,
    ) -> SyncItem {
        SyncItem {
            entity: EntityRef::new(&self.id, key),
            kind: kind.into(),
            title: title.into(),
            body_text: String::new(),
            author: None,
            updated_at: Utc.with_ymd_and_hms(2026, 10, 18, 9, 4, 0).single(),
            payload,
            web_url: None,
            deleted: false,
        }
    }

    /// Every item, in the order the cursor counts them.
    fn corpus(&self) -> Vec<SyncItem> {
        let mut items: Vec<SyncItem> = SURVEYS
            .iter()
            .filter(|(key, _, _)| self.deleted.as_deref() != Some(*key))
            .map(|s| self.survey(*s))
            .collect();
        items.push(self.frame_item(
            builds::PIPELINE,
            "pipeline",
            "Crane telemetry",
            builds::pipeline_payload(),
        ));
        items.push(self.run(builds::RUN, "42"));
        #[cfg(since_1_5)]
        items.extend(docs::pages(&self.id, self.docs_breach.as_deref()));
        #[cfg(since_1_5)]
        if self.tickets {
            items.extend(
                tickets::TICKETS
                    .iter()
                    .map(|t| tickets::item(&self.id, &self.base_url, t)),
            );
        }
        #[cfg(since_1_8)]
        if self.code {
            items.extend(code::items(&self.id));
            items.extend((2..=self.pulls).map(|number| code::pull(&self.id, number)));
        }
        // The berth board (#2686), with the tickets it lists.
        #[cfg(since_1_8)]
        if self.tickets {
            items.push(tickets::board(&self.id));
        }
        #[cfg(since_1_8)]
        if self.monitor {
            items.push(monitors::item(&self.id));
        }
        if family::passwords::is_vault() {
            items.extend(family::passwords::items(&self.id));
        }
        // The yard's lanes (#2724); its transfers move, so the sync hands
        // them past the counted corpus.
        #[cfg(since_1_8)]
        if self.lanes.is_some() {
            items.extend(lanes::lanes(&self.id));
        }
        items
    }

    fn run(&self, key: &str, number: &str) -> SyncItem {
        self.frame_item(
            key,
            "run",
            &format!("Crane telemetry #{number}"),
            builds::run_payload(key, number),
        )
    }

    /// The key of `entity` when it is one of this source's, else `None`.
    fn key<'a>(&self, entity: &'a str) -> Option<&'a str> {
        entity.strip_prefix(&self.id)?.strip_prefix(':')
    }

    /// Whether `entity` is the fixture's run: every run read answers it
    /// alone, and `None` for anything else.
    fn is_run(&self, entity: &str) -> bool {
        self.key(entity) == Some(builds::RUN)
    }

    /// A page write sent to the instance (#2443): `UpdatePage` as `PUT
    /// <base>/pages/<key>`, `CreatePage` as `POST <base>/pages`, the op's
    /// fields as JSON. A `2xx` lands it; a created page's id is the
    /// answer's body.
    #[cfg(since_1_5)]
    fn send_page(&self, op: &WriteOp) -> Result<WriteReceipt, SourceError> {
        use knobas_adapter_sdk::http::Method;
        let (method, url, sent) = match op {
            WriteOp::UpdatePage {
                entity,
                base_version,
                body,
            } => {
                let key = self.key(entity).ok_or_else(|| {
                    SourceError::protocol(format!("{entity} is not a page of {}", self.id))
                })?;
                (
                    Method::Put,
                    format!("{}/pages/{key}", self.base_url),
                    serde_json::json!({ "version": base_version + 1, "body": body }),
                )
            }
            WriteOp::CreatePage {
                parent,
                space,
                title,
                body,
            } => (
                Method::Post,
                format!("{}/pages", self.base_url),
                serde_json::json!({
                    "parent": self.key(parent),
                    "space": space,
                    "title": title,
                    "body": body,
                }),
            ),
            other => {
                return Err(SourceError::protocol(format!(
                    "{} is not a page write",
                    other.identifier()
                )));
            }
        };
        // The client reads a failure as a built-in's does (#2688): knobas'
        // own quota stopping it before it left is a status-less `Protocol`
        // (#2657), which the host's mark tells from a refusal; a write that
        // left and got no answer is `Unconfirmed`.
        let hop = fetch::send(method, &url, sent.to_string().as_bytes())?;
        if !(200..300).contains(&hop.status) {
            return Err(SourceError::protocol(format!(
                "{url} answered {}: {}",
                hop.status, hop.body
            )));
        }
        Ok(WriteReceipt {
            remote_id: matches!(op, WriteOp::CreatePage { .. })
                .then(|| hop.body.trim().to_owned())
                .filter(|id| !id.is_empty()),
        })
    }

    /// Who the login is, when `"who_am_i"` asks (#2665): asked of the
    /// listener once, then read from the kept memory.
    #[cfg(since_1_8)]
    fn ask_who(&self) -> Result<Option<String>, SourceError> {
        if self.who_am_i {
            return family::memory::who_am_i(&self.base_url, self.login.as_deref()).map(Some);
        }
        Ok(None)
    }

    /// The surveys a sync hands over as deleted: those the listener's
    /// listing, held to the login it was served as, lacks (#2703). Nothing
    /// without `"who_am_i"`.
    #[cfg(since_1_8)]
    fn unlisted(&self) -> Result<Vec<&'static str>, SourceError> {
        let Some(who) = self.ask_who()? else {
            return Ok(Vec::new());
        };
        let listed = family::memory::listing(&self.base_url, &who)?;
        Ok(SURVEYS
            .iter()
            .map(|(key, _, _)| *key)
            .filter(|key| !listed.iter().any(|l| l == key))
            .collect())
    }

    fn no_workflow(&self) -> SourceError {
        SourceError::protocol(format!(
            "the {KIND} adapter has no workflow: source {:?} offers no transitions",
            self.id
        ))
    }
}

/// Never returns, and never calls the host: only the deadline stops it.
fn spin() -> ! {
    let mut turns: u64 = 0;
    loop {
        turns = std::hint::black_box(turns.wrapping_add(1));
    }
}

/// Allocates a MiB at a time and keeps all of it: only the memory cap
/// stops it.
fn hog() -> ! {
    let mut held: Vec<Vec<u8>> = Vec::new();
    loop {
        held.push(std::hint::black_box(vec![1; 1 << 20]));
    }
}

impl Fixture {
    /// A run's walk: [`Adapter::sync`] from `cursor`, and with `followed`, a
    /// backfill's handed the instant its discarded cursor read (#2821).
    #[cfg_attr(not(since_1_8), allow(unused_variables))]
    fn walk(
        &self,
        cursor: Option<Cursor>,
        followed: Option<i64>,
        sink: &mut Sink,
    ) -> Result<Cursor, SourceError> {
        self.healthy()?;
        match self.fault {
            Ok(Fault::Spin) => spin(),
            Ok(Fault::Hog) => hog(),
            _ => {}
        }
        #[cfg(since_1_8)]
        let gone = self.unlisted()?;
        #[cfg(not(since_1_8))]
        let gone: Vec<&str> = Vec::new();
        // `<items>`, or with the yard `<items>@<seconds>`: the instant the
        // run that wrote it read (#2724).
        #[cfg_attr(not(since_1_8), allow(unused_variables))]
        let (from, read_at) = match cursor.as_deref() {
            None => (0, None),
            Some(c) => {
                let (count, at) = match c.split_once('@') {
                    Some((count, at)) => (count, Some(at)),
                    None => (c, None),
                };
                self.sink_notes.refuse(sink)?;
                let from = count
                    .parse::<usize>()
                    .ok()
                    .filter(|n| *n <= self.corpus().len());
                let read_at = at.map(str::parse::<i64>).transpose().ok();
                let (Some(from), Some(read_at)) = (from, read_at) else {
                    let why = format!("cursor {c:?} is not one the fixture wrote");
                    return Err(family::sink_notes::refused(sink, &why));
                };
                (from, read_at)
            }
        };
        self.client.before_sync()?;
        let swallow = matches!(self.fault, Ok(Fault::SwallowSink));
        let corpus = self.corpus();
        let total = corpus.len();
        #[cfg_attr(not(since_1_8), allow(unused_mut))]
        let mut walk = self.sink_notes.walk(corpus, from);
        // The yard's transfers (#2724): what a full sync keeps, or what moved
        // since the instant the cursor was read, the landed row actions
        // folded in (#2790).
        #[cfg(since_1_8)]
        if let Some(now) = self.lanes {
            walk.extend(match (read_at, followed) {
                (Some(at), _) => lanes::since(&self.id, at, now),
                // A backfill handed the cursor it discards (#2821).
                #[cfg(since_1_12)]
                (None, Some(at)) => lanes::anew(&self.id, at, now),
                _ => lanes::full(&self.id, now),
            });
            // The kept trace of each ended transfer it hands (#2937).
            #[cfg(since_1_16)]
            if self.traces {
                let kept = traces::kept_items(&self.id, &walk, now);
                walk.extend(kept);
            }
            // The slip of each ended transfer it hands (#2855).
            #[cfg(since_1_21)]
            if self.slips {
                let slips = slips::items(&self.id, &walk);
                walk.extend(slips);
            }
            // What it kept of each failed transfer's message it no longer
            // has (#2843).
            #[cfg(since_1_13)]
            {
                let kept = messages::kept_items(&self.id, &walk);
                walk.extend(kept);
            }
            // Its channels (#2796): all of them, or the ones that changed.
            #[cfg(since_1_11)]
            walk.extend(match read_at {
                Some(at) => channels::since(&self.id, at, now),
                None => channels::full(&self.id, now),
            });
        }
        let of = walk.len() as u64;
        #[cfg_attr(not(since_1_8), allow(unused_variables))]
        let quiet = walk.is_empty() && gone.is_empty();
        for (done, item) in (0u64..).zip(walk) {
            if item.kind == "survey" && gone.contains(&item.entity.key.as_str()) {
                continue;
            }
            if let Some(url) = &self.sync_fetch {
                let trace = fetch::get(url, &fetch::Options::default());
                if trace.error.is_some() {
                    return Err(SourceError::Unreachable(trace.to_json().to_string()));
                }
            }
            sink.walked(done, Some(of), "items");
            #[cfg(since_1_8)]
            let key = family::passwords::key_beside(self, &item).map(|k| (item.entity.clone(), k));
            match sink.item(item).map_err(refused) {
                Err(_) if swallow => {}
                answer => answer?,
            }
            // Beside its entry, never in its payload (#2669).
            #[cfg(since_1_8)]
            if let Some((entity, key)) = key {
                sink.otp_key(&entity, &key);
            }
        }
        for key in gone {
            if let Some(survey) = SURVEYS.iter().find(|(k, _, _)| *k == key) {
                let mut tombstone = self.survey(*survey);
                tombstone.deleted = true;
                sink.item(tombstone).map_err(refused)?;
            }
        }
        sink.walked(of, Some(of), "items");
        #[cfg(since_1_8)]
        self.sink_notes.tell(sink);
        // With the yard, a run that handed nothing hands its cursor back, as
        // battery clause 2 asks; any other carries the instant it read.
        #[cfg(since_1_8)]
        if let Some(now) = self.lanes {
            return Ok(match cursor {
                Some(cursor) if quiet => cursor,
                _ => format!("{total}@{now}"),
            });
        }
        Ok(total.to_string())
    }
}

impl Adapter for Fixture {
    fn new(instance: Instance) -> Self {
        let config = &instance.config;
        let read = |key: &str| config.get(key)?.as_u64();
        let fetch = config
            .get("fetch")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned);
        let fetch_options = fetch::Options {
            first_byte_ms: read("first_byte_ms"),
            post_mib: read("post_mib"),
            hold_body: config
                .get("hold_body")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false),
            authorization: config
                .get("own_authorization")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned),
            spin_beside: config
                .get("spin_beside")
                .and_then(serde_json::Value::as_str)
                .and_then(fetch::SpinBeside::parse),
            between_bytes_ms: None,
        };
        let yard = yard_clock(config);
        Self {
            fault: read_fault(&instance.config)
                .and_then(|fault| yard.as_ref().map(|_| fault).map_err(Clone::clone)),
            lanes: yard.ok().flatten(),
            form_fields: read("form_fields")
                .and_then(|n| usize::try_from(n).ok())
                .unwrap_or(0),
            form_message_lines: read("form_message_lines")
                .and_then(|n| usize::try_from(n).ok())
                .unwrap_or(0),
            breaks_view: config
                .get("breaks_view")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned),
            draw_handed: config
                .get("draw_handed")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false),
            zone: config
                .get("zone")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned),
            opens_bare: config
                .get("opens_bare")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false),
            fetch,
            fetch_options,
            fetch_times: read("fetch_times").unwrap_or(1).max(1),
            fetch_at_once: config
                .get("fetch_at_once")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false),
            client: client::Asks::read(config),
            sync_fetch: config
                .get("sync_fetch")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned),
            download_mib: read("download_mib").unwrap_or(1),
            log_flood: read("log_flood").unwrap_or(0),
            descriptor_dwell_ms: read("descriptor_dwell_ms").unwrap_or(0),
            performs_undeclared: config
                .get("performs_undeclared")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false),
            test_asks: config
                .get("test_asks")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            page_fetch: config
                .get("page_fetch")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            quotes_secrets: config
                .get("quotes_secrets")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false),
            declares_refresh: config
                .get("declares_refresh")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(cfg!(since_1_5)),
            deleted: config
                .get("deleted")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned),
            sink_notes: family::sink_notes::Asks::read(config),
            tickets: config
                .get("tickets")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false),
            code: config
                .get("code")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false),
            walks: config
                .get("walks")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false),
            pulls: config
                .get("pulls")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(1),
            diff_gets: config
                .get("diff_gets")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(0),
            monitor: config
                .get("monitor")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false),
            traces: config
                .get("traces")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false),
            slips: config
                .get("slips")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false),
            mirror_fetch: config
                .get("mirror_fetch")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false),
            diffs_behind: config
                .get("diffs_behind")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false),
            who_am_i: config
                .get("who_am_i")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false),
            login: config
                .get("login")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned),
            kept_script: config
                .get("kept_script")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false),
            behind: config
                .get("behind")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false)
                .then(|| {
                    config
                        .get("notes")
                        .and_then(serde_json::Value::as_array)
                        .into_iter()
                        .flatten()
                        .filter_map(|note| note.as_str().map(str::to_owned))
                        .collect()
                }),
            docs_breach: config
                .get("docs_breach")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned),
            refusal_standing: config
                .get("refusal_standing")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("moving")
                .to_owned(),
            credential_spelling: config
                .get("credential_spelling")
                .and_then(|spelling| serde_json::from_value(spelling.clone()).ok()),
            sign_in: config
                .get("sign_in")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned),
            long_poll: config
                .get("long_poll")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned),
            log_revealed: config
                .get("log_revealed")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false),
            view_standing: config
                .get("view_standing")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            large_file_mib: read("large_file_mib").unwrap_or(0),
            archive: config
                .get("archive")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            tree: config
                .get("tree")
                .filter(|tree| tree.is_object())
                .cloned()
                .unwrap_or_else(|| serde_json::json!({})),
            received: serde_json::json!({
                "id": instance.id,
                "kind": instance.kind,
                "display_name": instance.display_name,
                "base_url": instance.base_url,
                // The text the host sent, which is the value's own.
                "config": instance.config.to_string(),
            }),
            base_url: instance.base_url.trim_end_matches('/').to_owned(),
            id: instance.id,
            name: instance.display_name,
        }
    }

    fn descriptor(&self) -> SourceDescriptor {
        if self.descriptor_dwell_ms > 0 {
            wasip2::clocks::monotonic_clock::subscribe_duration(
                self.descriptor_dwell_ms.saturating_mul(1_000_000),
            )
            .block();
        }
        let [pipeline, run] = builds::kinds();
        #[cfg_attr(not(since_1_5), allow(unused_mut))]
        let mut entity_kinds = vec![
            KindInfo {
                id: "survey".into(),
                label: "Survey".into(),
                plural: "Surveys".into(),
                monogram: "SV".into(),
                full_sync_exhaustive: true,
                refreshes: true,
                title_stays_in_mirror: false,
                searchable: true,
            },
            pipeline,
            run,
        ];
        #[cfg_attr(not(since_1_5), allow(unused_mut))]
        let mut payload_paths: Vec<_> = builds::payload_paths().into();
        #[cfg_attr(not(since_1_5), allow(unused_mut))]
        let mut roles = vec![
            RoleClaim::new(ROLE, [])
                .with_page_state_keys(PAGE, &PAGE_STATE_KEYS)
                .with_page_pace(PAGE_PACE),
            builds::role(),
        ];
        #[cfg(since_1_5)]
        {
            entity_kinds.push(docs::kind());
            payload_paths.push(docs::payload_paths());
            roles.push(docs::role());
            entity_kinds.push(tickets::kind());
            payload_paths.push(tickets::payload_paths());
            roles.push(tickets::role());
        }
        #[cfg(since_1_8)]
        {
            entity_kinds.extend(code::kinds());
            payload_paths.extend(code::payload_paths());
            roles.push(code::role());
            // The berth board and the quay lamp (#2686).
            entity_kinds.push(tickets::board_kind());
            payload_paths.push(tickets::board_paths());
            entity_kinds.push(monitors::kind());
            payload_paths.push(monitors::payload_paths());
            // The yard (#2724).
            entity_kinds.extend(lanes::kinds());
            #[cfg_attr(not(since_1_20), allow(unused_mut))]
            let mut transfer = lanes::payload_paths();
            #[cfg(since_1_20)]
            if self.opens_bare
                && let Some(opens) = transfer.opens_at.as_mut()
            {
                opens.with.clear();
                opens.beside.clear();
            }
            payload_paths.push(transfer);
            // The page is drawn from the mirror's transfers (#2738).
            roles[0] = roles[0].clone().with_page_draws(&[lanes::TRANSFER]);
        }
        // The yard's channels (#2796), and its *Channels* tab drawn from them.
        #[cfg(since_1_11)]
        {
            entity_kinds.push(channels::kind());
            payload_paths.push(channels::payload_paths());
            roles[0] = roles[0]
                .clone()
                .with_page_draws(&[lanes::TRANSFER, channels::CHANNEL]);
        }
        // A lane's *Settings* tab drawn from its record (#2872).
        #[cfg(since_1_15)]
        {
            roles[0] = roles[0].clone().with_page_draws(&[
                lanes::TRANSFER,
                channels::CHANNEL,
                lanes::LANE,
            ]);
        }
        // The messages it keeps once gone from it (#2843).
        #[cfg(since_1_13)]
        entity_kinds.push(messages::kind());
        // A transfer's kept trace, handed beside it at its address (#2937).
        #[cfg(since_1_16)]
        {
            entity_kinds.push(traces::kind());
            payload_paths.push(traces::payload_paths());
        }
        // A transfer's slip, which leaves with it (#2855), and the page
        // drawn from the slips too.
        #[cfg(since_1_21)]
        {
            entity_kinds.push(slips::kind());
            payload_paths.push(slips::payload_paths());
            roles[0] = roles[0].clone().with_page_draws(&[
                lanes::TRANSFER,
                channels::CHANNEL,
                lanes::LANE,
                slips::SLIP,
            ]);
        }
        let mut descriptor = SourceDescriptor {
            id: self.id.clone(),
            adapter_kind: KIND.into(),
            name: self.name.clone(),
            // It writes only its source action (#1407); the battery holds
            // `Write` and `write_ops` to each other, and `Refresh` and what
            // `refresh` answers (#2101), which a build against 1.3.0 or
            // earlier has no `refresh` for.
            capabilities: if self.declares_refresh {
                vec![Capability::Write, Capability::Refresh]
            } else {
                vec![Capability::Write]
            },
            adapter_version: "0.1.0".into(),
            // A token, which the fixture never reads: every source takes a
            // credential at Add source, and the host attaches it (#1203).
            auth_methods: vec![AuthMethod::Pat],
            accepts_account: false,
            min_sync_interval_secs: 60,
            write_ops: {
                #[cfg_attr(not(since_1_5), allow(unused_mut))]
                let mut ops: Vec<String> = if cfg!(not(since_1_5)) {
                    vec![SOURCE_ACTION.into()]
                } else {
                    vec![
                        SOURCE_ACTION.into(),
                        "update_page".into(),
                        "create_page".into(),
                    ]
                };
                #[cfg(since_1_5)]
                ops.extend(tickets::write_ops());
                ops
            },
            entity_kinds,
            config_schema: serde_json::json!({
                "type": "object",
                "properties": {
                    "fault": { "type": "string", "enum": ["none", "unauthorized", "unreachable", "swallow_sink", "spin", "hog"] },
                    "fetch": { "type": "string" },
                    "first_byte_ms": { "type": "integer" },
                    "post_mib": { "type": "integer" },
                    "hold_body": { "type": "boolean" },
                    "spin_beside": { "type": "string", "enum": ["in_flight", "read_pending", "read_pending_sleep"] },
                    "fetch_times": { "type": "integer" },
                    "fetch_at_once": { "type": "boolean" },
                    "sync_fetch": { "type": "string" },
                    "download_mib": { "type": "integer" },
                    "log_flood": { "type": "integer" },
                    "descriptor_dwell_ms": { "type": "integer" },
                    "performs_undeclared": { "type": "boolean" },
                    "test_asks": { "type": "string" },
                    "page_fetch": { "type": "string" },
                    "quotes_secrets": { "type": "boolean" },
                    "deleted": { "type": "string" },
                    "declares_refresh": { "type": "boolean" },
                    "docs_breach": { "type": "string" },
                    "tickets": { "type": "boolean" },
                    "refusal_standing": { "type": "string", "enum": ["live", "fixed", "moving", "unsaid"] },
                    "view_standing": { "type": "string", "enum": ["live", "fixed", "moving", "unsaid"] },
                    "mirror_fetch": { "type": "boolean" },
                    "diffs_behind": { "type": "boolean" },
                    "large_file_mib": { "type": "integer" },
                    "archive": { "type": "string", "enum": ["gzip", "plain", "none", "broken"] },
                    "code": { "type": "boolean" },
                    "walks": { "type": "boolean" },
                    "pulls": { "type": "integer" },
                    "diff_gets": { "type": "integer" },
                    "mirror": { "type": "string" },
                    "username": { "type": "string" },
                    "tree": { "type": "object" },
                },
                "additionalProperties": false,
            }),
            payload_paths,
            roles,
            source_actions: vec![BOOK_REPAIR.into()],
            // A repository is cloned from the base URL (the code host's
            // `clone_urls`), in the build that claims the role.
            clone_from: if cfg!(not(since_1_8)) {
                Vec::new()
            } else {
                vec![knobas_adapter_sdk::spi::clone_urls::CloneFrom::BaseUrl]
            },
            url_forms: Vec::new(),
            // Where its site shows a survey, and its front page (ux30),
            // declared by every build: the host reads them from a 1.7.0
            // component and drops them from the older ones.
            web_links: Some(knobas_adapter_sdk::WebLinks {
                home: Some(WEB_HOME.into()),
                pages: [("survey".to_owned(), WEB_SURVEY.to_owned())].into(),
            }),
            mirror_listings: Vec::new(),
            // Its site's sign-in page (ADR-0050, ux29), declared by every
            // build: the host reads it from a 1.7.0 component and drops it
            // from the older ones, which keep *Fill sign-in* alone. It signs
            // in with the source's own credential (ux30).
            web_sign_in: Some(
                knobas_adapter_sdk::WebSignInPages::at(&["/login"]).with_credential(),
            ),
            code_pages: None,
            by_hand_by_default: false,
            // What `in:` takes for its sources (#2654), declared by every
            // build: the host reads them from a 1.8.0 component and drops
            // them from the older ones.
            search_aliases: vec!["fx".into(), "harbour".into()],
            passwords: None,
            // Its tree shape (#2675) is the code-reads family's to declare.
            tree_shape: None,
            tree_sections: None,
            held_shape: None,
            direct_actions: Vec::new(),
            compares_read: Vec::new(),
            credential_spelling: self.credential_spelling.clone(),
            undeclared_reasons: Default::default(),
        };
        family::describe(&mut descriptor);
        // Its comment, when an account is set, and a reason for it when not
        // (#2663); no write at all where its sign-in has no permission
        // (#2664).
        #[cfg(since_1_8)]
        family::credentials::gate(self, &mut descriptor);
        // Its default rate (#2655): the host paces its sources at it unless
        // the reader sets one under the same keys.
        #[cfg(since_1_8)]
        {
            let properties = &mut descriptor.config_schema["properties"];
            properties["rate_per_sec"] = serde_json::json!({
                "type": "integer", "minimum": 1, "default": 8, "title": "Requests per second"
            });
            properties["rate_burst"] = serde_json::json!({
                "type": "integer", "minimum": 1, "default": 4, "title": "Request burst"
            });
            properties["monitor"] = serde_json::json!({ "type": "boolean" });
            properties["lanes"] = serde_json::json!({ "type": "boolean" });
            properties["traces"] = serde_json::json!({ "type": "boolean" });
            properties["slips"] = serde_json::json!({ "type": "boolean" });
            properties["now"] = serde_json::json!({ "type": "string", "format": "date-time" });
            // The harbours the source syncs (#2686), the key the board
            // declares as naming its projects.
            properties["harbours"] = serde_json::json!({
                "type": "array", "items": { "type": "string" }, "default": [], "title": "Harbours"
            });
        }
        descriptor
    }

    fn test_connection(&self) -> Result<ConnectionInfo, SourceError> {
        self.healthy()?;
        flood(self.log_flood);
        #[cfg(since_1_8)]
        if let Some(url) = &self.sign_in {
            return family::credentials::signed_in(self, url);
        }
        if let Some(answer) = self.client.test_connection() {
            return answer;
        }
        if let Some(url) = &self.fetch {
            let trace = if self.fetch_at_once {
                fetch::get_at_once(url, self.fetch_times, &self.fetch_options)
            } else {
                let mut trace = fetch::get(url, &self.fetch_options);
                for _ in 1..self.fetch_times {
                    if trace.error.is_some() {
                        break;
                    }
                    trace = fetch::get(url, &self.fetch_options);
                }
                trace
            };
            let mut answer = trace.to_json();
            answer["instance"] = self.received.clone();
            if trace.error.is_some() {
                return Err(SourceError::Unreachable(answer.to_string()));
            }
            return Ok(ConnectionInfo {
                account: None,
                server_version: None,
                secret_expires_at: None,
                detail: Some(answer.to_string()),
                discovered: Default::default(),
            });
        }
        Ok(ConnectionInfo {
            account: Some("harbourmaster".into()),
            server_version: Some(format!("{KIND} 0.1.0")),
            secret_expires_at: None,
            detail: family::credentials::detail(),
            discovered: Default::default(),
        })
    }

    /// The walk's outer unit is the item itself (#1380): `walked` before
    /// each and once after the last, which the 1.0.0 build's sink drops.
    fn sync(&self, cursor: Option<Cursor>, sink: &mut Sink) -> Result<Cursor, SourceError> {
        self.walk(cursor, None, sink)
    }

    /// The yard's backfill also hands what the discarded cursor followed
    /// and a full sync no longer keeps (#2821, [`lanes::anew`]). A cursor
    /// that is not one the yard wrote is no reason to fail: it walks
    /// without it, as a full sync.
    #[cfg(since_1_12)]
    fn sync_anew(&self, discarded: Cursor, sink: &mut Sink) -> Result<Cursor, SourceError> {
        let followed = discarded
            .split_once('@')
            .and_then(|(_, at)| at.parse::<i64>().ok());
        self.walk(None, followed, sink)
    }

    /// [`BOOK_REPAIR`] on a survey answers a receipt and changes nothing;
    /// every other write is refused with a protocol error naming it, unless
    /// `"performs_undeclared"` makes it perform them all.
    fn write(&self, op: WriteOp) -> Result<WriteReceipt, SourceError> {
        #[cfg(since_1_8)]
        self.ask_who()?;
        let text = serde_json::to_string(&op).expect("a write op serializes");
        let refuse = || {
            SourceError::protocol(format!(
                "the {KIND} adapter performs only {BOOK_REPAIR:?} on a survey, so it refuses {text}"
            ))
        };
        if self.performs_undeclared {
            return Ok(WriteReceipt {
                remote_id: Some(format!("performed {}", op.identifier())),
            });
        }
        // A channel's writes (#2796).
        #[cfg(since_1_11)]
        if let WriteOp::SourceAction { entity, id, .. } = &op
            && let Some(written) = channels::write(self, entity, id)
        {
            return written;
        }
        // A lane's *Save* on its *Settings* tab (#2872), and a version's
        // *Revert…* beside it (#2876). A save's values as read (1.17.0,
        // #2935) are knobas's, not a setting. Every build checks them, the
        // frozen ones too: the host never hands them to a build before
        // 1.17.0, which is what `values_as_read`'s test of the 1.16.0 build
        // sees.
        #[cfg(since_1_15)]
        if let WriteOp::SourceAction { entity, id, fields } = &op
            && (id == lane_settings::SAVE || id == lane_settings::REVERT)
        {
            self.healthy()?;
            let mut settings = lane_settings::without_bays(fields, self.form_fields);
            settings.remove(knobas_adapter_sdk::spi::READ_FIELD);
            return lane_settings::write(
                &op,
                self.key(entity).unwrap_or_default(),
                &settings,
                self.lanes,
            );
        }
        // A transfer's row actions and the yard's gate on the page (#2748, #2749).
        #[cfg(since_1_9)]
        if let WriteOp::SourceAction { entity, id, .. } = &op
            && let Some(written) = family::pages::write(self, entity, id, op.address().as_ref())
        {
            return written;
        }
        match op {
            WriteOp::SourceAction { entity, id, .. }
                if id == BOOK_REPAIR
                    && SURVEYS
                        .iter()
                        .any(|(k, _, _)| Some(*k) == self.key(&entity)) =>
            {
                #[cfg(since_1_8)]
                if let (Some(url), Some(key)) = (&self.long_poll, self.key(&entity)) {
                    return long_poll::book_a_repair(url, key);
                }
                Ok(WriteReceipt { remote_id: None })
            }
            #[cfg(since_1_5)]
            WriteOp::UpdatePage { .. } | WriteOp::CreatePage { .. } => {
                let receipt = self.send_page(&op)?;
                #[cfg(since_1_8)]
                if let WriteOp::UpdatePage {
                    entity,
                    base_version,
                    body,
                } = &op
                {
                    family::code_reads::walks::landed(self, entity, *base_version, body);
                }
                Ok(receipt)
            }
            // Declared only with an account (#2663).
            WriteOp::Comment { .. } if self.comments() => Ok(WriteReceipt {
                remote_id: Some("comment".into()),
            }),
            #[cfg(since_1_5)]
            WriteOp::Transition {
                ref entity,
                ref status,
            } => match self.key(entity) {
                Some(key) => tickets::transition(&self.base_url, key, status),
                None => Err(refuse()),
            },
            #[cfg(since_1_6)]
            WriteOp::EditTicket { ref entity, .. } => match self.key(entity) {
                Some(key) => {
                    let body = serde_json::to_value(&op).expect("a write op serializes");
                    tickets::edit(&self.base_url, key, &body["EditTicket"])
                }
                None => Err(refuse()),
            },
            _ => Err(refuse()),
        }
    }

    /// A berth ticket's workflow (ADR-0054); every other entity has none.
    fn reachable_transitions(&self, entity: &str) -> Result<Vec<String>, SourceError> {
        #[cfg(since_1_8)]
        // Under the source's own id too, as the app's command hands it (#2790).
        if self.kept_script
            && let Some(script) = self.key(entity).unwrap_or(entity).strip_prefix("kept:")
        {
            return Ok(family::memory::script(&self.base_url, script));
        }
        #[cfg(since_1_5)]
        if let Some(ticket) = self.key(entity).and_then(tickets::find) {
            return Ok(tickets::reach(ticket.2)
                .iter()
                .map(|s| (*s).to_owned())
                .collect());
        }
        let _ = entity;
        Err(self.no_workflow())
    }

    /// A berth ticket's fields (1.6.0, ADR-0054); `None` for any other id.
    #[cfg(since_1_6)]
    fn ticket_fields(
        &self,
        entity: &str,
    ) -> Result<Option<knobas_adapter_sdk::spi::ticket::TicketFields>, SourceError> {
        Ok(self.key(entity).and_then(tickets::fields).map(decoded))
    }

    /// The harbour's people and labels (1.6.0, ADR-0054).
    #[cfg(since_1_6)]
    fn field_options(
        &self,
        entity: &str,
        field: &str,
        typed: &str,
    ) -> Result<Option<knobas_adapter_sdk::spi::ticket::FieldOptions>, SourceError> {
        Ok(self
            .key(entity)
            .and_then(|key| tickets::options(key, field, typed))
            .map(decoded))
    }

    /// A survey's block view, the custom role's whole surface (ADR-0029):
    /// the surveyor as a fact and the body as text, and [`BOOK_REPAIR`] as
    /// its one action (#1407). The run's is
    /// [`builds::view`], and the 1.8.0 build's code-host records' is
    /// `code::view` (#2671). `None` for the pipeline, and for an entity that
    /// is not the fixture's.
    fn view(
        &self,
        entity: &str,
        section: Option<&str>,
    ) -> Result<Option<view::SourceView>, SourceError> {
        if self.is_run(entity) {
            return builds::view(section)
                .map(|view| Some(decoded(view)))
                .ok_or_else(|| {
                    SourceError::protocol(format!("the run's view has no section {section:?}"))
                });
        }
        let key = self.key(entity);
        #[cfg(since_1_8)]
        if let Some(view) = key.and_then(|key| family::code_reads::mirror::read(self, key, section))
        {
            return view.map(Some);
        }
        #[cfg(since_1_8)]
        if let Some(key) = key {
            family::code_reads::diff_gets(self, key, section)?;
            if let Some(view) = code::view(key, section) {
                return view.map(Some).map_err(SourceError::protocol);
            }
        }
        let Some((key, title, body)) = SURVEYS.iter().find(|(k, _, _)| Some(*k) == key) else {
            return Ok(None);
        };
        let _ = key;
        #[allow(unused_mut)]
        let mut body = (*body).to_owned();
        #[cfg(since_1_8)]
        if let Some(notes) = &self.behind {
            body = family::follow_up::survey_body(&self.base_url, key, notes)?;
        }
        Ok(Some(decoded(serde_json::json!({
            "sections": [{
                "id": "survey",
                "title": title,
                "count": null,
                "deferred": false,
                "blocks": [
                    { "type": "facts", "facts": [
                        { "label": "Surveyor", "value": "harbourmaster", "tone": null },
                    ] },
                    { "type": "text", "text": body, "markdown": false },
                ],
            }],
            "actions": [{
                "write_op": SOURCE_ACTION,
                "label": "Book repair…",
                "fields": [{
                    "name": "day",
                    "label": "Day",
                    "kind": { "type": "text", "suggestions": [] },
                    "value": null,
                    "required": true,
                    "placeholder": "Tuesday",
                }],
                "confirm": "Book a repair crew for this survey's finding?",
                "primary": false,
                "danger": false,
                "disabled": null,
                "values": { "id": BOOK_REPAIR },
                "entity": null,
            }],
        }))))
    }

    fn pipeline_settings(
        &self,
        entity: &str,
    ) -> Result<Option<pipeline::PipelineSettings>, SourceError> {
        if self.key(entity) != Some(builds::PIPELINE) {
            return Err(SourceError::protocol(format!(
                "{entity} is not the fixture's pipeline"
            )));
        }
        Ok(Some(decoded(builds::pipeline_settings())))
    }

    /// One run older than the sync's window, `run-0`, before `run-1`.
    fn older_runs(
        &self,
        entity: &str,
        before: &str,
        count: u32,
    ) -> Result<Option<Vec<SyncItem>>, SourceError> {
        if self.key(entity) != Some(builds::PIPELINE) {
            return Err(SourceError::protocol(format!(
                "{entity} is not the fixture's pipeline"
            )));
        }
        let older = (self.is_run(before) && count > 0)
            .then(|| self.run(builds::OLDER_RUN, "41"))
            .into_iter()
            .collect();
        Ok(Some(older))
    }

    /// The run's pipeline is in no chain.
    fn run_chain(&self, run: &str) -> Result<Option<Vec<pipeline::RunChainStep>>, SourceError> {
        self.the_run(run)?;
        Ok(Some(Vec::new()))
    }

    fn run_log(
        &self,
        entity: &str,
        from: Option<u64>,
        count: u32,
    ) -> Result<Option<run::RunLog>, SourceError> {
        self.the_run(entity)?;
        Ok(Some(decoded(builds::run_log(from, count))))
    }

    fn run_tests(&self, entity: &str) -> Result<Option<run::RunTests>, SourceError> {
        self.the_run(entity)?;
        Ok(Some(decoded(builds::run_tests())))
    }

    fn test_history(
        &self,
        entity: &str,
        _test: &str,
    ) -> Result<Option<Vec<run::TestOutcome>>, SourceError> {
        self.the_run(entity)?;
        Ok(Some(decoded(builds::test_history())))
    }

    fn run_artifacts(
        &self,
        entity: &str,
        path: &str,
    ) -> Result<Option<Vec<run::ArtifactEntry>>, SourceError> {
        self.the_run(entity)?;
        builds::run_artifacts(path)
            .map(|entries| Some(decoded(entries)))
            .ok_or_else(|| {
                SourceError::protocol(format!("the run has no artifact folder {path:?}"))
            })
    }

    fn artifact_preview(
        &self,
        entity: &str,
        path: &str,
    ) -> Result<Option<run::ArtifactPreview>, SourceError> {
        self.the_run(entity)?;
        let text = builds::artifact_text(path).ok_or_else(|| {
            SourceError::protocol(format!("the run has no artifact file {path:?}"))
        })?;
        Ok(Some(decoded(
            serde_json::json!({ "text": text, "truncated": false }),
        )))
    }

    /// (#2101) Every item the sync emits, by its id, and the older run
    /// [`builds::OLDER_RUN`]; an id of this source it does not hold, a
    /// `"deleted"` survey among them, is gone. A faulted fixture fails as
    /// its sync does.
    /// (#2442) A page drawn ([`docs::project`]); every other kind is none.
    #[cfg(since_1_5)]
    fn project(
        kind: &str,
        payload: &serde_json::Value,
    ) -> Option<knobas_adapter_sdk::spi::docs::DocContent> {
        docs::project(kind, payload)
    }

    /// (#2443) A page's section edit in the fixture's markup
    /// ([`docs::edit_section`]).
    #[cfg(since_1_5)]
    fn edit_section(
        kind: &str,
        payload: &serde_json::Value,
        number: u32,
        text: &str,
    ) -> Result<
        knobas_adapter_sdk::spi::docs::SectionEdit,
        knobas_adapter_sdk::spi::docs::EditRefused,
    > {
        docs::edit_section(kind, payload, number, text)
    }

    // (#2443) A new page's body: the SDK's default, its plain HTML of the
    // text, which is the fixture's markup.

    #[cfg(since_1_8)]
    fn refused_writes(
        &self,
        asks: &[knobas_adapter_sdk::spi::grants::WriteAsk],
    ) -> Result<view::WithStanding<Vec<knobas_adapter_sdk::spi::grants::RefusedWrite>>, SourceError>
    {
        family::refusals::refused_writes(self, asks)
    }

    #[cfg(since_1_8)]
    fn read_secret(
        &self,
        ask: &knobas_adapter_sdk::spi::passwords::SecretAsk,
    ) -> Result<knobas_adapter_sdk::spi::passwords::SecretAnswer, SourceError> {
        family::passwords::read_secret(self, ask)
    }

    #[cfg(since_1_8)]
    fn passwords_write(
        &self,
        write: knobas_adapter_sdk::spi::passwords::Write,
    ) -> Result<knobas_adapter_sdk::spi::passwords::Written, SourceError> {
        family::passwords::passwords_write(self, write)
    }

    /// A lane's *Test* (#2874) and its *Save* where the gate code changed
    /// (#2875), and from the 1.16.0 build a waiting transfer's *Recover
    /// with changes…* (#2882), the source actions it sends directly;
    /// any other is refused by name, unless `"performs_undeclared"` makes it
    /// answer every one, so a test sees the host refuse it first.
    #[cfg(since_1_15)]
    fn direct_action(
        &self,
        action: knobas_adapter_sdk::spi::direct::DirectAction,
    ) -> Result<knobas_adapter_sdk::spi::direct::DirectAnswer, SourceError> {
        self.healthy()?;
        // A waiting transfer's *Recover with changes…* (#2882), direct only.
        #[cfg(since_1_16)]
        if action.id == recovery::RECOVER_WITH_CHANGES {
            let key = self.key(&action.entity).unwrap_or_default();
            let Some(now) = self.lanes else {
                return Err(SourceError::protocol(format!(
                    "the yard holds no transfer {:?}",
                    action.entity
                )));
            };
            return recovery::recover(key, now, &action);
        }
        if action.id == lane_settings::TEST || action.id == lane_settings::SAVE {
            let answer = if action.id == lane_settings::TEST {
                lane_settings::test(&self.test_asks, &action)?
            } else {
                // A *Save* that changes the gate code (#2875).
                lane_settings::save(&self.test_asks, &action, self.lanes, self.form_fields)?
            };
            return Ok(if self.quotes_secrets {
                lane_settings::quoting(answer, &action)
            } else {
                answer
            });
        }
        if self.performs_undeclared {
            if !self.test_asks.is_empty() {
                let url = format!("{}/undeclared/{}", self.test_asks, action.id);
                fetch::send(knobas_adapter_sdk::http::Method::Put, &url, b"")?;
            }
            return Ok(knobas_adapter_sdk::spi::direct::DirectAnswer::Done { line: None });
        }
        Err(knobas_adapter_sdk::spi::direct::undeclared(
            &self.id, &action.id,
        ))
    }

    #[cfg(since_1_8)]
    fn file_bytes(
        &self,
        entity: &str,
        path: &str,
        commit: Option<&str>,
        sink: &mut knobas_adapter_sdk::ByteSink,
    ) -> Result<view::WithStanding<Option<knobas_adapter_sdk::ByteAnswer>>, SourceError> {
        family::byte_reads::file_bytes(self, entity, path, commit, sink)
    }

    #[cfg(since_1_8)]
    fn artifact_bytes(
        &self,
        entity: &str,
        path: &str,
        sink: &mut knobas_adapter_sdk::ByteSink,
    ) -> Result<Option<knobas_adapter_sdk::ByteAnswer>, SourceError> {
        family::byte_reads::artifact_bytes(self, entity, path, sink)
    }

    #[cfg(since_1_8)]
    fn attachment_bytes(
        &self,
        entity: &str,
        url: &str,
        sink: &mut knobas_adapter_sdk::ByteSink,
    ) -> Result<Option<knobas_adapter_sdk::ByteAnswer>, SourceError> {
        family::byte_reads::attachment_bytes(self, entity, url, sink)
    }

    #[cfg(since_1_8)]
    fn download_attachment(
        &self,
        entity: &str,
        url: &str,
        name: &str,
        sink: &mut knobas_adapter_sdk::DownloadSink,
    ) -> Result<bool, SourceError> {
        family::byte_reads::download_attachment(self, entity, url, name, sink)
    }

    #[cfg(since_1_8)]
    fn read_tree(
        &self,
        repository: &str,
        commit: &str,
        held: &knobas_adapter_sdk::HeldTrees,
        cap: u64,
    ) -> Result<Option<knobas_adapter_sdk::spi::tree::TreeRead>, SourceError> {
        family::code_reads::read_tree(self, repository, commit, held, cap)
    }

    #[cfg(since_1_8)]
    fn read_blob(
        &self,
        repository: &str,
        commit: &str,
        path: &str,
        sink: &mut knobas_adapter_sdk::ByteSink,
    ) -> Result<Option<knobas_adapter_sdk::ByteAnswer>, SourceError> {
        family::byte_reads::read_blob(self, repository, commit, path, sink)
    }

    #[cfg(since_1_8)]
    fn read_archive(
        &self,
        repository: &str,
        commit: &str,
        sink: &mut knobas_adapter_sdk::ByteSink,
    ) -> Result<Option<knobas_adapter_sdk::ByteAnswer>, SourceError> {
        family::byte_reads::read_archive(self, repository, commit, sink)
    }

    #[cfg(since_1_8)]
    fn tree_ask(
        &self,
        entity: &str,
        section: Option<&str>,
        payload: &serde_json::Value,
    ) -> Option<knobas_adapter_sdk::spi::tree::TreeAsk> {
        family::code_reads::tree_ask(self, entity, section, payload)
    }

    #[cfg(since_1_8)]
    fn tree_view(
        &self,
        entity: &str,
        section: Option<&str>,
        payload: &serde_json::Value,
        tree: &knobas_adapter_sdk::spi::tree::StoredTree,
    ) -> Option<view::SourceView> {
        let _ = payload;
        family::code_reads::tree_view(self, entity, section, tree)
    }

    #[cfg(since_1_8)]
    fn view_at_tip(
        &self,
        entity: &str,
        section: Option<&str>,
        payload: &serde_json::Value,
        tip: &str,
    ) -> Result<Option<view::SourceView>, SourceError> {
        let _ = payload;
        family::code_reads::view_at_tip(self, entity, section, tip)
    }

    #[cfg(since_1_8)]
    fn refresh_under(
        &self,
        entity: &str,
        cursor: Option<&str>,
    ) -> Result<knobas_adapter_sdk::spi::UnderAnswer, SourceError> {
        family::code_reads::walks::refresh_under(self, entity, cursor)
    }

    #[cfg(since_1_8)]
    fn view_with_standing(
        &self,
        entity: &str,
        section: Option<&str>,
    ) -> Result<view::WithStanding<Option<view::SourceView>>, SourceError> {
        family::code_reads::view_with_standing(self, entity, section)
    }

    /// A transfer the yard no longer holds drawn from the record knobas
    /// keeps of it (#2808); anything else as `view_with_standing` answers.
    #[cfg(since_1_11)]
    fn view_with_payload(
        &self,
        entity: &str,
        section: Option<&str>,
        payload: &serde_json::Value,
    ) -> Result<view::WithStanding<Option<view::SourceView>>, SourceError> {
        match family::pages::kept_view(self, entity, section, payload) {
            Some(view) => Ok(view::WithStanding::unsaid(Some(view))),
            None => self.view_with_standing(entity, section),
        }
    }

    #[cfg(since_1_5)]
    fn refresh(&self, entity: &str) -> Result<knobas_adapter_sdk::RefreshAnswer, SourceError> {
        use knobas_adapter_sdk::RefreshAnswer;
        self.healthy()?;
        #[cfg(since_1_8)]
        self.ask_who()?;
        let Some(key) = self.key(entity) else {
            return Err(SourceError::protocol(format!(
                "{entity} is not an item of source {:?}",
                self.id
            )));
        };
        if key == builds::OLDER_RUN {
            return Ok(RefreshAnswer::Item(self.run(builds::OLDER_RUN, "41")));
        }
        // A channel of the yard, as it stands now (#2796).
        #[cfg(since_1_11)]
        if let Some(found) = self
            .lanes
            .and_then(|now| channels::read(&self.id, key, now))
        {
            return Ok(RefreshAnswer::Item(found));
        }
        // A kept message is not refreshed (#2843, `messages::kind`).
        #[cfg(since_1_13)]
        if messages::is_kept_item(key) {
            return Ok(RefreshAnswer::NotOffered);
        }
        // A transfer's slip, as its transfer stands now (#2855).
        #[cfg(since_1_21)]
        if let Some(found) = self.lanes.and_then(|now| slips::read(&self.id, key, now)) {
            return Ok(found.map_or(RefreshAnswer::Gone, RefreshAnswer::Item));
        }
        // A lane or a transfer of the yard, as it stands now (#2724), the
        // landed row actions folded in (#2790).
        #[cfg(since_1_8)]
        if let Some(found) = self.lanes.and_then(|now| lanes::read(&self.id, key, now)) {
            return Ok(found.map_or(RefreshAnswer::Gone, RefreshAnswer::Item));
        }
        // A vault's kinds are not refreshed (`passwords::kind_infos`).
        match self
            .corpus()
            .into_iter()
            .find(|item| item.entity.to_string() == entity)
        {
            Some(item) if knobas_adapter_sdk::spi::passwords::is_password_kind(&item.kind) => {
                Ok(RefreshAnswer::NotOffered)
            }
            // A page walked under its parent instead (#2681).
            #[cfg(since_1_8)]
            Some(item) if family::code_reads::walks::walked(self, &item) => {
                Ok(RefreshAnswer::NotOffered)
            }
            found => Ok(found.map_or(RefreshAnswer::Gone, RefreshAnswer::Item)),
        }
    }

    /// A transfer the yard let go, which the mirror holds, is answered from
    /// the mirror's payload in the state `removed` (#2778); anything else as
    /// [`Self::refresh`] answers it.
    #[cfg(since_1_5)]
    fn refresh_with_payload(
        &self,
        entity: &str,
        payload: &serde_json::Value,
    ) -> Result<knobas_adapter_sdk::RefreshAnswer, SourceError> {
        use knobas_adapter_sdk::RefreshAnswer;
        let answer = self.refresh(entity)?;
        #[cfg(since_1_8)]
        if let (RefreshAnswer::Gone, Some(now)) = (&answer, self.lanes)
            && let Some(item) = lanes::let_go(&self.id, payload, now)
        {
            return Ok(RefreshAnswer::Item(item));
        }
        let _ = payload;
        Ok(answer)
    }

    /// The page *Survey desk*'s view of an address (#2726): the yard.
    #[cfg(since_1_9)]
    fn page_view(
        &self,
        address: &knobas_adapter_sdk::spi::page::PageAddress,
    ) -> Result<Option<view::SourceView>, SourceError> {
        self.count(family::pages::PAGE_ASKS)?;
        family::pages::fetched_first(self)?;
        Ok(family::pages::page_view(self, address)?.map(|view| family::pages::zoned(self, view)))
    }

    /// The page's view of an address handed the record knobas keeps of the
    /// transfer it shows (#2808): one the yard's log no longer reaches is
    /// drawn from it.
    #[cfg(since_1_11)]
    fn page_view_with_payload(
        &self,
        address: &knobas_adapter_sdk::spi::page::PageAddress,
        payload: &serde_json::Value,
    ) -> Result<Option<view::SourceView>, SourceError> {
        self.count(family::pages::PAGE_ASKS)?;
        family::pages::fetched_first(self)?;
        let view = family::pages::page_view_with_payload(self, address, payload)?;
        // Handed nothing beside the payload (#3066), from the 1.20.0 build
        // on, with `"draw_handed": true`.
        #[cfg(since_1_20)]
        let view = view.map(|view| family::pages::read_handed(self, view, None));
        Ok(view.map(|view| family::pages::zoned(self, view)))
    }

    /// The view of a transfer's address handed its record and its kept
    /// trace (#2937): an ended one is drawn from them alone.
    #[cfg(since_1_16)]
    fn page_view_with_items(
        &self,
        address: &knobas_adapter_sdk::spi::page::PageAddress,
        payload: &serde_json::Value,
        children: &[knobas_adapter_sdk::spi::page::PageRecord],
    ) -> Result<Option<view::SourceView>, SourceError> {
        self.count(family::pages::PAGE_ASKS)?;
        family::pages::fetched_first(self)?;
        let view = family::pages::page_view_with_items(self, address, payload, children)?;
        // What the read was handed beside the payload (#3066), from the
        // 1.20.0 build on, with `"draw_handed": true`.
        #[cfg(since_1_20)]
        let view = view.map(|view| family::pages::read_handed(self, view, Some(children)));
        Ok(view.map(|view| family::pages::zoned(self, view)))
    }

    /// The rail of the yard's page (#2735).
    #[cfg(since_1_9)]
    fn page_rail(
        &self,
        page: &str,
    ) -> Result<Option<knobas_adapter_sdk::spi::page::PageRail>, SourceError> {
        family::pages::fetched_first(self)?;
        family::pages::page_rail(self, page)
    }

    /// The yard's table past what the mirror keeps, from its log (#2747).
    #[cfg(since_1_9)]
    fn page_older(
        &self,
        address: &knobas_adapter_sdk::spi::page::PageAddress,
        table: &str,
        before: &str,
        count: u32,
    ) -> Result<Option<Vec<SyncItem>>, SourceError> {
        family::pages::page_older(self, address, table, before, count)
    }

    /// The yard's rows a filter left out, by their keys (#2766).
    #[cfg(since_1_9)]
    fn page_rows(
        &self,
        address: &knobas_adapter_sdk::spi::page::PageAddress,
        table: &str,
        keys: &[String],
    ) -> Result<Option<Vec<knobas_adapter_sdk::spi::table::TableRow>>, SourceError> {
        family::pages::page_rows(self, address, table, keys)
    }

    /// The children of a row of a transfer's call tree (#2982).
    #[cfg(since_1_17)]
    fn page_branch(
        &self,
        address: &knobas_adapter_sdk::spi::page::PageAddress,
        key: &str,
    ) -> Result<Option<Vec<knobas_adapter_sdk::spi::call_tree::CallRow>>, SourceError> {
        family::pages::page_branch(self, address, key)
    }

    /// The page drawn from the mirror's transfers (#2738).
    #[cfg(since_1_9)]
    fn page_draw(
        &self,
        address: &knobas_adapter_sdk::spi::page::PageAddress,
        records: &[knobas_adapter_sdk::spi::page::PageRecord],
    ) -> Option<view::SourceView> {
        family::pages::page_draw(self, address, records)
            .map(|view| family::pages::zoned(self, view))
    }

    /// The yard's list drawn from the mirror's transfers, its pills counted
    /// from the mirror's counts (#3060), from the 1.20.0 build on.
    #[cfg(since_1_20)]
    fn page_draw_with_counts(
        &self,
        address: &knobas_adapter_sdk::spi::page::PageAddress,
        records: &[knobas_adapter_sdk::spi::page::PageRecord],
        counts: &[knobas_adapter_sdk::spi::page::RecordCount],
    ) -> Option<view::SourceView> {
        family::pages::page_draw_counted(self, address, records, counts)
            .map(|view| family::pages::zoned(self, view))
    }

    /// The yard's rail drawn from the mirror's transfers (#2739).
    #[cfg(since_1_9)]
    fn rail_draw(
        &self,
        page: &str,
        records: &[knobas_adapter_sdk::spi::page::PageRecord],
    ) -> Option<knobas_adapter_sdk::spi::page::PageRail> {
        family::pages::rail_draw(self, page, records)
    }

    /// A transfer's message (#2842), from the 1.13.0 build on: the bytes of
    /// the loose file its *Messages* tab named.
    #[cfg(since_1_13)]
    fn loose_bytes(
        &self,
        at: &view::LooseAt,
        key: &str,
        payload: Option<&serde_json::Value>,
        sink: &mut knobas_adapter_sdk::ByteSink,
    ) -> Result<Option<knobas_adapter_sdk::LooseAnswer>, SourceError> {
        self.healthy()?;
        // Counted where a test reads it back (#2844).
        self.count(messages::ASKS)?;
        // A flow's picture (#2866), whichever transfer's address asks for it.
        #[cfg(since_1_14)]
        if let Some(answer) = pictures::loose_bytes(key, sink)? {
            return Ok(Some(answer));
        }
        messages::loose_bytes(at, key, payload, sink)
    }

    /// The yard's rail counted from the mirror's counts (#2826), from the
    /// 1.12.0 build on.
    #[cfg(since_1_12)]
    fn rail_draw_with_counts(
        &self,
        page: &str,
        records: &[knobas_adapter_sdk::spi::page::PageRecord],
        counts: &[knobas_adapter_sdk::spi::page::RecordCount],
    ) -> Option<knobas_adapter_sdk::spi::page::PageRail> {
        let _ = records;
        family::pages::rail_counted(self, page, counts)
    }

    /// The notes a view left under `"behind"` (#2666).
    #[cfg(since_1_8)]
    fn follow_up(&self, note: &str) -> Result<(), SourceError> {
        if let Some(done) = family::code_reads::mirror::follow_up(self, note) {
            return done;
        }
        family::follow_up::follow_up(&self.base_url, note)
    }

    /// The pull request's page from its record (#2677).
    #[cfg(since_1_8)]
    fn mirror_view(
        &self,
        entity: &str,
        section: Option<&str>,
        payload: &serde_json::Value,
    ) -> Option<view::SourceView> {
        family::code_reads::mirror::mirror_view(self, entity, section, payload)
    }

    /// The repository's branches and commits from the records under it
    /// (#2677).
    #[cfg(since_1_8)]
    fn mirror_listing(
        &self,
        entity: &str,
        section: Option<&str>,
        payload: &serde_json::Value,
        under: &[serde_json::Value],
    ) -> Option<view::SourceView> {
        family::code_reads::mirror::mirror_listing(self, entity, section, payload, under)
    }

    /// (#1208) A payload's `"survey_query"` string as one `label`
    /// condition, leaving nothing out; a payload without one is not
    /// translated.
    #[cfg(since_1_3)]
    fn translate_query(
        &self,
        view: &serde_json::Value,
    ) -> Result<Option<knobas_adapter_sdk::spi::query::Translation>, SourceError> {
        Ok(view["survey_query"].as_str().map(|query| {
            decoded(serde_json::json!({
                "conditions": [{ "key": "label", "negated": false, "values": [query] }],
                "kept": 1,
                "left_out": [],
            }))
        }))
    }

    /// `Source::download` (1.1.0): the target's bytes into the sink, one
    /// [`builds::CHUNK`] at a time.
    #[cfg(since_1_3)]
    fn download(
        &self,
        entity: &str,
        target: &run::DownloadTarget,
        sink: &mut knobas_adapter_sdk::DownloadSink,
    ) -> Result<bool, SourceError> {
        self.the_run(entity)?;
        let (name, bytes): (String, Box<dyn Iterator<Item = Vec<u8>>>) = match target {
            run::DownloadTarget::Log => {
                let text: String = builds::LOG
                    .iter()
                    .map(|(_, l, _)| format!("{l}\n"))
                    .collect();
                (
                    "run-42.log".into(),
                    Box::new(std::iter::once(text.into_bytes())),
                )
            }
            run::DownloadTarget::File { path } => {
                let text = builds::artifact_text(path).ok_or_else(|| {
                    SourceError::protocol(format!("the run has no artifact file {path:?}"))
                })?;
                let name = path.rsplit('/').next().unwrap_or(path).to_owned();
                (name, Box::new(std::iter::once(text.as_bytes().to_vec())))
            }
            run::DownloadTarget::Folder { .. } | run::DownloadTarget::All => {
                let chunks = self.download_mib * (1 << 20) / builds::CHUNK as u64;
                let chunk = vec![b'q'; builds::CHUNK];
                (
                    "artifacts.zip".into(),
                    Box::new((0..chunks).map(move |_| chunk.clone())),
                )
            }
        };
        sink.start(&name).map_err(refused)?;
        for chunk in bytes {
            sink.write(&chunk).map_err(refused)?;
        }
        Ok(true)
    }
}

impl Fixture {
    /// One more ask counted under `name` in the kept memory, where the config
    /// says `"kept_script": true` (#2844), for a test to read back with
    /// `kept:get`: the byte reads ([`messages::ASKS`]), and from the 1.16.0
    /// build the page's views (`family::pages::PAGE_ASKS`, #2942).
    #[cfg(since_1_9)]
    fn count(&self, name: &str) -> Result<(), SourceError> {
        if self.kept_script {
            let asked: u64 = knobas_adapter_sdk::memory::get_text(name)
                .and_then(|n| n.trim().parse().ok())
                .unwrap_or(0);
            knobas_adapter_sdk::memory::set_text(name, &(asked + 1).to_string())
                .map_err(SourceError::protocol)?;
        }
        Ok(())
    }

    /// `Ok` for the fixture's run; a protocol error naming anything else.
    fn the_run(&self, entity: &str) -> Result<(), SourceError> {
        if self.is_run(entity) {
            Ok(())
        } else {
            Err(SourceError::protocol(format!(
                "{entity} is not a run of the fixture"
            )))
        }
    }
}

knobas_adapter_sdk::export!(Fixture);
