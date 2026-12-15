//! What a transfer held as it went (#2859, spec #2857, interface 1.14.0):
//! the variables behind its trace, invented, standing for adapter #57's P06,
//! P16 and P17. Nothing is stored: [`fill`] derives every change from the
//! trace's entries, which the clock and the writes give.
//!
//! * **A variable** is the transfer's **own**, which every step sees, or
//!   **local** to one step, dropped when the next step begins or the
//!   transfer ends well. No name is both.
//! * **A value** is text or one of the transfer's messages
//!   ([`crate::messages`]), by its place. `statusIn` is written twice, so it
//!   has two versions; a message is never written back to an older one.
//! * **An entry's changes** ([`Entry::changes`]) are its writes in order,
//!   each with the value before and after, absent where it had none or has
//!   none any more. Setting a value again that it holds is no change. One
//!   entry may write one name twice: a `Discharge`'s first step writes both
//!   versions of `statusIn`.
//! * **The start state** ([`start`]) is kept by a [`STARTED`] alone.
//! * **A span** ([`spans`]) is a step's entries, or a pass' of a loop,
//!   labelled by the variable that names the pass: `bay` in a `Count` (`B01`
//!   to `B12`), `box` in a `Tally` (`1` to `130`).
//!
//! The flows, by what they have of their own: a `Discharge` holds
//! `instructions` longer than a line; a `Load` has a start state; a `Count`
//! loops, and the one that fails in pass 3 holds a `packingList` of
//! [`LONG_TEXT`] bytes, past the 64 KiB a block takes; a `Tally` has 527
//! entries and a local `attempt` still held where it stopped.

use knobas_adapter_sdk::spi::view::VALUE_TEXT;
use serde_json::{Value as Json, json};

use crate::family::pages::Shown;
use crate::lanes::{COUNT, Entry, TALLY, Told, stir};
use crate::messages;

/// The value of key `tab` that opens a transfer's *Variables* (#2862).
pub const TAB: &str = "variables";

/// The value of key `tab` that opens a transfer's *Changes* (spec #2939,
/// #2948), from the 1.16.0 build on: the same block, drawn as the folded
/// *Changes* and opening on the same `step`.
#[cfg_attr(not(since_1_16), allow(dead_code))]
pub const CHANGES_TAB: &str = "changes";

/// The flow whose transfers keep the values they started with.
pub const STARTED: &str = "Load";

/// How many bytes the failed `Count`'s `packingList` has.
pub const LONG_TEXT: usize = 70_000;

/// What a variable holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    Text(String),
    /// The transfer's message at this place, from 1 ([`messages::file`]).
    Message(usize),
}

/// A variable and what it holds at one moment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Variable {
    pub name: &'static str,
    /// The step it is local to, by name; `None` for the transfer's own.
    pub local: Option<&'static str>,
    pub value: Value,
}

/// One write of a trace entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub name: &'static str,
    /// The step it is local to, by name; `None` for the transfer's own.
    pub local: Option<&'static str>,
    /// `None` where it had no value.
    pub before: Option<Value>,
    /// `None` where it is gone with its step.
    pub after: Option<Value>,
}

/// The entries of one step, or of one pass of a loop.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    /// The step's name, or the value of the variable that names the pass.
    pub label: String,
    /// The pass, from 1; `None` for a step outside a loop.
    pub pass: Option<usize>,
    /// The step, or the pass' first one in the window, from 1.
    pub step: usize,
    /// Its first and last entry, as indices in the whole trace.
    pub first: usize,
    pub last: usize,
    /// Its entries as runs, `(first, last)`, where they are not one: a step
    /// of a transfer that walks two paths at once (#2964). Empty for one run,
    /// `first` to `last`.
    pub runs: Vec<(usize, usize)>,
    /// `ok` for each before the last, one that failed and was walked again or
    /// skipped too, as a steps bar draws it; the last's is how the transfer
    /// came to rest, `info` while it runs.
    pub tone: &'static str,
}

impl Span {
    /// Whether its entries, its runs where it has them, hold entry `at`
    /// (#2964).
    pub fn holds(&self, at: usize) -> bool {
        if self.runs.is_empty() {
            return (self.first..=self.last).contains(&at);
        }
        self.runs
            .iter()
            .any(|&(first, last)| (first..=last).contains(&at))
    }

    /// Its runs, one from `first` to `last` where it has no others.
    fn each_run(&self) -> Vec<(usize, usize)> {
        if self.runs.is_empty() {
            vec![(self.first, self.last)]
        } else {
            self.runs.clone()
        }
    }

    /// Takes entry `at`, after its last: on its last run where it follows
    /// it, else as a run of its own (#2964).
    fn take(&mut self, at: usize) {
        if at <= self.last {
            return;
        }
        if at == self.last + 1 {
            if let Some(run) = self.runs.last_mut() {
                run.1 = at;
            }
        } else {
            if self.runs.is_empty() {
                self.runs.push((self.first, self.last));
            }
            self.runs.push((at, at));
        }
        self.last = at;
    }
}

/// The transfer a trace is of: what its variables are derived from.
#[derive(Clone, Debug)]
pub struct About {
    pub flow: &'static str,
    pub seed: u64,
    pub container: String,
    /// The bay it is stowed at, from 1.
    pub bay: i64,
    /// Whether the clock walks it to a failure.
    pub fails: bool,
    /// Whether it walks two paths at once (#2964): its
    /// [`crate::lanes::AT_ONCE`] steps run side by side.
    #[cfg(since_1_17)]
    pub paired: bool,
}

