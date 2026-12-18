//! The fixture's yard (#2724, spec #2719): what its adapter page is about,
//! modelled on the frame of `mockups/orchestra/` with invented names. A
//! **lane** is the parent, as a scenario is there, and a **transfer** is an
//! item under it, as a process is: it starts, walks its steps and ends.
//!
//! Synced when the config says `"lanes": true`, in the 1.8.0 build and
//! later. Nothing is stored: every transfer is a function of the clock, so
//! the yard moves with no server. The clock is the one the component reads
//! (`wasi:clocks/wall-clock`), or the instant the config's `"now"` pins,
//! which is how a test runs it forward.
//!
//! * **The lanes** are [`LANES`]. Each starts a transfer every so many
//!   seconds, numbered by its start: transfer `reefer-<n>` started at
//!   `n × 20` s after the epoch. The yard holds the transfers that started
//!   within the last [`HELD_SECS`]; an older one is gone, and a refresh of
//!   it says so.
//! * **A transfer** runs one of [`FLOWS`] (its group), a step every
//!   [`STEP_SECS`], and rests in one of five states: `running` (`info`),
//!   `done` (`ok`), `waiting` (`warn`), `failed` (`err`) and `paused`
//!   (`muted`). Which it comes to is fixed by its number ([`FATES`]), so
//!   every lane holds each of them within a few minutes. `done` and
//!   `failed` have ended and carry a finished instant; `waiting` and
//!   `paused` stay where they stopped until the yard lets them go.
//! * **A transfer the yard let go** stays in the mirror (#2778), as a
//!   process an integration server's housekeeping removed: in a sixth state,
//!   `removed` (`muted`), rebuilt from its payload ([`let_go`]). A refresh
//!   handed the payload the mirror holds answers it so, and so does a run
//!   from a cursor that was following it. A refresh handed no payload finds
//!   it gone.
//! * **A full sync** keeps every transfer that is running or asks for a
//!   person (waiting, failed, paused) and the newest [`KEEP_NEWEST`] of each
//!   lane, so the transfer kind is not exhaustive.
//! * **A run from a cursor** reads its running transfers again until they
//!   have ended: it hands each that was running at the cursor's instant and
//!   has moved since (`removed`, once the yard let it go), and each that
//!   started since and is kept. The cursor
//!   is `<items>@<unix seconds>`, the static corpus's count and the instant
//!   the run read; a run that hands nothing hands its cursor back. It also
//!   hands each transfer a write landed on that has moved since.
//! * **A backfill** (#2821, from the 1.12.0 build on) is handed the cursor
//!   it discards, and hands a full sync's transfers and then each one a run
//!   from that cursor would hand that the full sync does not ([`anew`]): a
//!   transfer it was following that ended out of the full sync's keep, or
//!   that the yard let go (`removed`). A cursor it cannot read, it walks
//!   without.
//! * **A write that lands** (#2748, #2790) is kept in the source's kept
//!   memory as what it did and its instant ([`land`]), never as a state.
//!   From that instant the transfer walks on by the clock: *Pause* holds it
//!   at its step, and *Resume* or *Retry…* runs its step again and walks
//!   the rest, a step every [`STEP_SECS`], to rest `done`. Every read (the
//!   page, a refresh, a sync, a run) folds the writes in, so all of them
//!   agree.
//! * **A stopped channel** (#2802, from the 1.11.0 build on): a transfer
//!   whose walk reaches a step that uses a channel (`channels::of`) while
//!   that channel is stopped waits there, on it, from the step's middle,
//!   until a write moves it or the yard lets it go: the channel running
//!   again does not walk it on. *Recover* runs its step again and walks the
//!   rest, as *Retry…* does a failed one's, without asking the step's
//!   channel again. Every other step a write's walk reaches asks its
//!   channel, so a *Restart…* or *Retry…* while a channel is stopped waits
//!   at the step that uses it, as the clock's walk does.
//! * **Recovery writes** (#2795): *Skip the step…* walks on from the step
//!   after the one it stopped at, as if that had worked, to rest `done`;
//!   *Abort…* ends it where it stands, in a seventh state, [`ABORTED`]
//!   (`muted`, finished, kept a week); *Restart…* (#2813) walks an aborted
//!   or done one again from its first step, to rest `done`; *Delete…*
//!   makes the yard forget it: from the write's instant no read finds
//!   it, its log neither, a refresh answers gone even handed the
//!   mirror's payload, and a run from a cursor hands it deleted, so
//!   knobas tombstones it.
//! * **A transfer's trace** ([`trace`], #2790) is derived from the clock
//!   and the writes, never kept: an entry heading each step it reached, one
//!   for each write, and one for how it came to rest (`ok` done, `err`
//!   failed at its step, `warn` waiting, `muted` paused). Instants are to
//!   the millisecond and only grow, so two reads at one clock agree and a
//!   later clock only adds entries at the end.
//! * **Two flows with a loop** (#2859, spec #2857, from the 1.14.0 build
//!   on), by the number of a rail transfer ([`LOOPED`]): of any twenty in a
//!   row, as many as the yard holds at once, two walk [`COUNT`] to its end
//!   and one fails in its third pass, and one walks [`TALLY`] and fails in
//!   its last pass, its trace 527 entries long. Every other transfer walks
//!   as in the older builds. A step of a looped flow is named by its place
//!   in the flow and its pass ([`Spot`]), so a row's *step 3 of 5* stays the
//!   flow's. What each entry of a trace changed is `crate::variables`'.
//! * **Two paths at once** (#2964, from the 1.17.0 build on): of any twenty
//!   rail transfers in a row, one ([`PAIRED`]) walks a `Discharge` whose
//!   `Lift` begins while its `Unlash` runs ([`AT_ONCE`]). Each says what it
//!   did in turn, so the two steps' entries interleave, as an engine that
//!   runs two paths of a process at once writes them. It comes to rest as
//!   its number says, as every other transfer does.
//! * **The clock moves** by the seconds the kept memory holds under
//!   [`AHEAD`], added to the pinned or wall-clock instant: a test sets it
//!   through `"kept_script"` (`kept:set yard-ahead 600`), since a changed
//!   `"now"` is a changed config and starts the kept memory, and with it
//!   the landed writes, anew.

use chrono::{DateTime, TimeZone, Utc};
use knobas_adapter_sdk::SyncItem;
use knobas_adapter_sdk::memory;
use knobas_adapter_sdk::spi::{
    EntityRef, KindInfo, KindPaths, ParentPath, PayloadPath, StatePath, StateValue, Tone,
};
use serde_json::{Value, json};

/// The parent kind.
pub const LANE: &str = "lane";
/// The item kind.
pub const TRANSFER: &str = "transfer";

/// `(key, name, seconds between starts)` per lane. The reefer lane starts
/// one more often than any transfer can rest, so something always runs.
pub const LANES: [(&str, &str, i64); 3] = [
    ("reefer", "Reefer lane", 20),
    ("feeder", "Feeder lane", 45),
    ("rail", "Rail lane", 90),
];

/// `(group, steps)` per flow a transfer runs.
#[cfg(not(since_1_14))]
pub const FLOWS: [(&str, &[&str]); 3] = [
    ("Discharge", &["Berth", "Unlash", "Lift", "Stack"]),
    ("Load", &["Pick", "Lift", "Lash", "Seal", "Sail"]),
    ("Restow", &["Unlash", "Lift", "Lash"]),
];
/// `(group, steps)` per flow a transfer runs, with the two that loop
/// (#2859), which only [`LOOPED`]'s transfers run.
#[cfg(since_1_14)]
pub const FLOWS: [(&str, &[&str]); 5] = [
    ("Discharge", &["Berth", "Unlash", "Lift", "Stack"]),
    ("Load", &["Pick", "Lift", "Lash", "Seal", "Sail"]),
    ("Restow", &["Unlash", "Lift", "Lash"]),
    (COUNT, &["Open", "Locate", "Scan", "Compare", "Close"]),
    (TALLY, &["Unload", "Zero", "Place", "Weigh"]),
];

/// The flow that counts a lane's twelve bays, three steps a bay (#2859).
#[cfg(since_1_14)]
pub const COUNT: &str = "Count";
/// The flow that weighs 130 boxes, two steps a box (#2859).
#[cfg(since_1_14)]
pub const TALLY: &str = "Tally";

/// Which rail transfers run a flow with a loop (#2859), by the remainder of
/// their number by 20: the flow, what they come to and, for one that fails,
/// where. Twenty rail transfers start in the half hour the yard holds one,
/// so it always holds one of each line. None runs across the full hour or
/// half hour, where the tests pin the clock.
#[cfg(since_1_14)]
const LOOPED: [(i64, &str, Fate, Spot); 4] = [
    (1, COUNT, Fate::Done, Spot::step(5)),
    (6, COUNT, Fate::Failed, Spot::pass(4, 3)),
    (11, COUNT, Fate::Done, Spot::step(5)),
    (14, TALLY, Fate::Failed, Spot::pass(4, 130)),
];

