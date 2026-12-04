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
//!   the run read; a run that hands nothing hands its cursor back.

use chrono::{DateTime, TimeZone, Utc};
use knobas_adapter_sdk::SyncItem;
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
pub const FLOWS: [(&str, &[&str]); 3] = [
    ("Discharge", &["Berth", "Unlash", "Lift", "Stack"]),
    ("Load", &["Pick", "Lift", "Lash", "Seal", "Sail"]),
    ("Restow", &["Unlash", "Lift", "Lash"]),
];

/// The state of a transfer the yard let go, which the mirror keeps (#2778).
pub const REMOVED: &str = "removed";

/// How long one step takes.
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
            ],
            group: Some(knobas_adapter_sdk::spi::expiry::ExpiryGroup {
                label: "Flow".into(),
                at: at("flow"),
            }),
        }),
        // The page's nav entry counts the transfers that wait for the reader
        // and the ones that failed (#2741).
        nav_counts: vec![Tone::Warn, Tone::Err],
        // A transfer opens on the page at its own address (#2740), the one
        // a row of the yard's table opens: `transfer/<key>`.
        opens_at: Some(knobas_adapter_sdk::spi::page::OpensAt {
            page: crate::ROLE.into(),
            path: "transfer/{key}".into(),
        }),
        ..KindPaths::default()
    }
}

/// The instant the yard stands at: the config's `"now"`, or the wall clock.
///
/// # Errors
///
/// A `"now"` that is not an RFC 3339 instant, named.
pub fn now(config: &Value) -> Result<i64, String> {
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

/// A number's bits stirred, so neighbours differ (splitmix64's finish).
fn stir(mut x: u64) -> u64 {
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
        payload: json!({ "key": format!("lane-{key}"), "name": name }),
        web_url: None,
        deleted: false,
    }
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
    /// From 1.
    step: usize,
    /// When it came to this state and step.
    since: i64,
    finished: Option<i64>,
}

impl Transfer {
    fn started(&self) -> i64 {
        self.number * LANES[self.lane].2
    }

    fn seed(&self) -> u64 {
        stir(((self.lane as u64) << 48) ^ self.number.unsigned_abs())
    }

    fn flow(&self) -> (&'static str, &'static [&'static str]) {
        FLOWS[usize::try_from(self.seed() % 3).unwrap_or(0)]
    }

    fn fate(&self) -> Fate {
        let place = self.number.rem_euclid(12) + 5 * self.lane as i64;
        FATES[usize::try_from(place.rem_euclid(12)).unwrap_or(0)]
    }

    /// The step it fails or stops at: one of its last two, never before
    /// the third, so the newest of the reefer lane is always running.
    fn stops_at(&self) -> usize {
        let steps = self.flow().1.len();
        (steps - usize::try_from((self.seed() >> 8) % 2).unwrap_or(0)).max(3)
    }

    /// Whether the yard holds it at `now`: started, and not too long ago.
    fn held(&self, now: i64) -> bool {
        self.started() <= now && self.started() > now - HELD_SECS
    }

    fn standing(&self, now: i64) -> Standing {
        let start = self.started();
        let elapsed = (now - start).max(0);
        let steps = self.flow().1.len();
        let stop = self.stops_at();
        let step_secs = |step: usize| i64::try_from(step).unwrap_or(0) * STEP_SECS;
        let rested = |state, step, at, finished: bool| Standing {
            state,
            step,
            since: start + at,
            finished: finished.then_some(start + at),
        };
        match self.fate() {
            Fate::Done if elapsed >= step_secs(steps) => {
                return rested("done", steps, step_secs(steps), true);
            }
            Fate::Failed if elapsed >= step_secs(stop) => {
                return rested("failed", stop, step_secs(stop), true);
            }
            Fate::Waiting | Fate::Paused if elapsed >= step_secs(stop - 1) + STEP_SECS / 2 => {
                let state = if self.fate() == Fate::Waiting {
                    "waiting"
                } else {
                    "paused"
                };
                return rested(state, stop, step_secs(stop - 1) + STEP_SECS / 2, false);
            }
            _ => {}
        }
        let step = usize::try_from(elapsed / STEP_SECS).unwrap_or(0) + 1;
        Standing {
            state: "running",
            step,
            since: start + step_secs(step - 1),
            finished: None,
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
        let (flow, steps) = self.flow();
        let standing = self.standing(now);
        let container = self.container();
        let step_name = steps[standing.step - 1];
        SyncItem {
            entity: EntityRef::new(source, &self.key()),
            kind: TRANSFER.into(),
            title: format!("{flow} {container}"),
            body_text: format!(
                "{flow} of {container} on the {name}: {} at {step_name}, step {} of {}",
                standing.state,
                standing.step,
                steps.len()
            ),
            author: None,
            updated_at: Some(instant(standing.since)),
            payload: json!({
                "key": self.key(),
                "lane": { "key": format!("lane-{key}"), "name": name },
                "flow": flow,
                "container": container,
                "state": standing.state,
                "steps": steps.len(),
                "step": standing.step,
                "step_name": step_name,
                "started": spelled(self.started()),
                "finished": standing.finished.map(spelled),
            }),
            web_url: None,
            deleted: false,
        }
    }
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
    let mut items = Vec::new();
    for lane in 0..LANES.len() {
        let held: Vec<Transfer> = started_between(lane, now - HELD_SECS, now).collect();
        let count = held.len();
        items.extend(
            held.iter()
                .enumerate()
                .filter(|(at, t)| kept(t, now, count - 1 - at))
                .map(|(_, t)| t.item(source, now)),
        );
    }
    items
}

/// A run's transfers from a cursor read at `since`: each that was running
/// then and has moved by `now` (handed as gone when the yard no longer
/// holds it), and each that started since and is kept.
pub fn since(source: &str, since: i64, now: i64) -> Vec<SyncItem> {
    if now <= since {
        return Vec::new();
    }
    let longest = FLOWS.iter().map(|(_, s)| s.len()).max().unwrap_or(0);
    let longest = i64::try_from(longest).unwrap_or(0) * STEP_SECS;
    let mut items = Vec::new();
    for (lane, (_, _, every)) in LANES.iter().enumerate() {
        for was in started_between(lane, since - longest - STEP_SECS, since) {
            if !was.held(since) || was.standing(since).state != "running" {
                continue;
            }
            if !was.held(now) {
                // What the run last handed for it, as a server's cursor
                // keeps it, `removed` (#2778).
                items.extend(let_go(source, &was.item(source, since).payload, now));
            } else if was.standing(now) != was.standing(since) {
                items.push(was.item(source, now));
            }
        }
        let fresh: Vec<Transfer> = started_between(lane, since.max(now - HELD_SECS), now).collect();
        let newest_number = now.div_euclid(*every);
        items.extend(
            fresh
                .iter()
                .filter(|t| {
                    let newest = usize::try_from(newest_number - t.number).unwrap_or(usize::MAX);
                    kept(t, now, newest)
                })
                .map(|t| t.item(source, now)),
        );
    }
    items
}

/// One transfer the yard holds, as the page's table lists it (#2732).
#[cfg_attr(feature = "v1_8", allow(dead_code))]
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
    pub steps: usize,
    pub step_name: &'static str,
    /// Unix seconds.
    pub started: i64,
    pub finished: Option<i64>,
    /// The bay it is stowed at, from 1.
    pub bay: i64,
    /// Its manifest's size in bytes.
    pub manifest: u64,
}

/// Every transfer the yard holds at `now`, newest first (a tie in lane
/// order), whether a sync keeps it or not: the page's table (#2732).
#[cfg_attr(feature = "v1_8", allow(dead_code))]
pub fn held(now: i64) -> Vec<Held> {
    let mut all: Vec<Held> = (0..LANES.len())
        .flat_map(|lane| started_between(lane, now - HELD_SECS, now))
        .map(|t| {
            let standing = t.standing(now);
            t.shown(standing.state, standing.step, standing.finished)
        })
        .collect();
    newest_first(&mut all);
    all
}

/// The transfers of `payloads`, the records the mirror holds of the
/// transfer kind, as each stood when the sync wrote it (#2738): what the
/// page draws from the mirror. A payload that is no transfer's is left
/// out. Newest first, as [`held`].
#[cfg_attr(feature = "v1_8", allow(dead_code))]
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
    let (lane, number) = payload.get("key")?.as_str()?.rsplit_once('-')?;
    let transfer = Transfer {
        lane: LANES.iter().position(|l| l.0 == lane)?,
        number: number.parse().ok()?,
    };
    let state = ["running", "done", "waiting", "failed", "paused"]
        .into_iter()
        .find(|state| payload.get("state").and_then(Value::as_str) == Some(*state))?;
    let steps = transfer.flow().1.len();
    let step = payload
        .get("step")
        .and_then(Value::as_u64)
        .and_then(|step| usize::try_from(step).ok())?
        .clamp(1, steps);
    let finished = payload
        .get("finished")
        .and_then(Value::as_str)
        .and_then(|at| DateTime::parse_from_rfc3339(at).ok())
        .map(|at| at.timestamp());
    Some(transfer.shown(state, step, finished))
}