fn text(value: impl Into<String>) -> Value {
    Value::Text(value.into())
}

/// The values `about` started with, by name; `None` for a flow that keeps
/// none.
pub fn start(about: &About) -> Option<Vec<Variable>> {
    (about.flow == STARTED).then(|| {
        [
            ("carrier", text("Nordhafen Feeder")),
            ("container", text(about.container.clone())),
            ("instructions", text(INSTRUCTIONS)),
            ("status", text("booked")),
        ]
        .into_iter()
        .map(|(name, value)| Variable {
            name,
            local: None,
            value,
        })
        .collect()
    })
}

/// Words longer than a line.
const INSTRUCTIONS: &str = "Keep upright. Plug in within 30 minutes of landing and log the set point. \
Do not stack above tier 3, and leave the door side clear for the customs inspection booked at the gate.";

/// Fill each of `entries`, the whole trace of `about` oldest first, with what
/// it changed.
pub fn fill(about: &About, entries: &mut [Entry]) {
    let mut held = start(about).unwrap_or_default();
    for entry in entries {
        entry.changes = changes(about, entry, &held);
        apply(&mut held, &entry.changes);
    }
}

/// Every variable as it stood before entry `at` of `trace`, `about`'s whole
/// one, by name: what a window that begins there found. At the trace's
/// length, as it stands now.
pub fn held_before(about: &About, trace: &[Entry], at: usize) -> Vec<Variable> {
    let mut held = start(about).unwrap_or_default();
    for entry in &trace[..at.min(trace.len())] {
        apply(&mut held, &entry.changes);
    }
    held
}

fn apply(held: &mut Vec<Variable>, changes: &[Change]) {
    for change in changes {
        held.retain(|variable| variable.name != change.name);
        if let Some(value) = change.after.clone() {
            held.push(Variable {
                name: change.name,
                local: change.local,
                value,
            });
        }
    }
    held.sort_by_key(|variable| variable.name);
}

/// What `entry` writes over `held`.
fn changes(about: &About, entry: &Entry, held: &[Variable]) -> Vec<Change> {
    let mut sets = Vec::new();
    match entry.told {
        Told::Began => began(about, entry, &mut sets),
        Told::Worked if (about.flow, entry.step) == (TALLY, 4) => {
            sets.push(("weight", false, text(weight(about, entry.pass))));
        }
        Told::Tried(n) => sets.push(("attempt", true, text(n.to_string()))),
        Told::Rested => sets.push(("status", false, text(rest_word(entry.tone)))),
        Told::Worked | Told::Wrote => {}
    }
    // The step before is over, or the transfer is: what was local to it goes.
    let over = entry.told == Told::Began || (entry.told, entry.tone) == (Told::Rested, "ok");
    // But for a step that runs on beside the one that begins (#2964).
    #[cfg(since_1_17)]
    let beside = |v: &Variable| {
        let (first, second) = crate::lanes::AT_ONCE;
        about.paired && entry.step_name == second && v.local == Some(first)
    };
    #[cfg(not(since_1_17))]
    let beside = |_: &Variable| false;
    let mut written: Vec<Change> = held
        .iter()
        .filter(|v| {
            over && v.local.is_some()
                && !beside(v)
                && !sets.iter().any(|(name, ..)| *name == v.name)
        })
        .map(|v| Change {
            name: v.name,
            local: v.local,
            before: Some(v.value.clone()),
            after: None,
        })
        .collect();
    for (name, local, value) in sets {
        let before = written
            .iter()
            .rev()
            .find(|change| change.name == name)
            .map(|change| change.after.clone())
            .unwrap_or_else(|| {
                let variable = held.iter().find(|v| v.name == name)?;
                Some(variable.value.clone())
            });
        let stands = match (&before, &value) {
            (Some(Value::Message(held)), Value::Message(place)) => place <= held,
            (Some(before), value) => before == value,
            (None, _) => false,
        };
        if !stands {
            written.push(Change {
                name,
                local: local.then_some(entry.step_name),
                before,
                after: Some(value),
            });
        }
    }
    written
}

fn rest_word(tone: &str) -> &'static str {
    match tone {
        "ok" => "done",
        "err" => "stopped",
        "warn" => "waiting",
        _ => "held",
    }
}

/// What the start of `entry`'s step sets: `(name, local, value)`, in order.
fn began(about: &About, entry: &Entry, sets: &mut Vec<(&'static str, bool, Value)>) {
    let (step, pass) = (entry.step, entry.pass);
    let mut own = |name, value| sets.push((name, false, value));
    own("status", text(status(about.flow, step)));
    if step == 1 {
        own("container", text(about.container.clone()));
    }
    match (about.flow, step) {
        ("Discharge", 1) => own("instructions", text(INSTRUCTIONS)),
        (COUNT, 1) => {
            own("differences", text("0"));
            own("packingList", text(packing_list(about)));
        }
        (COUNT, 2) => own("bay", text(format!("B{:02}", pass.unwrap_or(1)))),
        (COUNT, 3) => own("counted", text(counted(about, pass).to_string())),
        (COUNT, 4) if fails_in(about, pass) => own("differences", text("1")),
        (TALLY, 3) => own("box", text(pass.unwrap_or(1).to_string())),
        (COUNT | TALLY, _) => {}
        (_, 2) => own("bay", text(format!("B{:02}", about.bay))),
        _ => {}
    }
    for place in messages::written_at(about.flow, step, pass) {
        own(messages::name(place), Value::Message(place));
    }
    let local = match entry.step_name {
        "Unlash" => Some(("gang", format!("Gang {}", about.seed % 6 + 1))),
        "Lift" => Some(("crane", format!("STS-{:02}", (about.seed >> 4) % 8 + 1))),
        "Lash" => Some(("rods", ((about.seed >> 8) % 9 + 8).to_string())),
        "Scan" => Some(("reader", format!("RDR-{}", pass.unwrap_or(1) % 3 + 1))),
        "Compare" => {
            let more = usize::from(fails_in(about, pass));
            Some(("expected", (in_bay(about, pass) - more).to_string()))
        }
        "Weigh" => Some(("gross", format!("{} kg", gross(about, pass.unwrap_or(1))))),
        _ => None,
    };
    if let Some((name, value)) = local {
        sets.push((name, true, text(value)));
    }
}

/// What `status` says while step `step` of `flow` runs: one word for a whole
/// loop, so its passes do not each write it.
fn status(flow: &str, step: usize) -> &'static str {
    let words: [&str; 5] = match flow {
        "Discharge" => ["berthing", "unlashing", "lifting", "stacking", ""],
        "Load" => ["picking", "lifting", "lashing", "sealing", "sailing"],
        "Restow" => ["unlashing", "lifting", "lashing", "", ""],
        COUNT => ["opening", "counting", "counting", "counting", "closing"],
        _ => ["unloading", "zeroing", "weighing", "weighing", ""],
    };
    words[step - 1]
}