/// Which rail transfers walk two paths at once (#2964), by the remainder of
/// their number by 20: a `Discharge` whose [`AT_ONCE`] steps run side by
/// side. Twenty rail transfers start in the half hour the yard holds one,
/// so it always holds one, and it starts 270 s before the full hour and the
/// half hour the tests pin, so its 40 s are over by then. Its flow is forced
/// to `Discharge`; the seed gives it that flow at noon and at 12:30, the
/// instants the host's tests compare builds at, but not at every instant, so
/// the yard's rows of the 1.17.0 build and an older one agree only there.
#[cfg(since_1_17)]
const PAIRED: i64 = 17;

/// The two steps of a [`PAIRED`] transfer's `Discharge` that run at once:
/// the second begins while the first runs, and each then says once more
/// what it did, the first before the second (#2964).
#[cfg(since_1_17)]
pub const AT_ONCE: (&str, &str) = ("Unlash", "Lift");

/// A place in a transfer's walk: a step of its flow, from 1, and the pass of
/// the loop the step is walked in, from 1, `None` outside a loop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spot {
    pub step: usize,
    pub pass: Option<usize>,
}

impl Spot {
    /// Step `step`, outside a loop.
    pub const fn step(step: usize) -> Self {
        Self { step, pass: None }
    }

    /// Step `step` in pass `pass` of the loop.
    #[cfg(since_1_14)]
    pub const fn pass(step: usize, pass: usize) -> Self {
        Self {
            step,
            pass: Some(pass),
        }
    }
}

/// How a flow is walked: each of its steps once, but for a loop's, which are
/// walked in turn, pass after pass. A walk's **places** count each step
/// walked, from 1, so a flow without a loop has as many as it has steps.
#[derive(Clone, Copy, Debug)]
pub struct Course {
    pub steps: &'static [&'static str],
    /// The first and the last step the loop repeats, and its passes.
    pub repeats: Option<(usize, usize, usize)>,
    /// How long one step takes, in seconds.
    pub step_secs: i64,
}

impl Course {
    /// The course of flow `flow`; `None` for no flow of the yard's.
    pub fn of(flow: &str) -> Option<Self> {
        let (_, steps) = FLOWS.iter().find(|(name, _)| *name == flow)?;
        #[cfg(since_1_14)]
        match flow {
            COUNT => {
                return Some(Self {
                    steps,
                    repeats: Some((2, 4, 12)),
                    step_secs: STEP_SECS,
                });
            }
            // A second a step: its 262 steps end well within the half hour.
            TALLY => {
                return Some(Self {
                    steps,
                    repeats: Some((3, 4, 130)),
                    step_secs: 1,
                });
            }
            _ => {}
        }
        Some(Self {
            steps,
            repeats: None,
            step_secs: STEP_SECS,
        })
    }

    /// How many places the walk has.
    pub fn places(&self) -> usize {
        match self.repeats {
            Some((first, last, passes)) => self.steps.len() + (last + 1 - first) * (passes - 1),
            None => self.steps.len(),
        }
    }

    /// What stands at place `place`, the walk's last place past its end.
    pub fn at(&self, place: usize) -> Spot {
        let place = place.clamp(1, self.places());
        let Some((first, last, passes)) = self.repeats else {
            return Spot::step(place);
        };
        let long = last + 1 - first;
        if place < first {
            return Spot::step(place);
        }
        let into = place - first;
        if into < long * passes {
            return Spot {
                step: first + into % long,
                pass: Some(into / long + 1),
            };
        }
        Spot::step(place - long * (passes - 1))
    }

    /// The place `spot` stands at: [`Self::at`]'s other way.
    pub fn place(&self, spot: Spot) -> usize {
        let Some((first, last, passes)) = self.repeats else {
            return spot.step;
        };
        let long = last + 1 - first;
        match spot.pass {
            Some(pass) => spot.step + long * (pass.min(passes) - 1),
            None if spot.step > last => spot.step + long * (passes - 1),
            None => spot.step,
        }
    }

    /// The name of the step at place `place`.
    pub fn name(&self, place: usize) -> &'static str {
        self.steps[self.at(place).step - 1]
    }

    /// `n` steps' time.
    fn secs(&self, n: usize) -> i64 {
        i64::try_from(n).unwrap_or(0) * self.step_secs
    }
}

/// The state of a transfer the yard let go, which the mirror keeps (#2778).
pub const REMOVED: &str = "removed";

/// The state of a transfer the reader aborted (#2795): it ended where it
/// stood. Only a write brings a transfer there.
pub const ABORTED: &str = "aborted";

/// How long one step takes, but a `Tally`'s (#2859), which takes a second.
pub const STEP_SECS: i64 = 10;

/// How far back the yard holds transfers: half an hour.
pub const HELD_SECS: i64 = 1800;

/// How far back the yard's log reaches (#2747): two hours. A transfer older
/// than the yard holds is still read from it, past what the mirror keeps,
/// and its address opens; before the log's start there is none.
pub const HISTORY_SECS: i64 = 7200;

/// How many of each lane's newest transfers a full sync keeps, whatever
/// their state.
pub const KEEP_NEWEST: usize = 5;

/// What a transfer comes to, by its place in a cycle of twelve.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Fate {
    Done,
    Failed,
    Waiting,
    Paused,
}

const FATES: [Fate; 12] = [
    Fate::Done,
    Fate::Done,
    Fate::Failed,
    Fate::Done,
    Fate::Done,
    Fate::Waiting,
    Fate::Done,
    Fate::Done,
    Fate::Paused,
    Fate::Done,
    Fate::Done,
    Fate::Done,
];

/// The two kinds, for the descriptor.
pub fn kinds() -> [KindInfo; 2] {
    [
        KindInfo {
            id: LANE.into(),
            label: "Lane".into(),
            plural: "Lanes".into(),
            monogram: "LN".into(),
            full_sync_exhaustive: true,
            refreshes: true,
            title_stays_in_mirror: false,
            searchable: true,
        },
        KindInfo {
            id: TRANSFER.into(),
            label: "Transfer".into(),
            plural: "Transfers".into(),
            monogram: "TF".into(),
            // A window: the done ones past the newest few are left out.
            full_sync_exhaustive: false,
            refreshes: true,
            title_stays_in_mirror: false,
            searchable: true,
        },
    ]
}

/// Where a transfer keeps its lane, its state, its start and finish, and
/// its group.
pub fn payload_paths() -> KindPaths {
    let at = |key: &str| vec![PayloadPath::of([key])];
    KindPaths {
        kind: TRANSFER.into(),
        parent: vec![ParentPath {
            kind: LANE.into(),
            at: PayloadPath::of(["lane"]),
            names: vec![PayloadPath::of(["name"])],
            key: vec![PayloadPath::of(["key"])],
        }],
        state: vec![StatePath {
            at: PayloadPath::of(["state"]),
            open: false,
            text_at: None,
            values: vec![
                StateValue::of("running", Tone::Info),
                StateValue::of("done", Tone::Ok),
                StateValue::of("waiting", Tone::Warn),
                StateValue::of("failed", Tone::Err),
                StateValue::of("paused", Tone::Muted),
                StateValue::of(REMOVED, Tone::Muted),
                StateValue::of(ABORTED, Tone::Muted),
            ],
        }],
        started: at("started"),
        finished: at("finished"),
        group: at("flow"),
        // A finished transfer leaves the mirror (#2751, ADR-0068): a done
        // one after a day and a failed one after a week, unless the reader
        // keeps them otherwise. Waiting and paused ones have not finished.
        expiry: Some(knobas_adapter_sdk::spi::expiry::Expiry {
            finished: at("finished"),
            rest: vec![
                knobas_adapter_sdk::spi::expiry::Rest {
                    value: "done".into(),
                    keep: knobas_adapter_sdk::spi::expiry::Keep::Day,
                },
                knobas_adapter_sdk::spi::expiry::Rest {
                    value: "failed".into(),
                    keep: knobas_adapter_sdk::spi::expiry::Keep::Week,
                },
                // One the yard let go is kept as a failed one is (#2778).
                knobas_adapter_sdk::spi::expiry::Rest {
                    value: REMOVED.into(),
                    keep: knobas_adapter_sdk::spi::expiry::Keep::Week,
                },
                // One the reader aborted has ended there (#2795).
                knobas_adapter_sdk::spi::expiry::Rest {
                    value: ABORTED.into(),
                    keep: knobas_adapter_sdk::spi::expiry::Keep::Week,
                },
            ],
            group: Some(knobas_adapter_sdk::spi::expiry::ExpiryGroup {
                label: "Flow".into(),
                at: at("flow"),
            }),
        }),
        // The page's nav entry counts the transfers that wait for the reader
        // and the ones that failed (#2741).
        nav_counts: vec![Tone::Warn, Tone::Err],
        // A failed transfer is unread until the reader opens or marks it
        // (#3020): the rail's failed counts name it (`family::pages`). Sent
        // by every build, and dropped by the host from one built before
        // 1.21.0.
        unread: vec![Tone::Err],
        // A transfer opens on the page at its own address (#2740), the one
        // a row of the yard's table opens: `transfer/<key>`.
        opens_at: Some(knobas_adapter_sdk::spi::page::OpensAt {
            page: crate::ROLE.into(),
            path: "transfer/{key}".into(),
            // Its kept trace is handed beside it (#2937).
            #[cfg(since_1_16)]
            with: vec![crate::traces::TRACE.into()],
            #[cfg(not(since_1_16))]
            with: Vec::new(),
            // The channel it waits on is handed beside it (#3066), by the key
            // its payload builds: `channel-` and the channel's reference.
            #[cfg(since_1_20)]
            beside: vec![knobas_adapter_sdk::spi::page::Beside {
                kind: crate::channels::CHANNEL.into(),
                key: vec![
                    knobas_adapter_sdk::spi::page::KeyPart::Text(crate::channels::PREFIX.into()),
                    knobas_adapter_sdk::spi::page::KeyPart::At(vec![PayloadPath::of(["waits_on"])]),
                ],
            }],
            #[cfg(not(since_1_20))]
            beside: Vec::new(),
        }),
        ..KindPaths::default()
    }
}

