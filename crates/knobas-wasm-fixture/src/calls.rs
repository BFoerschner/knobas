//! What started a transfer and what it started (#2982, from the 1.17.0
//! build on): the yard's call tree, which a transfer's *Overview* draws as a
//! call tree block and a branch read opens a row of.
//!
//! Invented, as the yard is, and a function of the clock alone:
//!
//! * **A rail transfer** is a top: nothing started it. It starts the two
//!   feeder transfers that start in its first 90 s: `rail-<r>` starts
//!   `feeder-<2r>` and `feeder-<2r+1>`.
//! * **A feeder transfer** starts the reefer transfers that start in its
//!   first 45 s, two or three.
//! * **A reefer transfer**, three levels down, weighs [`BOXES`] boxes, the
//!   same thing started [`BOXES`] times: one row, `Weigh box ×130`, whose
//!   children are the boxes, each a row of its own that leads nowhere.
//!
//! A transfer started later than the clock has not started yet, and is no
//! one's child. One the yard's log no longer reaches is said on a line of
//! its own: what started it is no longer in the yard.

use serde_json::{Value, json};

use crate::lanes;

/// How many boxes a reefer transfer weighs.
pub const BOXES: u32 = 130;

/// What a reefer's group of boxes is keyed by after its own key.
const GROUP: &str = "/boxes";

/// What a box is keyed by after its reefer's key, before its number.
const BOX: &str = "/box-";

/// The line said where what started a transfer is no longer in the yard.
pub const GONE: &str = "What started it is no longer in the yard";

/// A transfer's lane and number, read from its key (`feeder-12`).
fn of(key: &str) -> Option<(&'static str, i64)> {
    let (lane, number) = key.rsplit_once('-')?;
    let lane = lanes::LANES.iter().find(|l| l.0 == lane)?.0;
    Some((lane, number.parse().ok()?))
}

/// What started the transfer keyed `key`, by key: `None` for a top, a rail
/// transfer.
pub fn parent(key: &str) -> Option<String> {
    match of(key)? {
        ("feeder", f) => Some(format!("rail-{}", f.div_euclid(2))),
        ("reefer", e) => Some(format!("feeder-{}", (20 * e).div_euclid(45))),
        _ => None,
    }
}

/// The transfers the one keyed `key` started, by key, in the order they
/// started, whether they have started by now or not.
fn started(key: &str) -> Vec<String> {
    match of(key) {
        Some(("rail", r)) => (2 * r..=2 * r + 1).map(|f| format!("feeder-{f}")).collect(),
        Some(("feeder", f)) => {
            // Reefer `e` starts at 20e, inside [45f, 45f + 45).
            let first = (45 * f + 19).div_euclid(20);
            let last = (45 * f + 44).div_euclid(20);
            (first..=last).map(|e| format!("reefer-{e}")).collect()
        }
        _ => Vec::new(),
    }
}

/// The rows of what the transfer keyed `key` started at `now`, each with
/// its own children unsent: a reefer's group of boxes, the transfers that
/// have started of a rail's or a feeder's, none for a key of none.
fn children(key: &str, now: i64) -> Vec<Value> {
    if of(key).is_some_and(|(lane, _)| lane == "reefer") {
        let Some(t) = lanes::logged(key, now) else {
            return Vec::new();
        };
        return vec![unsent(group(&t), Some(BOXES))];
    }
    started(key)
        .iter()
        .filter_map(|child| lanes::logged(child, now))
        .map(|t| {
            let n = count(&t.key, now);
            if n == 0 {
                row(&t, now)
            } else {
                unsent(row(&t, now), Some(n))
            }
        })
        .collect()
}

/// How many children the transfer keyed `key` has at `now`.
fn count(key: &str, now: i64) -> u32 {
    u32::try_from(children(key, now).len()).unwrap_or(u32::MAX)
}

/// `row` with its children not sent, `count` of them where known.
fn unsent(mut row: Value, count: Option<u32>) -> Value {
    row["unsent"] = count.map_or_else(|| json!({}), |count| json!({ "count": count }));
    row
}

/// Every strict descendant transfer of `key` currently in the yard at `now`.
#[cfg(since_1_19)]
fn descendants(key: &str, now: i64) -> Vec<lanes::Held> {
    let mut out = Vec::new();
    for child in started(key) {
        if let Some(held) = lanes::logged(&child, now) {
            out.push(held);
            out.extend(descendants(&child, now));
        }
    }
    out
}

/// The loudest state among all strict descendant transfers of `key` at `now`
/// (#3039, #3041, 1.19.0): `failed` (`err`) over `waiting` (`warn`), `None`
/// where nothing under it needs saying.
#[cfg(since_1_19)]
pub(crate) fn below_state(key: &str, now: i64) -> Option<Value> {
    let all = descendants(key, now);
    let failed = all.iter().filter(|t| t.state == "failed").count();
    if failed > 0 {
        return Some(json!({ "word": format!("{failed} failed under it"), "tone": "err" }));
    }
    let waiting = all.iter().filter(|t| t.state == "waiting").count();
    if waiting > 0 {
        return Some(json!({ "word": format!("{waiting} waiting under it"), "tone": "warn" }));
    }
    None
}