/// Whether `about`, a `Count`, finds more in the bay of `pass` than planned:
/// the one that fails does in its third.
fn fails_in(about: &About, pass: Option<usize>) -> bool {
    about.fails && pass == Some(3)
}

/// How many containers a `Count` finds in the bay of `pass`.
fn in_bay(about: &About, pass: Option<usize>) -> usize {
    let pass = pass.unwrap_or(1) as u64;
    3 + usize::try_from(stir(about.seed ^ pass) % 5).unwrap_or(0)
}

/// How many a `Count` has counted once it scanned the bay of `pass`.
fn counted(about: &About, pass: Option<usize>) -> usize {
    (1..=pass.unwrap_or(1))
        .map(|n| in_bay(about, Some(n)))
        .sum()
}

/// What box `n` of a `Tally` weighs, in kg.
fn gross(about: &About, n: usize) -> u64 {
    180 + stir(about.seed ^ ((n as u64) << 8)) % 900
}

/// What the boxes up to `pass` weigh together.
fn weight(about: &About, pass: Option<usize>) -> String {
    let all: u64 = (1..=pass.unwrap_or(1)).map(|n| gross(about, n)).sum();
    format!("{all} kg")
}

/// A `Count`'s packing list, a line a pallet: three, or for the one that
/// fails [`LONG_TEXT`] bytes of them.
fn packing_list(about: &About) -> String {
    let line = |n: usize| format!("{n:05};{};pallet;{}\n", about.container, n % 24 + 1);
    if !about.fails {
        return (1..=3).map(line).collect();
    }
    let mut list: String = (1..).map(line).take(LONG_TEXT / 24 + 1).collect();
    list.truncate(LONG_TEXT);
    list
}