/// What the kept memory holds the landed writes under (#2790): a line per
/// write, `<transfer key> <act>@<unix seconds>`, oldest first.
const LANDED: &str = "yard-landed";

/// What the kept memory holds the clock's lead under, in seconds (#2790).
pub const AHEAD: &str = "yard-ahead";

/// The landed channel writes a walk reads once (#2802): the 1.11.0 build's
/// channels; nothing before, where no channel stops a transfer.
#[cfg(since_1_11)]
type ChannelWrites = String;
#[cfg(not(since_1_11))]
type ChannelWrites = ();

/// The landed channel writes, read for one walk.
#[cfg(since_1_11)]
fn channel_writes() -> ChannelWrites {
    crate::channels::kept()
}
#[cfg(not(since_1_11))]
fn channel_writes() -> ChannelWrites {}

/// What a write that landed on a transfer did (#2748).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Pause,
    Resume,
    Retry,
    /// *Skip the step…* (#2795): walks on past the step it stopped at.
    Skip,
    /// *Abort…* (#2795): ends it where it stands, `aborted`.
    Abort,
    /// *Restart…* (#2813): walks it again from its first step.
    Restart,
    /// *Delete…* (#2795): the yard forgets it.
    Delete,
    /// *Recover* (#2802): runs the step a waiting one stopped at again.
    Recover,
}

impl Act {
    const ALL: [(Act, &'static str); 8] = [
        (Act::Pause, "pause"),
        (Act::Resume, "resume"),
        (Act::Retry, "retry"),
        (Act::Skip, "skip"),
        (Act::Abort, "abort"),
        (Act::Restart, "restart"),
        (Act::Delete, "delete"),
        (Act::Recover, "recover"),
    ];

    #[cfg_attr(not(since_1_9), allow(dead_code))]
    fn word(self) -> &'static str {
        Self::ALL
            .iter()
            .find(|(act, _)| *act == self)
            .map_or("", |(_, word)| word)
    }

    fn of(word: &str) -> Option<Self> {
        Self::ALL
            .iter()
            .find(|(_, w)| *w == word)
            .map(|(act, _)| *act)
    }
}

/// Every *Delete…* that landed (#2795), `(transfer key, instant)`.
fn forgotten() -> Vec<(String, i64)> {
    written()
        .landed
        .iter()
        .filter(|(_, act, _)| *act == Act::Delete)
        .map(|(key, _, at)| (key.clone(), *at))
        .collect()
}

/// What a walk folds in from the kept memory (#2802): the transfer writes
/// that landed and the channel writes.
struct Kept {
    landed: Vec<(String, Act, i64)>,
    channel_writes: ChannelWrites,
}

thread_local! {
    /// The kept memory as [`once`] read it for the list it is reading, so a
    /// list of a hundred transfers asks the host twice, not twice a row.
    static ONCE: std::cell::RefCell<Option<std::rc::Rc<Kept>>> =
        const { std::cell::RefCell::new(None) };
}

/// What the kept memory holds now: as [`once`] read it inside one, else
/// read from the host.
fn written() -> std::rc::Rc<Kept> {
    ONCE.with(|once| once.borrow().clone()).unwrap_or_else(|| {
        std::rc::Rc::new(Kept {
            landed: all_landed(),
            channel_writes: channel_writes(),
        })
    })
}

/// `read`, with the kept memory read once for all of it (#2802): a list
/// walks every transfer it holds, and each walk folds in the kept writes.
/// Nothing lands inside a read, so one reading holds for it.
fn once<R>(read: impl FnOnce() -> R) -> R {
    if ONCE.with(|once| once.borrow().is_some()) {
        return read();
    }
    let now = written();
    ONCE.with(|once| *once.borrow_mut() = Some(now));
    let answer = read();
    ONCE.with(|once| *once.borrow_mut() = None);
    answer
}

/// `read`, with `landed` as the writes the kept memory holds and no channel
/// written: a unit test on the host target, where the memory's import is not.
#[cfg(all(test, since_1_14))]
pub(crate) fn with_landed<R>(landed: &[(&str, Act, i64)], read: impl FnOnce() -> R) -> R {
    let landed = landed
        .iter()
        .map(|(key, act, at)| ((*key).to_owned(), *act, *at));
    let kept = Kept {
        landed: landed.collect(),
        channel_writes: ChannelWrites::default(),
    };
    ONCE.with(|once| *once.borrow_mut() = Some(std::rc::Rc::new(kept)));
    let answer = read();
    ONCE.with(|once| *once.borrow_mut() = None);
    answer
}

/// Every write that landed, `(transfer key, act, instant)`, oldest first.
fn all_landed() -> Vec<(String, Act, i64)> {
    memory::get_text(LANDED)
        .unwrap_or_default()
        .lines()
        .filter_map(|line| {
            let (key, rest) = line.split_once(' ')?;
            let (act, at) = rest.split_once('@')?;
            Some((key.to_owned(), Act::of(act)?, at.parse().ok()?))
        })
        .collect()
}

/// The writes that landed on transfer `key`, oldest first.
fn landed(key: &str) -> Vec<(Act, i64)> {
    let mut of_key: Vec<(Act, i64)> = written()
        .landed
        .iter()
        .filter(|(k, _, _)| k == key)
        .map(|(_, act, at)| (*act, *at))
        .collect();
    of_key.sort_by_key(|(_, at)| *at);
    of_key
}

/// Keep that `act` landed on transfer `key` at `at` (#2790).
///
/// # Errors
///
/// The kept memory's refusal, as the host words it.
#[cfg_attr(not(since_1_9), allow(dead_code))]
pub fn land(key: &str, act: Act, at: i64) -> Result<(), String> {
    let mut kept = memory::get_text(LANDED).unwrap_or_default();
    kept.push_str(&format!("{key} {}@{at}\n", act.word()));
    memory::set_text(LANDED, &kept)
}

/// The instant the yard stands at: the config's `"now"`, or the wall clock,
/// moved on by the seconds kept under [`AHEAD`].
///
/// # Errors
///
/// A `"now"` that is not an RFC 3339 instant, named.
pub fn now(config: &Value) -> Result<i64, String> {
    let ahead: i64 = memory::get_text(AHEAD)
        .and_then(|secs| secs.trim().parse().ok())
        .unwrap_or(0);
    clock(config).map(|now| now.saturating_add(ahead))
}

fn clock(config: &Value) -> Result<i64, String> {
    match config.get("now") {
        None => {
            let wall = wasip2::clocks::wall_clock::now();
            Ok(i64::try_from(wall.seconds).unwrap_or(i64::MAX))
        }
        Some(Value::String(text)) => DateTime::parse_from_rfc3339(text)
            .map(|t| t.timestamp())
            .map_err(|e| format!("config now {text:?} is not an RFC 3339 instant: {e}")),
        Some(other) => Err(format!("config now must be an instant, got {other}")),
    }
}

fn instant(secs: i64) -> DateTime<Utc> {
    Utc.timestamp_opt(secs, 0).single().unwrap_or_default()
}