/// The row of transfer `t` at `now`: its lane and flow as the chip, leading
/// to its address; its state; when it started and how long it took, to the
/// millisecond from the 1.21.0 build on (#3014). From 1.19.0 (#3039),
/// `below` says the loudest state among its descendants.
fn row(t: &lanes::Held, now: i64) -> Value {
    let took = t.finished.unwrap_or(now) - t.started;
    let mut length = if cfg!(since_1_21) {
        json!({ "type": "length", "ms": took.max(0) * 1_000 })
    } else {
        json!({ "type": "duration", "seconds": took.max(0) })
    };
    if t.finished.is_none() {
        length["since"] = json!(lanes::spelled(t.started));
    }
    #[allow(unused_mut)]
    let mut value = json!({
        "key": t.key,
        "chip": {
            "context": t.lane,
            "name": t.flow,
            "path": format!("{}{}", crate::family::pages::TRANSFER, t.key),
        },
        "state": { "word": t.state, "tone": tone(t.state) },
        "quiet": [{ "type": "instant", "at": lanes::spelled(t.started) }, length],
    });
    #[cfg(since_1_19)]
    if let Some(below) = below_state(&t.key, now) {
        value["below"] = below;
    }
    value
}

/// The row of reefer `t`'s boxes: one, counted, leading nowhere.
fn group(t: &lanes::Held) -> Value {
    json!({
        "key": format!("{}{GROUP}", t.key),
        "chip": { "context": t.lane, "name": "Weigh box", "count": BOXES },
    })
}

/// The boxes of the reefer keyed `reefer`, each a row that leads nowhere,
/// weighed in turn over its first 40 s: those weighed by `now` are done.
fn boxes(reefer: &str, now: i64) -> Option<Vec<Value>> {
    let t = lanes::logged(reefer, now)?;
    Some(
        (1..=BOXES)
            .map(|n| {
                let at = t.started + i64::from(n) * 40 / i64::from(BOXES);
                let (word, tone) = if at <= now {
                    ("done", "ok")
                } else {
                    ("waiting", "muted")
                };
                let mut quiet = vec![json!({ "type": "mono", "text": format!("box {n}") })];
                // How long its weighing took, under a second for the first
                // ones (#3014).
                if cfg!(since_1_21) && at <= now {
                    quiet.push(json!({ "type": "length", "ms": 412 + 43 * n }));
                }
                json!({
                    "key": format!("{reefer}{BOX}{n}"),
                    "chip": { "context": t.lane, "name": "Weigh box" },
                    "state": { "word": word, "tone": tone },
                    "quiet": quiet,
                })
            })
            .collect(),
    )
}

/// The tone of a transfer's state, as its chip's.
fn tone(state: &str) -> &'static str {
    match state {
        "running" => "info",
        "waiting" => "warn",
        "failed" => "err",
        "done" => "ok",
        _ => "muted",
    }
}

/// The call tree of transfer `t` at `now`, as a call tree block: the way
/// from its top down to it, each transfer on the way with what it started
/// sent and the rest unsent; `t` marked `here`, with what it started sent
/// and their children unsent. Where what started one on the way is no longer
/// in the yard's log, a line says so above the rest.
pub fn tree(t: &lanes::Held, now: i64) -> Value {
    // The way up, `t` first.
    let mut way = vec![t.key.clone()];
    let mut lost = false;
    while let Some(up) = parent(way.last().map_or("", String::as_str)) {
        if lanes::logged(&up, now).is_none() {
            lost = true;
            break;
        }
        way.push(up);
    }
    // Down again: `t`'s row, then each above it holding the one below.
    let mut below = row(t, now);
    below["here"] = json!(true);
    let rows = children(&t.key, now);
    if !rows.is_empty() {
        below["rows"] = json!(rows);
    }
    for up in way.iter().skip(1) {
        let Some(above) = lanes::logged(up, now) else {
            break;
        };
        let rows: Vec<Value> = children(up, now)
            .into_iter()
            .map(|child| {
                if child["key"] == below["key"] {
                    below.clone()
                } else {
                    child
                }
            })
            .collect();
        below = row(&above, now);
        below["rows"] = json!(rows);
    }
    let mut tops = Vec::new();
    if lost {
        tops.push(json!({ "key": format!("{}/lost", t.key), "line": GONE }));
    }
    tops.push(below);
    json!({ "type": "call_tree", "rows": tops })
}

/// The children of row `key` at `now` (`Source::page_branch`): a
/// transfer's, each with its own unsent, or a reefer's boxes. `None` for a
/// key of no row.
pub fn branch(key: &str, now: i64) -> Option<Vec<Value>> {
    if let Some(reefer) = key.strip_suffix(GROUP) {
        return boxes(reefer, now);
    }
    lanes::logged(key, now)?;
    Some(children(key, now))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_feeder_is_started_by_the_rail_transfer_it_starts_beside() {
        assert_eq!(parent("feeder-7").as_deref(), Some("rail-3"));
        assert_eq!(parent("reefer-10").as_deref(), Some("feeder-4"));
        assert_eq!(parent("rail-3"), None);
        assert!(started("rail-3").contains(&"feeder-7".to_owned()));
        assert!(started("feeder-4").contains(&"reefer-10".to_owned()));
        // Every reefer is started by exactly one feeder.
        for e in 0..200 {
            let key = format!("reefer-{e}");
            let up = parent(&key).unwrap();
            assert!(started(&up).contains(&key), "{key} under {up}");
        }
    }
}