/// Transfer `transfer`'s *Variables* tab (#2862): the writes of `trace`, its
/// whole one and not empty, as a *values by step* block, a column a step and
/// a column a pass, whose header opens *Trace* at its first entry. Of a long
/// trace it covers the entries the address shows ([`Shown`], #2861), with
/// what it held before them under *Before entry N*; one that is whole begins
/// with *Start* where its flow keeps a start state. It opens on `entry`, the
/// one the address names, where the block covers it, else on the newest it
/// covers. The transfer stands or stopped at the trace's last entry, whatever
/// the address says. From the 1.16.0 build on the block names `view` (`TAB`'s
/// *Step by step*, or [`CHANGES_TAB`]'s *Changes*, #2948) and picks the open
/// step by [`PICK`].
pub fn values_by_step(
    view: &str,
    transfer: &str,
    about: &About,
    trace: &[Entry],
    entry: Option<usize>,
    shown: &Shown,
) -> Json {
    let (first, last) = (shown.first, shown.end - 1);
    let run = Run::of(about.flow, trace);
    let column_of = |span: &Span| {
        let mut column = json!({
            "label": span.label, "tone": span.tone, "first": span.first, "last": span.last,
            "state": shown.opening(span.first),
        });
        // A step of a transfer that walks two paths at once (#2964).
        if !span.runs.is_empty() {
            let runs = span.runs.iter();
            column["runs"] = runs
                .map(|(first, last)| json!({ "first": first, "last": last }))
                .collect();
        }
        column
    };
    let shown_spans = spans(trace, (first, last));
    let columns: Vec<Json> = if cfg!(since_1_16) {
        steps(about.flow, &shown_spans, trace)
            .into_iter()
            .map(|step| {
                let mut column = column_of(&step.span);
                run.describe(step.span.first, &mut column);
                if let Some(line) = step.looped {
                    column["loop"] = json!(line);
                    let pass_of = |pass: &Span| {
                        let mut column = column_of(pass);
                        // A Tally's box is only its number (#2962): its
                        // pass is left unnamed and hands it.
                        if about.flow == TALLY {
                            column["number"] = column["label"].take();
                            column.as_object_mut().map(|column| column.remove("label"));
                        }
                        run.times(pass.first, &mut column);
                        column
                    };
                    column["passes"] = step.passes.iter().map(pass_of).collect();
                    // Whatever passes the window holds: the loop of the whole
                    // run keeps them, and writes them in this window too.
                    if let Some(keeps) = run
                        .keeps_at(step.span.first)
                        .filter(|_| !step.passes.is_empty())
                    {
                        column["keeps"] = json!(keeps);
                    }
                }
                column
            })
            .collect()
    } else {
        shown_spans.iter().map(column_of).collect()
    };
    let value = |value: &Value| held(transfer, about.flow, value, shown);
    let mut writes: Vec<Json> = Vec::new();
    for (entry, at) in trace[first..=last].iter().zip(first..) {
        let stamp = |mut write: Json| {
            write["entry"] = json!(at);
            write["at"] = json!(crate::lanes::spelled_ms(entry.at_ms));
            write
        };
        if cfg!(since_1_16) {
            writes.extend(run.kept(at, Kept::Before).into_iter().map(stamp));
            writes.extend(run.passed_in(about, at).into_iter().map(stamp));
        }
        for change in &entry.changes {
            let mut write = named(change.name, change.local);
            for (side, held) in [("before", &change.before), ("after", &change.after)] {
                if let Some(held) = held {
                    write[side] = value(held);
                }
            }
            writes.push(stamp(write));
        }
        if cfg!(since_1_16) {
            writes.extend(run.came_back(at).into_iter().map(stamp));
            writes.extend(run.kept(at, Kept::After).into_iter().map(stamp));
        }
    }
    let focus = entry.filter(|at| (first..=last).contains(at));
    let mut block = json!({
        "type": "values_by_step", "columns": columns, "writes": writes,
        "focus": focus.unwrap_or(last), "stands": trace.len() - 1,
    });
    if cfg!(since_1_16) {
        block["view"] = json!(view);
        block["pick"] = json!(PICK);
    }
    if cfg!(since_1_17) {
        block["open"] = json!(OPEN_VALUE);
    }
    let (label, started) = if first == 0 {
        ("Start".to_owned(), start(about))
    } else {
        let before = held_before(about, trace, first);
        (format!("Before entry {first}"), Some(before))
    };
    if cfg!(since_1_16) {
        panel_names(
            &mut block,
            (about.flow, trace),
            &shown_spans,
            started.as_deref(),
        );
    }
    if let Some(started) = started {
        let mut values: Vec<Json> = started
            .iter()
            .map(|variable| {
                let mut one = named(variable.name, variable.local);
                one["value"] = value(&variable.value);
                one
            })
            .collect();
        if cfg!(since_1_16) && first > 0 {
            values.extend(run.kept_before(first));
        }
        block["before"] = json!({ "label": label, "values": values });
    }
    if let Some(part) = shown.part() {
        block["window"] = part;
    }
    block
}

/// What each step of `block`, a transfer's values by step block, called,
/// and its lines (spec #2939, #2945, from the 1.16.0 build on): a `Lift`
/// calls its lane's `Restow`, which the rail lane no longer runs
/// ([`crate::lanes::GONE`]), so there the call is gone; and each `err` or
/// `warn` entry of a step or a pass, the step's heading aside, is one of its
/// lines, an error naming the lane and the step it stopped at in a chip that
/// opens the lane. `lane` is the transfer's lane, by key and name.
#[cfg(since_1_16)]
pub fn hand_calls(block: &mut Json, trace: &[Entry], lane: (&str, &str)) {
    let Some(columns) = block["columns"].as_array_mut() else {
        return;
    };
    for column in columns {
        calls_of(column, trace, lane);
        // `get_mut`, not an index: indexing a column without passes would write `"passes": null`.
        let passes = column.get_mut("passes").and_then(Json::as_array_mut);
        for pass in passes.into_iter().flatten() {
            calls_of(pass, trace, lane);
        }
    }
}

/// A chip of `named`, a flow or a step, on `lane`, opening the yard at that
/// lane: gone where the yard no longer runs the two together (#2941's chip,
/// its shape).
#[cfg(since_1_16)]
fn lane_chip((key, name): (&str, &str), named: &str) -> Json {
    if (key, named) == crate::lanes::GONE {
        json!({ "name": named, "gone": true })
    } else {
        json!({ "context": name, "name": named, "path": "", "state": { "scope": [key] } })
    }
}

#[cfg(since_1_16)]
fn calls_of(column: &mut Json, trace: &[Entry], lane: (&str, &str)) {
    let entry = |at: &Json| at.as_u64().and_then(|n| usize::try_from(n).ok());
    let (Some(first), Some(last)) = (entry(&column["first"]), entry(&column["last"])) else {
        return;
    };
    // Its entries, its runs where it has them (#2964).
    let runs: Vec<(usize, usize)> = match column["runs"].as_array() {
        Some(runs) => runs
            .iter()
            .filter_map(|run| Some((entry(&run["first"])?, entry(&run["last"])?)))
            .collect(),
        None => vec![(first, last)],
    };
    let end = trace.len().saturating_sub(1);
    let entries: Vec<&Entry> = runs
        .iter()
        .flat_map(|(first, last)| &trace[*first..=(*last).min(end)])
        .collect();
    if entries.iter().any(|e| e.heading && e.step_name == "Lift") {
        column["called"] = json!([lane_chip(lane, "Restow")]);
    }
    let lines: Vec<Json> = entries
        .iter()
        .filter(|e| !e.heading && matches!(e.tone, "err" | "warn"))
        .map(|e| {
            let mut line = json!({ "tone": e.tone, "text": e.text });
            if e.tone == "err" {
                line["chips"] = json!([lane_chip(lane, e.step_name)]);
            }
            line
        })
        .collect();
    if !lines.is_empty() {
        column["lines"] = json!(lines);
    }
}