/// The instant `secs` in RFC 3339, as a payload spells it.
pub(crate) fn spelled(secs: i64) -> String {
    instant(secs).to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

/// The instant `ms` (Unix milliseconds) in RFC 3339 to the millisecond, as
/// a trace entry spells it (#2790).
#[cfg_attr(world = "1.8", allow(dead_code))]
pub(crate) fn spelled_ms(ms: i64) -> String {
    Utc.timestamp_millis_opt(ms)
        .single()
        .unwrap_or_default()
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

/// A number's bits stirred, so neighbours differ (splitmix64's finish).
pub(crate) fn stir(mut x: u64) -> u64 {
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

/// One lane's item.
pub fn lane(source: &str, (key, name, _): (&str, &str, i64)) -> SyncItem {
    SyncItem {
        entity: EntityRef::new(source, &format!("lane-{key}")),
        kind: LANE.into(),
        title: name.into(),
        body_text: format!("{name}: a transfer every few seconds"),
        author: None,
        updated_at: Utc.with_ymd_and_hms(2026, 11, 30, 8, 0, 0).single(),
        payload: payload(key, name),
        web_url: None,
        deleted: false,
    }
}

/// A lane's payload: its key and name, and from the 1.15.0 build its
/// settings (#2872) and their versions (#2876), so a save or a revert that
/// lands changes the lane in the mirror, and whether its gate code is set
/// (#2875), never the code.
fn payload(key: &str, name: &str) -> Value {
    #[cfg_attr(not(since_1_15), allow(unused_mut))]
    let mut payload = json!({ "key": format!("lane-{key}"), "name": name });
    #[cfg(since_1_15)]
    if let Some(settings) = crate::lane_settings::Settings::of(key) {
        payload["settings"] = settings.to_json();
    }
    #[cfg(since_1_15)]
    if let Some(history) = crate::lane_settings::History::of(key) {
        payload["versions"] = history.to_json();
        // Whether its gate code is set, never the code (#2875).
        payload["gate"] = serde_json::Value::Bool(crate::lane_settings::gate_set(key));
    }
    payload
}

/// Every lane's item.
pub fn lanes(source: &str) -> Vec<SyncItem> {
    LANES.iter().map(|l| lane(source, *l)).collect()
}

/// One transfer: its lane, by its place in [`LANES`], and its number.
#[derive(Clone, Debug)]
struct Transfer {
    lane: usize,
    number: i64,
}

/// Where a transfer stands at an instant.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Standing {
    state: &'static str,
    /// Its place in its walk ([`Course`]), from 1.
    place: usize,
    /// When it came to this state and place.
    since: i64,
    finished: Option<i64>,
    /// The channel it waits on (#2802): the one its step uses, which was
    /// stopped when it reached the step. `None` for any other standing.
    on: Option<&'static str>,
}

impl Standing {
    /// Waiting at `place` on channel `on` (#2802), since `calls`, the middle
    /// of the step, where it called the stopped channel.
    #[cfg(since_1_11)]
    fn waiting_on(place: usize, calls: i64, on: &'static str) -> Self {
        Self {
            state: "waiting",
            place,
            since: calls,
            finished: None,
            on: Some(on),
        }
    }
}

impl Transfer {
    fn started(&self) -> i64 {
        self.number * LANES[self.lane].2
    }

    fn seed(&self) -> u64 {
        stir(((self.lane as u64) << 48) ^ self.number.unsigned_abs())
    }

    /// Its line of [`LOOPED`], where it runs a flow with a loop (#2859).
    #[cfg(since_1_14)]
    fn looped(&self) -> Option<&'static (i64, &'static str, Fate, Spot)> {
        (LANES[self.lane].0 == "rail")
            .then(|| LOOPED.iter().find(|l| l.0 == self.number.rem_euclid(20)))
            .flatten()
    }

    /// Whether it walks two paths at once (#2964): a [`PAIRED`] rail one.
    #[cfg(since_1_17)]
    fn paired(&self) -> bool {
        LANES[self.lane].0 == "rail" && self.number.rem_euclid(20) == PAIRED
    }

    /// The name of its flow.
    fn flow(&self) -> &'static str {
        #[cfg(since_1_14)]
        if let Some((_, flow, ..)) = self.looped() {
            return flow;
        }
        #[cfg(since_1_17)]
        if self.paired() {
            return "Discharge";
        }
        FLOWS[usize::try_from(self.seed() % 3).unwrap_or(0)].0
    }

    fn course(&self) -> Course {
        Course::of(self.flow()).expect("a transfer runs a flow of the yard's")
    }

    fn fate(&self) -> Fate {
        #[cfg(since_1_14)]
        if let Some((_, _, fate, _)) = self.looped() {
            return *fate;
        }
        let place = self.number.rem_euclid(12) + 5 * self.lane as i64;
        FATES[usize::try_from(place.rem_euclid(12)).unwrap_or(0)]
    }

    /// The place it fails or stops at: one of its last two, never before
    /// the third, so the newest of the reefer lane is always running; a
    /// looped one's is its line's.
    fn stops_at(&self) -> usize {
        #[cfg(since_1_14)]
        if let Some((_, _, _, at)) = self.looped() {
            return self.course().place(*at);
        }
        let steps = self.course().steps.len();
        (steps - usize::try_from((self.seed() >> 8) % 2).unwrap_or(0)).max(3)
    }

    /// Whether the yard holds it at `now`: started, and not too long ago.
    fn held(&self, now: i64) -> bool {
        self.started() <= now && self.started() > now - HELD_SECS && !self.deleted_by(now)
    }

    /// Whether a *Delete…* landed on it by `now` (#2795): the yard has
    /// forgotten it, its log too, and every read leaves it out.
    fn deleted_by(&self, now: i64) -> bool {
        self.deleted_in(&forgotten(), now)
    }

    /// [`Self::deleted_by`] against `forgotten`, the deletes read once for
    /// a whole list: a read per transfer is a host call per row.
    fn deleted_in(&self, forgotten: &[(String, i64)], now: i64) -> bool {
        let (key, start) = (self.key(), self.started());
        forgotten
            .iter()
            .any(|(k, at)| *k == key && (start..=now).contains(at))
    }

    /// It as a run hands a transfer the yard forgot (#2795): deleted.
    fn forgotten(&self, source: &str, now: i64) -> SyncItem {
        SyncItem {
            deleted: true,
            ..self.item(source, now)
        }
    }

    /// Where it stands at `now`, the writes that landed by then folded in.
    fn standing(&self, now: i64) -> Standing {
        self.walk(now, &mut Trace::unkept(self))
    }

    /// What its variables are derived from (#2859).
    #[cfg(since_1_14)]
    fn about(&self) -> crate::variables::About {
        crate::variables::About {
            flow: self.flow(),
            seed: self.seed(),
            container: self.container(),
            bay: self.bay(),
            fails: self.fate() == Fate::Failed,
            #[cfg(since_1_17)]
            paired: self.paired(),
        }
    }

    /// The bay it is stowed at, from 1.
    fn bay(&self) -> i64 {
        i64::try_from((self.seed() >> 28) % 40).unwrap_or(0) + 1
    }

    /// Its trace at `now` (#2790), each entry with what it changed.
    fn trace(&self, now: i64) -> Vec<Entry> {
        let mut trace = Trace::new(self);
        self.walk(now, &mut trace);
        trace.filled()
    }

    /// Where it stands at `now`, its way there written to `trace` (#2790):
    /// the clock's walk up to the first write that landed, then each write
    /// and the walk it starts, up to the next.
    fn walk(&self, now: i64, trace: &mut Trace) -> Standing {
        let start = self.started();
        let writes: Vec<(Act, i64)> = landed(&self.key())
            .into_iter()
            .filter(|(_, at)| (start..=now).contains(at))
            .collect();
        let first = writes.first().map_or(now, |(_, at)| *at);
        let mut standing = self.by_clock(first, &written().channel_writes);
        trace.by_clock(self, &standing);
        for (at, (act, when)) in writes.iter().enumerate() {
            let until = writes.get(at + 1).map_or(now, |(_, next)| *next);
            let place = standing.place;
            standing = match act {
                Act::Pause => {
                    trace.wrote(*when, "muted", place, "Paused by the reader");
                    Standing {
                        state: "paused",
                        place,
                        since: *when,
                        finished: None,
                        on: None,
                    }
                }
                Act::Resume | Act::Retry | Act::Recover => {
                    let words = match act {
                        Act::Retry => "Retried by the reader",
                        Act::Recover => "Recovered by the reader",
                        _ => "Resumed by the reader",
                    };
                    trace.wrote(*when, "info", place, words);
                    self.run_from(place, (*when, until), *act == Act::Recover, trace)
                }
                Act::Skip => {
                    trace.wrote(*when, "info", place, "Skipped by the reader");
                    self.run_from(place + 1, (*when, until), false, trace)
                }
                Act::Abort => {
                    let name = self.course().name(place);
                    trace.wrote(*when, "muted", place, "Aborted by the reader");
                    trace.rested(*when, "muted", place, format!("Aborted at {name}."));
                    Standing {
                        state: ABORTED,
                        place,
                        since: *when,
                        finished: Some(*when),
                        on: None,
                    }
                }
                Act::Restart => {
                    trace.wrote(*when, "info", place, "Restarted by the reader");
                    self.run_from(1, (*when, until), false, trace)
                }
                // A deleted transfer is read nowhere (`deleted_by`).
                Act::Delete => standing,
            };
        }
        standing
    }

    /// The walk a *Resume* or *Retry…* at `from` starts: `place` again, then
    /// each after it, to rest `done`; where it stands at `until`. A *Skip the
    /// step…* starts it at the step after (#2795): past the last, it rests
    /// `done` at once. A *Restart…* starts it at the first (#2813). A step
    /// whose channel is stopped at its middle stops the walk there, waiting
    /// on it, as the clock's walk does (#2802, from the 1.11.0 build on),
    /// except the step a *Recover* runs again (`recovers`): the reader sent
    /// it through.
    fn run_from(
        &self,
        place: usize,
        (from, until): (i64, i64),
        recovers: bool,
        trace: &mut Trace,
    ) -> Standing {
        let course = self.course();
        let places = course.places();
        #[cfg(not(since_1_11))]
        let _ = recovers;
        #[cfg(since_1_11)]
        let kept = written();
        for (n, p) in (place..=places).enumerate() {
            if from + course.secs(n) > until {
                break;
            }
            trace.reached(from + course.secs(n), p, false);
            #[cfg(since_1_11)]
            {
                let calls = from + course.secs(n) + course.step_secs / 2;
                if calls <= until
                    && !(recovers && n == 0)
                    && let Some(on) = self.channel_stopped_at(p, calls, &kept.channel_writes)
                {
                    let name = course.name(p);
                    let words = format!("Waits at {name}. Channel {on} is stopped.");
                    trace.rested(calls, "warn", p, words);
                    return Standing::waiting_on(p, calls, on);
                }
            }
        }
        let done = from + course.secs(places + 1 - place);
        if done <= until {
            trace.rested(done, "ok", places, "Done".to_owned());
            return Standing {
                state: "done",
                place: places,
                since: done,
                finished: Some(done),
                on: None,
            };
        }
        let n = usize::try_from((until - from) / course.step_secs).unwrap_or(0);
        Standing {
            state: "running",
            place: (place + n).min(places),
            since: from + course.secs(n),
            finished: None,
            on: None,
        }
    }

    /// Whether the clock's walk fails at `place`.
    fn fails_at(&self, place: usize) -> bool {
        self.fate() == Fate::Failed && place == self.stops_at()
    }

    /// The words for where it stopped: why its step failed, or what it waits
    /// for.
    pub(crate) fn stopped_words(&self) -> &'static str {
        const FAILED: [&str; 3] = [
            "The spreader did not lock onto the container.",
            "The crane did not answer within 30 s.",
            "The seal number does not match the manifest.",
        ];
        #[cfg(since_1_14)]
        match self.flow() {
            COUNT => return "The bay holds one container more than its plan.",
            TALLY => return "The scale did not answer, three times over.",
            _ => {}
        }
        match self.fate() {
            Fate::Waiting => "Waits for a free straddle carrier.",
            Fate::Paused => "Paused by the yard's planner.",
            _ => FAILED[usize::try_from((self.seed() >> 12) % 3).unwrap_or(0)],
        }
    }

    /// Where it stands at `now` by the clock alone, as if no transfer write
    /// landed: its fate's walk, unless a step it reached on the way uses a
    /// channel that was stopped when it got there (#2802, the 1.11.0
    /// build's alone). Then it waits at that step, on that channel, from the
    /// middle of the step, where it calls it, until a write moves it or the
    /// yard lets it go: a channel that runs again does not walk it on.
    /// `channel_writes` is the landed channel writes, read once for the walk.
    fn by_clock(&self, now: i64, channel_writes: &ChannelWrites) -> Standing {
        #[cfg(since_1_11)]
        if let Some(waits) = self.stopped_on_channel(now, channel_writes) {
            return waits;
        }
        #[cfg(not(since_1_11))]
        let () = *channel_writes;
        self.by_fate(now)
    }

    /// Where it waits on a stopped channel at `now` (#2802): the first step
    /// it reached, still running, whose channel ([`crate::channels::of`])
    /// was stopped at the step's middle, `None` for none. A transfer whose
    /// fate rests it before or at that instant rests by its fate.
    #[cfg(since_1_11)]
    fn stopped_on_channel(&self, now: i64, channel_writes: &str) -> Option<Standing> {
        let (start, course) = (self.started(), self.course());
        for place in 1..=course.places() {
            let calls = start + course.secs(place - 1) + course.step_secs / 2;
            if calls > now {
                return None;
            }
            if crate::channels::of(self.lane, course.name(place)).is_none() {
                continue;
            }
            let walked = self.by_fate(calls);
            if walked.state != "running" || walked.place != place {
                return None;
            }
            if let Some(on) = self.channel_stopped_at(place, calls, channel_writes) {
                return Some(Standing::waiting_on(place, calls, on));
            }
        }
        None
    }

    /// The channel the step at `place` uses, by reference, where it was
    /// stopped at `calls` with the landed channel writes `channel_writes` folded in;
    /// `None` for a step that uses none or one that ran (#2802).
    #[cfg(since_1_11)]
    fn channel_stopped_at(
        &self,
        place: usize,
        calls: i64,
        channel_writes: &str,
    ) -> Option<&'static str> {
        let channel = crate::channels::of(self.lane, self.course().name(place))?;
        (channel.standing_in(channel_writes, calls).state == "stopped").then_some(channel.reference)
    }

    /// Where its fate alone walks it by `now`, as if no write landed and no
    /// channel stopped.
    fn by_fate(&self, now: i64) -> Standing {
        let (start, course) = (self.started(), self.course());
        let elapsed = (now - start).max(0);
        let places = course.places();
        let stop = self.stops_at();
        let rested = |state, place, at, finished: bool| Standing {
            state,
            place,
            since: start + at,
            finished: finished.then_some(start + at),
            on: None,
        };
        let halfway = course.secs(stop - 1) + course.step_secs / 2;
        match self.fate() {
            Fate::Done if elapsed >= course.secs(places) => {
                return rested("done", places, course.secs(places), true);
            }
            Fate::Failed if elapsed >= course.secs(stop) => {
                return rested("failed", stop, course.secs(stop), true);
            }
            Fate::Waiting | Fate::Paused if elapsed >= halfway => {
                let state = if self.fate() == Fate::Waiting {
                    "waiting"
                } else {
                    "paused"
                };
                return rested(state, stop, halfway, false);
            }
            _ => {}
        }
        let place = usize::try_from(elapsed / course.step_secs).unwrap_or(0) + 1;
        Standing {
            state: "running",
            place,
            since: start + course.secs(place - 1),
            finished: None,
            on: None,
        }
    }

    fn key(&self) -> String {
        format!("{}-{}", LANES[self.lane].0, self.number)
    }

    fn container(&self) -> String {
        const OWNERS: [&str; 4] = ["QWRU", "HBRU", "BRTU", "LNDU"];
        let seed = self.seed();
        format!(
            "{} {:07}",
            OWNERS[usize::try_from((seed >> 16) % 4).unwrap_or(0)],
            (seed >> 20) % 10_000_000
        )
    }

    fn item(&self, source: &str, now: i64) -> SyncItem {
        let (key, name, _) = LANES[self.lane];
        let (flow, course) = (self.flow(), self.course());
        let standing = self.standing(now);
        let spot = course.at(standing.place);
        let container = self.container();
        let step_name = course.name(standing.place);
        let mut payload = json!({
            "key": self.key(),
            "lane": { "key": format!("lane-{key}"), "name": name },
            "flow": flow,
            "container": container,
            "state": standing.state,
            "steps": course.steps.len(),
            "step": spot.step,
            "step_name": step_name,
            "started": spelled(self.started()),
            "finished": standing.finished.map(spelled),
        });
        // The pass of the loop it stands in (#2859), so a draw from the
        // record can tell; a flow without a loop has none.
        if let Some(pass) = spot.pass {
            payload["pass"] = json!(pass);
        }
        // The channel it waits on (#2802), so a draw from the mirror can tell.
        if let Some(channel) = standing.on {
            payload["waits_on"] = json!(channel);
        }
        SyncItem {
            entity: EntityRef::new(source, &self.key()),
            kind: TRANSFER.into(),
            title: format!("{flow} {container}"),
            body_text: format!(
                "{flow} of {container} on the {name}: {} at {step_name}, step {} of {}",
                standing.state,
                spot.step,
                course.steps.len()
            ),
            author: None,
            updated_at: Some(instant(standing.since)),
            payload,
            web_url: None,
            deleted: false,
        }
    }
}