impl Transfer {
    /// It as the page lists it, in `state` at `step`, ended at `finished`.
    fn shown(&self, state: &'static str, step: usize, finished: Option<i64>) -> Held {
        let (flow, steps) = self.flow();
        let seed = self.seed();
        Held {
            key: self.key(),
            lane: LANES[self.lane].1,
            lane_key: LANES[self.lane].0,
            flow,
            container: self.container(),
            state,
            step,
            steps: steps.len(),
            step_name: steps[step - 1],
            started: self.started(),
            finished,
            bay: i64::try_from((seed >> 28) % 40).unwrap_or(0) + 1,
            manifest: 800 + (seed >> 34) % 120_000,
        }
    }
}

/// The transfer keyed `key` as the yard's log has it at `now` (#2747): one
/// the yard holds or one older, back to the log's start. `None` for a key of
/// none, or one past the log.
#[cfg_attr(feature = "v1_8", allow(dead_code))]
pub fn logged(key: &str, now: i64) -> Option<Held> {
    let transfer = transfer_of(key)?;
    let started = transfer.started();
    (started <= now && started > now - HISTORY_SECS).then(|| {
        let standing = transfer.standing(now);
        transfer.shown(standing.state, standing.step, standing.finished)
    })
}

/// Every transfer of the yard's log at `now` listed after the one keyed
/// `before` in the table's order (newest first, a tie in lane order) and
/// started after `after`, newest first, each as the page lists it and
/// as the sync would have emitted it for `source` (#2747). An empty
/// `before` is a table with no row: the log past what the yard holds. `None`
/// for a `before` that keys no transfer.
#[cfg_attr(feature = "v1_8", allow(dead_code))]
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
    let mut all: Vec<Transfer> = (0..LANES.len())
        .flat_map(|lane| started_between(lane, after, until))
        .filter(|t| t.started() < until || lane.is_none_or(|last| t.lane > last))
        .collect();
    all.sort_by_key(|t| (std::cmp::Reverse(t.started()), t.lane));
    Some(
        all.into_iter()
            .map(|t| {
                let standing = t.standing(now);
                (
                    t.shown(standing.state, standing.step, standing.finished),
                    t.item(source, now),
                )
            })
            .collect(),
    )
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