/// The names of a transfer's keys, which *Step by step*'s panel tags
/// *key* (spec #2939, #2944, from the 1.16.0 build on).
pub const KEYS: [&str; 2] = ["carrier", "container"];

/// Hand `block` the transfer's [`KEYS`] and its one name not set yet (spec
/// #2939, #2944): the first of its own names the window writes after its
/// first step that held no value before it. The panel lists it *not set
/// yet* until the step that sets it. A parameter is never one.
fn panel_names(
    block: &mut Json,
    (flow, trace): (&str, &[Entry]),
    spans: &[Span],
    started: Option<&[Variable]>,
) {
    block["keys"] = json!(KEYS);
    // A name the flow's loop keeps is the loop's, never one of the item's (#2947).
    let kept = |name: &str| {
        KEEPS
            .iter()
            .any(|(of, names)| *of == flow && names.contains(&name))
    };
    let Some(first) = spans.first() else {
        return;
    };
    let held = |name: &str| started.is_some_and(|held| held.iter().any(|v| v.name == name));
    let mut seen: Vec<&str> = Vec::new();
    for (entry, at) in trace[first.first..=spans.last().map_or(first.last, |s| s.last)]
        .iter()
        .zip(first.first..)
    {
        for change in entry
            .changes
            .iter()
            .filter(|c| c.local.is_none() && c.after.is_some())
        {
            if kept(change.name) {
                continue;
            }
            if at > first.last && !held(change.name) && !seen.contains(&change.name) {
                block["unset"] = json!([change.name]);
                return;
            }
            seen.push(change.name);
        }
    }
}

/// The view-state key that holds the step *Step by step* opens (spec #2939,
/// #2942), from the 1.16.0 build on: the step's first entry in the whole
/// trace, read as an `entry` is for the window that holds it.
pub const PICK: &str = "step";

/// The view-state key that holds a value's name opened from a link outside
/// the block (#2973), from the 1.17.0 build on.
#[cfg_attr(not(since_1_17), allow(dead_code))]
pub const OPEN_VALUE: &str = "value";

/// One step of a run as *Step by step* draws it (spec #2939, #2946, from the
/// 1.16.0 build on): a span, or a loop over the spans of its passes.
struct RunStep {
    /// The step, or the whole loop: its label, its tone (its last pass's),
    /// and the entries of its passes.
    span: Span,
    /// What a loop runs over; `None` for a step that is none.
    looped: Option<&'static str>,
    /// A loop's passes, in order: none where it found nothing.
    passes: Vec<Span>,
}

/// What each loop of the yard is called, says it runs over, and the kind
/// beside its name: `(flow's step, label, kind, loop)` (#2946). A `Count`'s
/// bays and a `Tally`'s boxes are the passes of its loop. `Lash`, where a
/// flow has it, is a loop that ran once, its one pass the step, and `Seal` a
/// loop that found nothing, so both show however the trace runs.
const LOOPS: [(&str, &str, &str, &str); 4] = [
    (
        COUNT,
        "Count bays",
        "Subflow",
        "once for each bay of the lane",
    ),
    (
        TALLY,
        "Weigh boxes",
        "Subflow",
        "once for each box on the wagon",
    ),
    ("Lash", "Lash", "Lashing", "once for each lashing gang"),
    ("Seal", "Seal", "Customs seal", "once for each customs hold"),
];

/// What the loop that step `step` of the yard is says it runs over
/// ([`LOOPS`]), where it is one (#2976): what the steps bar hands as a
/// step's `loop`, a `Count`'s and a `Tally`'s by their flow. `None` for a
/// step that is no loop.
pub(crate) fn loop_line(step: &str) -> Option<&'static str> {
    LOOPS
        .iter()
        .find(|(name, ..)| *name == step)
        .map(|(.., line)| *line)
}

/// Whether `span` is the loop that found nothing (#2946): it is passed
/// nothing and hands nothing back.
fn found_nothing(span: &Span) -> bool {
    span.pass.is_none() && span.label == "Seal"
}

/// The names the engine keeps for each loop of several passes (#2947):
/// `(flow's step, [its list, the entry it stands at, its counter])`. The
/// list is named by its base, written `bays[0]`, `bays[1]`; the entry is the
/// variable that names the pass, which the trace writes.
const KEEPS: [(&str, [&str; 3]); 2] = [
    (COUNT, ["bays", "bay", "index"]),
    (TALLY, ["boxes", "box", "index"]),
];

/// The steps of a run of flow `flow` from its `spans`, in order (#2946):
/// consecutive passes are one loop, and a `Lash` and a `Seal` are loops of
/// one pass and of none. A loop of several passes owns its first entry, where
/// the engine sets up its list, and, once the run went on past it, its last,
/// where it counts the last pass (#2947): its first pass begins an entry
/// after it, and its last ends an entry before it. A window that cuts a pass
/// leaves it whole.
fn steps(flow: &str, spans: &[Span], trace: &[Entry]) -> Vec<RunStep> {
    let mut steps: Vec<RunStep> = Vec::new();
    let found = |name: &str| LOOPS.iter().find(|(of, ..)| *of == name);
    for span in spans {
        if span.pass.is_some() {
            if let Some(step) = steps
                .last_mut()
                .filter(|step| step.passes.last().is_some_and(|p| p.pass.is_some()))
            {
                (step.span.last, step.span.tone) = (span.last, span.tone);
                step.passes.push(span.clone());
                continue;
            }
            let (_, label, _, line) = found(flow).expect("a flow with a loop names it");
            let mut whole = span.clone();
            whole.label = (*label).to_owned();
            steps.push(RunStep {
                span: whole,
                looped: Some(line),
                passes: vec![span.clone()],
            });
            continue;
        }
        let (looped, passes) = match found(&span.label) {
            Some(&(_, _, _, line)) if span.label == "Lash" => {
                let mut pass = span.clone();
                pass.label = "gang 1".to_owned();
                (Some(line), vec![pass])
            }
            Some(&(_, _, _, line)) => (Some(line), Vec::new()),
            None => (None, Vec::new()),
        };
        steps.push(RunStep {
            span: span.clone(),
            looped,
            passes,
        });
    }
    for step in &mut steps {
        if step.passes.len() < 2 || step.passes[0].pass.is_none() {
            continue;
        }
        let head = &mut step.passes[0];
        let begins = head.first == 0 || trace[head.first - 1].pass != head.pass;
        if head.pass == Some(1) && begins && head.first < head.last {
            head.first += 1;
        }
        let tail = step.passes.last_mut().expect("passes");
        let went_on = trace.get(tail.last + 1).is_some_and(|e| e.pass.is_none());
        if went_on && tail.first < tail.last {
            tail.last -= 1;
        }
    }
    steps
}