/// One entry of a transfer's trace (#2790): an instant to the millisecond,
/// a tone of the five, whether it heads a step, the step's name and what
/// happened. What the *Steps* and *Timeline* blocks draw.
#[cfg_attr(world = "1.8", allow(dead_code))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Unix milliseconds.
    pub at_ms: i64,
    /// `info`, `ok`, `warn`, `err` or `muted`.
    pub tone: &'static str,
    pub heading: bool,
    /// From 1.
    pub step: usize,
    /// The pass of the loop it was made in (#2859), from 1; `None` outside
    /// a loop.
    pub pass: Option<usize>,
    pub step_name: &'static str,
    pub text: String,
    /// What it says happened (#2859), which `changes` is drawn from.
    pub told: Told,
    /// What it changed (#2859), in order; filled by
    /// [`crate::variables::fill`] once the trace is whole.
    #[cfg(since_1_14)]
    pub changes: Vec<crate::variables::Change>,
}

/// What a trace entry tells (#2859).
#[cfg_attr(not(since_1_14), allow(dead_code))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Told {
    /// Its step began: a heading.
    Began,
    /// Its step did its work, which [`TALLY`]'s steps say apart.
    Worked,
    /// Its step failed at its n-th attempt and tries again.
    Tried(usize),
    /// A write of the reader's landed.
    Wrote,
    /// It came to rest, in the tone the entry has.
    Rested,
}