/// What a step of a transfer's run is as *Step by step* draws it (spec #2939,
/// #2942, from the 1.16.0 build on), from its whole trace: every step in the
/// order the run reached it, a loop's passes inside it (#2946), whatever
/// window the address shows, so its number holds across windows.
struct Run {
    /// Each step and pass of the whole trace; a loop's own entries (#2947)
    /// lie in none.
    spans: Vec<Span>,
    /// When each entry of the trace began, and when the last ended where the
    /// transfer came to rest; Unix milliseconds.
    at_ms: Vec<i64>,
    rested: Option<i64>,
    /// The steps, a loop one, by their entries.
    steps: Vec<Span>,
    /// What each step is said to be beside its name.
    kinds: Vec<&'static str>,
    /// Each loop that keeps names (#2947).
    loops: Vec<KeptLoop>,
}

/// A loop of several passes and the names it keeps (#2947).
struct KeptLoop {
    names: [&'static str; 3],
    /// Its first and last entry.
    first: usize,
    last: usize,
    /// Whether it owns its first entry, and its last.
    head: bool,
    tail: bool,
    /// Each pass's first entry and label, in order.
    passes: Vec<(usize, String)>,
}

/// Where at an entry a loop's own write stands: before its parameters
/// passed in, or after those that came back.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kept {
    Before,
    After,
}

impl KeptLoop {
    /// The loop's list, one write a pass: `bays[0]` is the first pass's
    /// label.
    fn list(&self) -> impl Iterator<Item = (String, &str)> {
        let base = self.names[0];
        self.passes
            .iter()
            .enumerate()
            .map(move |(n, (_, label))| (format!("{base}[{n}]"), label.as_str()))
    }

    /// The counter where entry `at`, inside the loop, stands: the place of
    /// the last pass begun, from 0; `None` before the first.
    fn counted(&self, at: usize) -> Option<usize> {
        self.passes.iter().rposition(|(first, _)| *first <= at)
    }
}

impl Run {
    fn of(flow: &str, trace: &[Entry]) -> Self {
        let whole = spans(trace, (0, trace.len().saturating_sub(1)));
        let at_ms = trace.iter().map(|entry| entry.at_ms).collect();
        let rested = crate::lanes::ends(trace)
            .and(trace.last())
            .map(|end| end.at_ms);
        let (mut spans, mut placed, mut kinds, mut loops) =
            (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for step in steps(flow, &whole, trace) {
            let looped = step.passes.first().is_some_and(|p| p.pass.is_some());
            placed.push(step.span.clone());
            kinds.push(match LOOPS.iter().find(|(name, ..)| *name == flow) {
                Some((_, _, said, _)) if looped => said,
                _ => kind(trace[step.span.first].step_name),
            });
            if !looped {
                spans.push(step.span);
                continue;
            }
            if let Some((_, names)) = KEEPS
                .iter()
                .find(|(of, _)| *of == flow)
                .filter(|_| step.passes.len() > 1)
            {
                loops.push(KeptLoop {
                    names: *names,
                    first: step.span.first,
                    last: step.span.last,
                    head: step.passes[0].first > step.span.first,
                    tail: step.passes.last().is_some_and(|p| p.last < step.span.last),
                    passes: step
                        .passes
                        .iter()
                        .map(|p| (p.first, p.label.clone()))
                        .collect(),
                });
            }
            spans.extend(step.passes);
        }
        Self {
            spans,
            at_ms,
            rested,
            steps: placed,
            kinds,
            loops,
        }
    }

    /// When what ends at entry `last` ended: as the entry after it began, or
    /// where the run came to rest.
    fn ended_at(&self, last: usize) -> Option<i64> {
        self.at_ms
            .get(last + 1)
            .copied()
            .or(self.rested.filter(|_| last + 1 == self.at_ms.len()))
    }

    /// Adds the pass at entry `first` when it began and ended, where it did.
    fn times(&self, first: usize, column: &mut Json) {
        let Some(span) = self.spans.iter().find(|span| span.holds(first)) else {
            return;
        };
        column["began"] = json!(crate::lanes::spelled_ms(self.at_ms[span.first]));
        if let Some(ended) = self.ended_at(span.last) {
            column["ended"] = json!(crate::lanes::spelled_ms(ended));
        }
    }

    /// Adds the column at entry `first` its number in the run, its kind, and
    /// when it began and ended, where it did: a loop from its first entry to
    /// its last.
    fn describe(&self, first: usize, column: &mut Json) {
        let Some(n) = self.steps.iter().position(|step| step.holds(first)) else {
            return;
        };
        let (from, to) = (self.steps[n].first, self.steps[n].last);
        column["number"] = json!((n + 1).to_string());
        column["kind"] = json!(self.kinds[n]);
        column["began"] = json!(crate::lanes::spelled_ms(self.at_ms[from]));
        if let Some(ended) = self.ended_at(to) {
            column["ended"] = json!(crate::lanes::spelled_ms(ended));
        }
    }

    /// The parameters passed into the step or pass that begins at entry
    /// `at`, none at any other: the container as `unit`, and a pass's place in
    /// its loop.
    fn passed_in(&self, about: &About, at: usize) -> Vec<Json> {
        let Some(span) = self
            .spans
            .iter()
            .find(|span| span.first == at && !found_nothing(span))
        else {
            return Vec::new();
        };
        let mut params = vec![parameter(
            "in",
            "unit",
            &about.container,
            Some("$container"),
        )];
        if let Some(pass) = span.pass {
            params.push(parameter(
                "in",
                "pass",
                &pass.to_string(),
                Some("position()"),
            ));
        }
        params
    }

    /// The parameters the step or pass that ends at entry `at` handed back:
    /// how it ended, `outcome`, by every one but a run's first step and one
    /// still running, which hands nothing back yet; and a pass its place,
    /// `pass`, as it was passed in (#2947).
    fn came_back(&self, at: usize) -> Vec<Json> {
        let Some(n) = self.spans.iter().position(|span| span.last == at) else {
            return Vec::new();
        };
        if n == 0 || self.ended_at(at).is_none() || found_nothing(&self.spans[n]) {
            return Vec::new();
        }
        let mut params = vec![parameter(
            "out",
            "outcome",
            rest_word(self.spans[n].tone),
            None,
        )];
        if let Some(pass) = self.spans[n].pass {
            params.push(parameter("out", "pass", &pass.to_string(), None));
        }
        params
    }

    /// The names the loop of the whole run that holds entry `at` keeps
    /// (#2947); `None` outside every loop of several passes.
    fn keeps_at(&self, at: usize) -> Option<[&'static str; 3]> {
        self.loops
            .iter()
            .find(|l| (l.first..=l.last).contains(&at))
            .map(|l| l.names)
    }

    /// What a loop's engine writes at entry `at`, `when` there (#2947): its
    /// list where it owns its first entry, before anything; its counter as
    /// each pass begins, before what is passed in; and, where it owns its
    /// last entry, the counter of every pass, after the rest.
    fn kept(&self, at: usize, when: Kept) -> Vec<Json> {
        let Some(kept) = self.loops.iter().find(|l| (l.first..=l.last).contains(&at)) else {
            return Vec::new();
        };
        let counter = |n: usize| {
            let mut write = named(kept.names[2], None);
            write["after"] = json!({ "type": "text", "text": n.to_string() });
            if n > 0 {
                write["before"] = json!({ "type": "text", "text": (n - 1).to_string() });
            }
            write
        };
        let mut writes = Vec::new();
        if when == Kept::Before && kept.head && at == kept.first {
            for (name, label) in kept.list() {
                let mut write = named(&name, None);
                write["after"] = json!({ "type": "text", "text": label });
                writes.push(write);
            }
        }
        if let Some(n) = kept.passes.iter().position(|(first, _)| *first == at)
            && when == Kept::Before
        {
            writes.push(counter(n));
        }
        if when == Kept::After && kept.tail && at == kept.last {
            writes.push(counter(kept.passes.len()));
        }
        writes
    }

    /// What a loop's engine kept before entry `at`, where a window begins
    /// inside the loop (#2947): its list, and its counter once a pass began.
    fn kept_before(&self, at: usize) -> Vec<Json> {
        let Some(kept) = self.loops.iter().find(|l| l.first < at && at <= l.last) else {
            return Vec::new();
        };
        let value = |text: &str| json!({ "type": "text", "text": text });
        let mut values: Vec<Json> = if kept.head {
            kept.list()
                .map(|(name, label)| json!({ "name": name, "value": value(label) }))
                .collect()
        } else {
            Vec::new()
        };
        if let Some(n) = kept.counted(at - 1) {
            values.push(json!({ "name": kept.names[2], "value": value(&n.to_string()) }));
        }
        values
    }
}

/// Where entry `at` of a run of flow `flow` stands as *Step by step* opens
/// it (spec #2939, #2949, the 1.16.0 build): the step's number in the run,
/// as its column says it, the first entry of the step or loop that holds it,
/// its `step` value, and for a loop of passes its label and how many passes
/// ran it. `None` past the trace. What a mark of the transfer's model dialog
/// is labelled, opens and says it called.
pub(crate) fn opened(flow: &str, trace: &[Entry], at: usize) -> Option<Opened> {
    let spans = spans(trace, (0, trace.len().saturating_sub(1)));
    let (n, step) = steps(flow, &spans, trace)
        .into_iter()
        .enumerate()
        .find(|(_, step)| step.span.holds(at))?;
    let looped = step
        .passes
        .iter()
        .any(|pass| pass.pass.is_some())
        .then(|| (step.span.label.clone(), step.passes.len()));
    Some(Opened {
        number: n + 1,
        first: step.span.first,
        looped,
    })
}

/// Where an entry stands as *Step by step* opens it: see [`opened`].
pub(crate) struct Opened {
    /// The step's number in the run, as its column's `number` says it.
    pub(crate) number: usize,
    /// The first entry of the step, or of the loop, that holds it.
    pub(crate) first: usize,
    /// For a loop of passes, its label and how many passes ran it.
    pub(crate) looped: Option<(String, usize)>,
}

/// The kind of the step named `step`, as *Step by step* and the model
/// dialog's card say it (#2949, #2981).
pub(crate) fn kind_of(step: &str) -> &'static str {
    kind(step)
}