/// A trace as it is built, oldest first.
struct Trace {
    /// What its variables are derived from (#2859).
    #[cfg(since_1_14)]
    about: crate::variables::About,
    seed: u64,
    course: Course,
    /// Whether the entries are wanted: a read of where a transfer stands
    /// walks it too, and leaves them out.
    kept: bool,
    entries: Vec<Entry>,
}

impl Trace {
    fn new(transfer: &Transfer) -> Self {
        Self {
            #[cfg(since_1_14)]
            about: transfer.about(),
            seed: transfer.seed(),
            course: transfer.course(),
            kept: true,
            entries: Vec::new(),
        }
    }

    /// A trace nobody reads: the walk alone is wanted.
    fn unkept(transfer: &Transfer) -> Self {
        Self {
            kept: false,
            ..Self::new(transfer)
        }
    }

    /// The entries, each with what it changed (#2859), from the 1.14.0
    /// build on.
    #[cfg_attr(not(since_1_14), allow(unused_mut))]
    fn filled(mut self) -> Vec<Entry> {
        #[cfg(since_1_14)]
        crate::variables::fill(&self.about, &mut self.entries);
        self.entries
    }

    /// An entry at `secs`, its milliseconds within the second by its
    /// `rank` (a write 0–99, a heading 100–499, a rest 500–999), and never
    /// before the one before it.
    fn push(&mut self, secs: i64, rank: u64, entry: (&'static str, Told, usize, String)) {
        if !self.kept {
            return;
        }
        let (tone, told, place, text) = entry;
        let (floor, span) = [(0, 100), (100, 400), (500, 500)][usize::try_from(rank).unwrap_or(0)];
        let n = u64::try_from(self.entries.len()).unwrap_or(0);
        let jitter = i64::try_from(floor + stir(self.seed ^ ((n << 3) | rank)) % span).unwrap_or(0);
        let at_ms =
            (secs * 1000 + jitter).max(self.entries.last().map_or(i64::MIN, |e| e.at_ms + 1));
        let spot = self.course.at(place);
        self.entries.push(Entry {
            at_ms,
            tone,
            heading: told == Told::Began,
            step: spot.step,
            pass: spot.pass,
            step_name: self.course.name(place),
            text,
            told,
            #[cfg(since_1_14)]
            changes: Vec::new(),
        });
    }

    /// The step at `place` was reached at `secs`: its heading, and what
    /// [`TALLY`]'s steps say besides (#2859): that they worked, or where
    /// this one `fails`, each of its three attempts.
    fn reached(&mut self, secs: i64, place: usize, fails: bool) {
        let spot = self.course.at(place);
        let text = format!("Step {} of {}", spot.step, self.course.steps.len());
        let text = match spot.pass {
            Some(pass) => format!("{text}, pass {pass}"),
            None => text,
        };
        self.push(secs, 1, ("info", Told::Began, place, text));
        #[cfg(not(since_1_14))]
        let _ = fails;
        #[cfg(since_1_17)]
        if self.about.paired {
            self.at_once(secs, place);
        }
        #[cfg(since_1_14)]
        if self.about.flow == TALLY {
            let name = self.course.name(place);
            if fails {
                for n in 1..=3 {
                    let text = format!("No answer from the scale, attempt {n} of 3");
                    self.push(secs, 2, ("warn", Told::Tried(n), place, text));
                }
            } else {
                let text = format!("{name} worked");
                self.push(secs, 2, ("info", Told::Worked, place, text));
            }
        }
    }

    /// What the [`AT_ONCE`] steps of a paired transfer say as the one at
    /// `place` is reached at `secs` (#2964): the first, that it began
    /// unlashing; the second, that it lifted, then the first that it
    /// unlashed the rest, then the second that it lifted the rest. So each
    /// step's entries are two runs, the second's between the first's.
    #[cfg(since_1_17)]
    fn at_once(&mut self, secs: i64, place: usize) {
        let (first, second) = AT_ONCE;
        let worked = |text: &str| ("info", Told::Worked, text.to_owned());
        let said: Vec<(usize, (&'static str, Told, String))> = match self.course.name(place) {
            name if name == first => vec![(place, worked("Unlashed bays 1 to 6"))],
            name if name == second && place > 1 => vec![
                (place, worked("Lifted from bays 1 to 6")),
                (place - 1, worked("Unlashed bays 7 to 12")),
                (place, worked("Lifted from bays 7 to 12")),
            ],
            _ => return,
        };
        for (at, (tone, told, text)) in said {
            self.push(secs, 2, (tone, told, at, text));
        }
    }

    fn wrote(&mut self, secs: i64, tone: &'static str, place: usize, text: &str) {
        self.push(secs, 0, (tone, Told::Wrote, place, text.to_owned()));
    }

    fn rested(&mut self, secs: i64, tone: &'static str, place: usize, text: String) {
        self.push(secs, 2, (tone, Told::Rested, place, text));
    }

    /// The clock's walk of `transfer` to `standing`: a heading for each
    /// step it reached, and how it came to rest where it did.
    fn by_clock(&mut self, transfer: &Transfer, standing: &Standing) {
        if !self.kept {
            return;
        }
        let start = transfer.started();
        for place in 1..=standing.place {
            self.reached(
                start + self.course.secs(place - 1),
                place,
                transfer.fails_at(place),
            );
        }
        let name = self.course.name(standing.place);
        let (tone, text) = match standing.state {
            "done" => ("ok", "Done".to_owned()),
            "failed" => (
                "err",
                format!("{name} failed. {}", transfer.stopped_words()),
            ),
            "waiting" => (
                "warn",
                match standing.on {
                    Some(channel) => format!("Waits at {name}. Channel {channel} is stopped."),
                    None => format!("Waits at {name}. {}", transfer.stopped_words()),
                },
            ),
            "paused" => (
                "muted",
                format!("Paused at {name}. {}", transfer.stopped_words()),
            ),
            _ => return,
        };
        self.rested(standing.since, tone, standing.place, text);
    }
}

/// The trace of the transfer keyed `key` at `now` (#2790), oldest first:
/// `None` for a key of none, or one the yard's log does not reach.
#[cfg_attr(not(since_1_11), allow(dead_code))]
pub fn trace(key: &str, now: i64) -> Option<Vec<Entry>> {
    let transfer = transfer_of(key)?;
    let started = transfer.started();
    (started <= now && started > now - HISTORY_SECS && !transfer.deleted_by(now))
        .then(|| transfer.trace(now))
}

/// What the variables of the transfer keyed `key` are derived from (#2859):
/// what `crate::variables`' functions take beside its trace. `None` for a key
/// of no transfer.
#[cfg(since_1_14)]
pub fn about(key: &str) -> Option<crate::variables::About> {
    transfer_of(key).map(|transfer| transfer.about())
}

/// The entry that says how `trace` ends after its last step began: how the
/// transfer came to rest, or the reader's write it stands at. `None` while
/// the step runs.
#[cfg_attr(not(since_1_11), allow(dead_code))]
pub fn ends(trace: &[Entry]) -> Option<&Entry> {
    let after = trace.iter().rposition(|entry| entry.heading)? + 1;
    let mut rest = trace[after..].iter().rev();
    rest.find(|entry| matches!(entry.told, Told::Rested | Told::Wrote))
}

/// A lane's transfers that started in `(after, until]`, oldest first.
fn started_between(lane: usize, after: i64, until: i64) -> impl Iterator<Item = Transfer> {
    let every = LANES[lane].2;
    let first = after.div_euclid(every) + 1;
    let last = until.div_euclid(every);
    (first..=last).map(move |number| Transfer { lane, number })
}

/// Whether a full sync at `now` keeps `transfer`, the `newest`-th from the
/// lane's newest (from 0).
fn kept(transfer: &Transfer, now: i64, newest: usize) -> bool {
    newest < KEEP_NEWEST || transfer.standing(now).state != "done"
}

/// A full sync's transfers at `now`: per lane, every one that is running
/// or asks for a person, and the newest few.
pub fn full(source: &str, now: i64) -> Vec<SyncItem> {
    once(|| {
        let mut items = Vec::new();
        let forgotten = forgotten();
        for lane in 0..LANES.len() {
            let held: Vec<Transfer> = started_between(lane, now - HELD_SECS, now)
                .filter(|t| !t.deleted_in(&forgotten, now))
                .collect();
            let count = held.len();
            items.extend(
                held.iter()
                    .enumerate()
                    .filter(|(at, t)| kept(t, now, count - 1 - at))
                    .map(|(_, t)| t.item(source, now)),
            );
        }
        items
    })
}

/// How long the clock walks a transfer of lane `lane` at most, in seconds:
/// five steps, and on the rail lane, which runs the flows that loop
/// (#2859), the longest of theirs.
fn longest(lane: usize) -> i64 {
    FLOWS
        .iter()
        .filter_map(|(flow, _)| Course::of(flow))
        .filter(|course| course.repeats.is_none() || LANES[lane].0 == "rail")
        .map(|course| course.secs(course.places()))
        .max()
        .unwrap_or(0)
}

/// A run's transfers from a cursor read at `since`: each that was running
/// then and has moved by `now` (handed as gone when the yard no longer
/// holds it), and each that started since and is kept.
pub fn since(source: &str, since: i64, now: i64) -> Vec<SyncItem> {
    once(|| {
        if now <= since {
            return Vec::new();
        }
        let mut items = Vec::new();
        let forgotten = forgotten();
        for (lane, (_, _, every)) in LANES.iter().enumerate() {
            let longest = longest(lane);
            for was in started_between(lane, since - longest - STEP_SECS, since) {
                if !was.held(since) || was.standing(since).state != "running" {
                    continue;
                }
                if was.deleted_in(&forgotten, now) {
                    // The reader deleted it (#2795): no housekeeping, gone.
                    items.push(was.forgotten(source, now));
                } else if !was.held(now) {
                    // What the run last handed for it, as a server's cursor
                    // keeps it, `removed` (#2778).
                    items.extend(let_go(source, &was.item(source, since).payload, now));
                } else if was.standing(now) != was.standing(since) {
                    items.push(was.item(source, now));
                }
            }
            let fresh: Vec<Transfer> = started_between(lane, since.max(now - HELD_SECS), now)
                .filter(|t| !t.deleted_in(&forgotten, now))
                .collect();
            let newest_number = now.div_euclid(*every);
            items.extend(
                fresh
                    .iter()
                    .filter(|t| {
                        let newest =
                            usize::try_from(newest_number - t.number).unwrap_or(usize::MAX);
                        kept(t, now, newest)
                    })
                    .map(|t| t.item(source, now)),
            );
        }
        // Each a write landed on that has moved since (#2790): a retried one
        // was no running one at the cursor's instant.
        let mut moved: Vec<Transfer> = written()
            .landed
            .iter()
            .filter_map(|(key, _, _)| transfer_of(key))
            .collect();
        moved.sort_by_key(|t| (t.lane, t.number));
        moved.dedup_by_key(|t| (t.lane, t.number));
        for t in moved {
            let key = t.key();
            if items.iter().any(|item| item.entity.key == key) {
                continue;
            }
            // One deleted since the cursor's instant is handed deleted (#2795);
            // one deleted within the cursor's own second, which the run before
            // may not have seen, too: a second tombstone changes nothing.
            if t.deleted_in(&forgotten, now) {
                if !t.deleted_in(&forgotten, since - 1) && t.started() > now - HISTORY_SECS {
                    items.push(t.forgotten(source, now));
                }
                continue;
            }
            if t.held(now) && t.standing(now) != t.standing(since) {
                items.push(t.item(source, now));
            }
        }
        items
    })
}

/// A backfill's transfers at `now`, handed the cursor it discards, read at
/// `since` (#2821): a full sync's, then each one a run from that cursor
/// would hand that the full sync does not, as such a run hands it. A
/// transfer that was running at `since` and that the yard let go, or that
/// ended among more than the newest few done, is no full sync's: without
/// this the mirror keeps it `running`, for a backfill sweeps nothing.
#[cfg_attr(not(since_1_12), allow(dead_code))]
pub fn anew(source: &str, since: i64, now: i64) -> Vec<SyncItem> {
    once(|| {
        let mut items = full(source, now);
        for item in self::since(source, since, now) {
            if !items.iter().any(|kept| kept.entity == item.entity) {
                items.push(item);
            }
        }
        items
    })
}

/// One transfer the yard holds, as the page's table lists it (#2732).
#[cfg_attr(world = "1.8", allow(dead_code))]
#[derive(Clone, Debug)]
pub struct Held {
    pub key: String,
    /// The lane's name.
    pub lane: &'static str,
    /// The lane's key (`reefer`), which the page's `scope` names (#2735).
    pub lane_key: &'static str,
    pub flow: &'static str,
    pub container: String,
    pub state: &'static str,
    /// From 1.
    pub step: usize,
    /// The pass of the loop it stands in (#2859), from 1; `None` outside a
    /// loop.
    pub pass: Option<usize>,
    pub steps: usize,
    pub step_name: &'static str,
    /// Unix seconds.
    pub started: i64,
    pub finished: Option<i64>,
    /// The bay it is stowed at, from 1.
    pub bay: i64,
    /// Its manifest's size in bytes.
    pub manifest: u64,
    /// The channel it waits on, by reference (#2802): the one its step uses,
    /// which was stopped when it got there. `None` for any other.
    #[cfg_attr(not(since_1_11), allow(dead_code))]
    pub waits_on: Option<&'static str>,
}

/// The lane and the flow the yard no longer runs together (spec #2939,
/// #2941): a row of such a transfer draws its chip gone, leading nowhere.
#[cfg(since_1_16)]
pub const GONE: (&str, &str) = ("rail", "Restow");

#[cfg(since_1_16)]
impl Held {
    /// The passes of its loop it ran by `now`, each from its first step's
    /// start to its last step's end, cut at where it ended or at `now`
    /// (spec #2939, #2941): its span's pieces. Empty for a flow without a
    /// loop.
    pub fn passes(&self, now: i64) -> Vec<(i64, i64)> {
        let Some(course) = Course::of(self.flow) else {
            return Vec::new();
        };
        let Some((first, last, passes)) = course.repeats else {
            return Vec::new();
        };
        let long = last + 1 - first;
        let stands = course.place(Spot {
            step: self.step,
            pass: self.pass,
        });
        let until = self.finished.unwrap_or(now);
        (1..=passes)
            .map(|pass| first + long * (pass - 1))
            .take_while(|begins| *begins <= stands)
            .map(|begins| {
                let from = (self.started + course.secs(begins - 1)).min(until);
                let to = (self.started + course.secs(begins - 1 + long)).min(until);
                (from, to)
            })
            .collect()
    }

    /// How many passes its flow's loop runs: its chip's count. `None` for a
    /// flow without a loop.
    pub fn loops(&self) -> Option<usize> {
        Course::of(self.flow)?.repeats.map(|(.., passes)| passes)
    }
}

/// Every transfer the yard holds at `now`, newest first (a tie in lane
/// order), whether a sync keeps it or not: the page's table (#2732).
#[cfg_attr(world = "1.8", allow(dead_code))]
pub fn held(now: i64) -> Vec<Held> {
    once(|| {
        let forgotten = forgotten();
        let mut all: Vec<Held> = (0..LANES.len())
            .flat_map(|lane| started_between(lane, now - HELD_SECS, now))
            .filter(|t| !t.deleted_in(&forgotten, now))
            .map(|t| {
                let standing = t.standing(now);
                t.shown_at(&standing)
            })
            .collect();
        newest_first(&mut all);
        all
    })
}

/// The transfers of `payloads`, the records the mirror holds of the
/// transfer kind, as each stood when the sync wrote it (#2738): what the
/// page draws from the mirror. A payload that is no transfer's is left
/// out. Newest first, as [`held`].
#[cfg_attr(world = "1.8", allow(dead_code))]
pub fn recorded<'a>(payloads: impl IntoIterator<Item = &'a Value>) -> Vec<Held> {
    let mut all: Vec<Held> = payloads.into_iter().filter_map(of_record).collect();
    newest_first(&mut all);
    all
}

fn newest_first(all: &mut [Held]) {
    let lane = |t: &Held| LANES.iter().position(|l| l.0 == t.lane_key);
    all.sort_by_key(|t| (std::cmp::Reverse(t.started), lane(t)));
}

/// One transfer's record as the sync wrote it: its key names its lane and
/// number, so its flow, container, bay and manifest; its state, step and
/// finish are the record's.
fn of_record(payload: &Value) -> Option<Held> {
    record(
        payload,
        &["running", "done", "waiting", "failed", "paused", ABORTED],
    )
    .map(|(_, held)| held)
}

/// One transfer's record in one of `states`, and the transfer it is of.
fn record(payload: &Value, states: &[&'static str]) -> Option<(Transfer, Held)> {
    let (lane, number) = payload.get("key")?.as_str()?.rsplit_once('-')?;
    let transfer = Transfer {
        lane: LANES.iter().position(|l| l.0 == lane)?,
        number: number.parse().ok()?,
    };
    let state = states
        .iter()
        .copied()
        .find(|state| payload.get("state").and_then(Value::as_str) == Some(*state))?;
    let number = |key: &str| {
        let n = payload.get(key).and_then(Value::as_u64)?;
        usize::try_from(n).ok()
    };
    let course = transfer.course();
    let step = number("step")?.clamp(1, course.steps.len());
    // The pass its record names (#2859), in a flow that loops alone.
    let pass = number("pass").filter(|_| course.repeats.is_some());
    let spot = Spot {
        step,
        pass: pass.map(|pass| pass.max(1)),
    };
    let finished = payload
        .get("finished")
        .and_then(Value::as_str)
        .and_then(|at| DateTime::parse_from_rfc3339(at).ok())
        .map(|at| at.timestamp());
    let held = Held {
        waits_on: waits_on(payload),
        ..transfer.shown(state, spot, finished)
    };
    Some((transfer, held))
}

/// The channel a transfer's record says it waits on (#2802), one the yard
/// has; `None` for none, and always before 1.11.0, which has no channels.
#[cfg(since_1_11)]
fn waits_on(payload: &Value) -> Option<&'static str> {
    let named = payload.get("waits_on")?.as_str()?;
    crate::channels::by_reference(named).map(|c| c.reference)
}
#[cfg(not(since_1_11))]
fn waits_on(_: &Value) -> Option<&'static str> {
    None
}

/// A transfer the yard no longer has, as knobas kept it (#2808): `payload`,
/// the record the mirror holds, in any state it can hold ([`REMOVED`] among
/// them), and the trace that record can draw. The record keeps where the
/// transfer stood, not the steps it took, so the trace is the clock's: a
/// heading for each step it reached, a step every [`STEP_SECS`] from its
/// start, and how it came to rest at its finish. `None` for a payload that
/// is no transfer's.
#[cfg_attr(not(since_1_11), allow(dead_code))]
pub fn as_kept(payload: &Value) -> Option<(Held, Vec<Entry>)> {
    let states = [
        "running", "done", "waiting", "failed", "paused", REMOVED, ABORTED,
    ];
    let (transfer, held) = record(payload, &states)?;
    let mut trace = Trace::new(&transfer);
    let until = held.finished.unwrap_or(i64::MAX);
    let stands = trace.course.place(Spot {
        step: held.step,
        pass: held.pass,
    });
    for place in 1..=stands {
        let at = held.started + trace.course.secs(place - 1);
        // One the yard let go failed there too, if it stood there.
        let fails = matches!(held.state, "failed" | REMOVED) && transfer.fails_at(place);
        trace.reached(at.min(until), place, fails);
    }
    let name = held.step_name;
    let rest = match held.state {
        "done" => Some(("ok", "Done".to_owned())),
        "failed" => Some((
            "err",
            format!("{name} failed. {}", transfer.stopped_words()),
        )),
        REMOVED => Some(("muted", format!("Let go by the yard at {name}."))),
        ABORTED => Some(("muted", format!("Aborted at {name}."))),
        _ => None,
    };
    if let (Some((tone, text)), Some(finished)) = (rest, held.finished) {
        trace.rested(finished, tone, stands, text);
    }
    Some((held, trace.filled()))
}