/// A parameter of one step, passed `side` (`in` or `out`), with the
/// expression that produced it where there is one.
fn parameter(side: &str, name: &str, value: &str, expression: Option<&str>) -> Json {
    let mut write =
        json!({ "name": name, "side": side, "after": { "type": "text", "text": value } });
    if let Some(expression) = expression {
        write["expression"] = json!(expression);
    }
    write
}

/// The kind of the step named `step`, as *Step by step* says it beside the
/// name.
fn kind(step: &str) -> &'static str {
    match step {
        "Berth" => "Berthing",
        "Unlash" | "Lash" => "Lashing",
        "Lift" | "Unload" => "Crane move",
        "Stack" => "Stacking",
        "Pick" => "Yard pick",
        "Seal" => "Customs seal",
        "Sail" => "Departure",
        "Open" => "Start",
        "Locate" => "Lookup",
        "Scan" => "Scanner read",
        "Compare" => "Check",
        "Close" => "End",
        "Zero" => "Scale reset",
        _ => "Scale read",
    }
}

/// A name with the line of a local one, as the block's writes and values and
/// a trace entry's changes carry it.
pub(crate) fn named(name: &str, local: Option<&str>) -> Json {
    match local {
        Some(step) => json!({ "name": name, "local": format!("local to {step}") }),
        None => json!({ "name": name }),
    }
}

/// `value` of a variable of transfer `transfer` of flow `flow` as a view
/// carries it: a text, cut where it is past [`VALUE_TEXT`], or the message as
/// a loose file with the address that opens it, worded as its chip on *Trace*.
/// Where the page has no *Messages* tab (`shown.messages`), a message is its
/// words alone.
pub(crate) fn held(transfer: &str, flow: &str, value: &Value, shown: &Shown) -> Json {
    match value {
        Value::Text(text) if text.len() > VALUE_TEXT => {
            let cut = &text[..text.floor_char_boundary(VALUE_TEXT)];
            json!({ "type": "text", "text": cut, "cut": true })
        }
        Value::Text(text) => json!({ "type": "text", "text": text }),
        Value::Message(place) => {
            let Some(stay) = &shown.messages else {
                return json!({ "type": "text", "text": messages::label(*place) });
            };
            let (path, state) = messages::opening(transfer, *place, stay);
            let mut out = json!({
                "type": "file", "file": messages::file(transfer, flow, *place),
                "opens": { "label": messages::label(*place), "path": path, "state": state },
            });
            if cfg!(since_1_17) {
                out["tag"] = json!(format!("m{place}"));
            }
            out
        }
    }
}

/// The steps and passes of `trace`, a whole one, whose entries lie in `first`
/// to `last` (indices, both in), each cut to them: a block's columns and a
/// steps bar's segments. Consecutive ones of `pass` are one loop.
pub fn spans(trace: &[Entry], (first, last): (usize, usize)) -> Vec<Span> {
    let mut spans: Vec<Span> = Vec::new();
    // What names the pass. A pass walked again after a *Restart…* finds it
    // set and writes no change, so it is held from entry to entry.
    let mut named = None;
    for (at, entry) in trace.iter().enumerate() {
        // What a step says that runs beside the one begun after it (#2964):
        // it goes on that step's own span, as a run of its own.
        let beside = (!entry.heading && entry.told == Told::Worked)
            .then(|| {
                let of = |span: &Span| (span.step, span.pass) == (entry.step, entry.pass);
                spans.iter().rposition(of)
            })
            .flatten()
            .filter(|n| n + 1 < spans.len());
        if let Some(n) = beside {
            spans[n].take(at);
            continue;
        }
        let goes_on = spans.last().is_some_and(|span| {
            !entry.heading || (entry.pass.is_some() && entry.pass == span.pass)
        });
        if !goes_on {
            spans.push(Span {
                label: entry.step_name.to_owned(),
                pass: entry.pass,
                step: entry.step,
                first: at,
                last: at,
                runs: Vec::new(),
                tone: "ok",
            });
        }
        let Some(span) = spans.last_mut() else {
            continue;
        };
        span.take(at);
        for change in &entry.changes {
            if let ("bay" | "box", Some(Value::Text(name))) = (change.name, &change.after) {
                named = Some(name);
            }
        }
        if let (Some(_), Some(name)) = (entry.pass, named) {
            span.label.clone_from(name);
        }
    }
    if let Some(span) = spans.last_mut() {
        span.tone = crate::lanes::ends(trace).map_or("info", |end| end.tone);
    }
    // Each cut to the runs the window holds (#2964), each run to the window.
    spans.retain_mut(|span| {
        let runs: Vec<(usize, usize)> = span
            .each_run()
            .into_iter()
            .filter(|(from, to)| *to >= first && *from <= last)
            .map(|(from, to)| (from.max(first), to.min(last)))
            .collect();
        let (Some(&(head, _)), Some(&(_, tail))) = (runs.first(), runs.last()) else {
            return false;
        };
        if head > span.first {
            span.step = trace[head].step;
        }
        (span.first, span.last) = (head, tail);
        span.runs = if runs.len() > 1 { runs } else { Vec::new() };
        true
    });
    spans
}

#[cfg(test)]
mod tests;