impl Transfer {
    /// It as the page lists it where it stands.
    fn shown_at(&self, standing: &Standing) -> Held {
        Held {
            waits_on: standing.on,
            ..self.shown(
                standing.state,
                self.course().at(standing.place),
                standing.finished,
            )
        }
    }

    /// It as the page lists it, in `state` at `spot`, ended at `finished`.
    fn shown(&self, state: &'static str, spot: Spot, finished: Option<i64>) -> Held {
        let steps = self.course().steps;
        let seed = self.seed();
        Held {
            key: self.key(),
            lane: LANES[self.lane].1,
            lane_key: LANES[self.lane].0,
            flow: self.flow(),
            container: self.container(),
            state,
            step: spot.step,
            pass: spot.pass,
            steps: steps.len(),
            step_name: steps[spot.step - 1],
            started: self.started(),
            finished,
            bay: self.bay(),
            manifest: 800 + (seed >> 34) % 120_000,
            waits_on: None,
        }
    }
}

/// The transfer keyed `key` as the yard's log has it at `now` (#2747): one
/// the yard holds or one older, back to the log's start. `None` for a key of
/// none, or one past the log.
#[cfg_attr(world = "1.8", allow(dead_code))]
pub fn logged(key: &str, now: i64) -> Option<Held> {
    let transfer = transfer_of(key)?;
    let started = transfer.started();
    (started <= now && started > now - HISTORY_SECS && !transfer.deleted_by(now)).then(|| {
        let standing = transfer.standing(now);
        transfer.shown_at(&standing)
    })
}

/// Every transfer of the yard's log at `now` listed after the one keyed
/// `before` in the table's order (newest first, a tie in lane order) and
/// started after `after`, newest first, each as the page lists it and
/// as the sync would have emitted it for `source` (#2747). An empty
/// `before` is a table with no row: the log past what the yard holds. `None`
/// for a `before` that keys no transfer.
#[cfg_attr(world = "1.8", allow(dead_code))]
pub fn logged_before(
    source: &str,
    now: i64,
    before: &str,
    after: i64,
) -> Option<Vec<(Held, SyncItem)>> {
    // Where the table's order stands: after the row keyed `before`, or for a table with no row (an empty `before`),
    // past what the yard holds.
    let (until, lane) = if before.is_empty() {
        (now - HELD_SECS, None)
    } else {
        let last = transfer_of(before)?;
        (last.started(), Some(last.lane))
    };
    // The yard holds what started after `now - HELD_SECS`; its log, what started after `now - HISTORY_SECS`.
    let after = after.max(now - HISTORY_SECS);
    Some(once(|| {
        let forgotten = forgotten();
        let mut all: Vec<Transfer> = (0..LANES.len())
            .flat_map(|lane| started_between(lane, after, until))
            .filter(|t| t.started() < until || lane.is_none_or(|last| t.lane > last))
            .filter(|t| !t.deleted_in(&forgotten, now))
            .collect();
        all.sort_by_key(|t| (std::cmp::Reverse(t.started()), t.lane));
        all.into_iter()
            .map(|t| {
                let standing = t.standing(now);
                (t.shown_at(&standing), t.item(source, now))
            })
            .collect()
    }))
}

/// The words for where the transfer keyed `key` stopped (#2793): why its step
/// failed, or what it waits for. `None` for a key of no transfer.
#[cfg_attr(not(since_1_11), allow(dead_code))]
pub fn stopped_words(key: &str) -> Option<&'static str> {
    transfer_of(key).map(|transfer| transfer.stopped_words())
}

/// The name of the step after `t`'s, `None` past its walk's last (#2795):
/// where a *Skip the step…* goes on, the next pass' first step at the end of
/// a pass (#2859).
#[cfg_attr(world = "1.8", allow(dead_code))]
pub fn step_after(t: &Held) -> Option<&'static str> {
    let course = Course::of(t.flow)?;
    let next = 1 + course.place(Spot {
        step: t.step,
        pass: t.pass,
    });
    (next <= course.places()).then(|| course.name(next))
}

/// The name of `t`'s flow's first step (#2813): where a *Restart…* walks
/// it from.
#[cfg_attr(world = "1.8", allow(dead_code))]
pub fn first_step(t: &Held) -> &'static str {
    Course::of(t.flow).map_or("", |course| course.name(1))
}

/// The transfer a key names: its lane and number.
fn transfer_of(key: &str) -> Option<Transfer> {
    let (lane, number) = key.rsplit_once('-')?;
    Some(Transfer {
        lane: LANES.iter().position(|l| l.0 == lane)?,
        number: number.parse().ok()?,
    })
}

/// One transfer or lane by its key, as the yard holds it at `now`: `None`
/// for a key of neither, `Some(None)` for a transfer it no longer holds.
pub fn read(source: &str, key: &str, now: i64) -> Option<Option<SyncItem>> {
    if let Some(lane) = key.strip_prefix("lane-") {
        return LANES
            .iter()
            .find(|l| l.0 == lane)
            .map(|l| Some(self::lane(source, *l)));
    }
    let (lane, number) = key.rsplit_once('-')?;
    let lane = LANES.iter().position(|l| l.0 == lane)?;
    let transfer = Transfer {
        lane,
        number: number.parse().ok()?,
    };
    Some(transfer.held(now).then(|| transfer.item(source, now)))
}

/// A transfer the yard let go, rebuilt from `payload`, what the sync last
/// handed for it (#2778): in the state [`REMOVED`], finished when it
/// finished or else at `now`, when the yard was found without it. `None`
/// for a payload that is not a transfer's.
pub fn let_go(source: &str, payload: &Value, now: i64) -> Option<SyncItem> {
    let key = payload.get("key")?.as_str()?;
    // One the reader deleted was not let go: it is gone (#2795).
    if transfer_of(key).is_some_and(|t| t.deleted_by(now)) {
        return None;
    }
    let flow = payload.get("flow")?.as_str()?;
    let container = payload.get("container")?.as_str()?;
    let lane = payload.get("lane")?.get("name")?.as_str()?;
    let mut payload = payload.clone();
    payload["state"] = json!(REMOVED);
    if payload["finished"].is_null() {
        payload["finished"] = json!(spelled(now));
    }
    Some(SyncItem {
        entity: EntityRef::new(source, key),
        kind: TRANSFER.into(),
        title: format!("{flow} {container}"),
        body_text: format!("{flow} of {container} on the {lane}: {REMOVED} from the yard"),
        author: None,
        updated_at: None,
        payload,
        web_url: None,
        deleted: false,
    })
}
