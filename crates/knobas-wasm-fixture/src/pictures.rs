//! The picture of each flow (spec #2857, #2866, interface 1.14.0): what a
//! transfer's *Diagram* tab draws, and its bytes, which the byte read
//! answers when the tab is opened.
//!
//! A flow has one picture, the same for every transfer that runs it, as an
//! integration server has one of each process model: a PNG of a few KiB,
//! black ink on nothing, with a box for each step. So it is drawn for white
//! paper, and its key, `model-<flow>`, names one picture wherever it is
//! asked.
//!
//! The marks are the steps the transfer took, each on its step's box with
//! the step's number, and as that box, its corners as round as the picture
//! draws them (#2902): passed, or the one it stands or stopped at in the tone
//! its trace ends in, its name and state in its tip. A loop's step is marked
//! once, with how many passes ran it. A mark opens *Trace* at the entry that
//! began its step last.
//!
//! `Restow`'s picture is drawn at less than half the size its boxes were
//! measured at, so they don't fit it: the tab draws the picture alone under
//! a note saying so, as an adapter does that can't place its marks.
//!
//! A flow has a second picture, upright (#2972): its steps one under the
//! other, 300 pixels wide, so it reads at its own size in the side column of
//! a transfer's *Overview*. The model's dialog and its inline copy there are
//! that one, keyed `model-<flow>-upright`; *Diagram* keeps the wide one.

use crate::lanes;
use knobas_adapter_sdk::{ByteSink, LooseAnswer, SourceError};
use serde_json::{Value, json};

/// The value of `tab` that opens a transfer's *Diagram* tab.
pub(crate) const TAB: &str = "diagram";

/// What a picture's key starts with, before its flow's name.
const KEY: &str = "model-";

/// A step's box, in pixels: every one is this wide and this high, and they
/// stand in a row, [`STRIDE`] apart from [`LEFT`] on.
const BOX: (u32, u32) = (148, 48);
const LEFT: u32 = 60;
const STRIDE: u32 = 188;
/// How round the pictures draw a box's corners, in pixels.
const RADIUS: u32 = 5;
/// An upright picture's boxes (#2972): one under the other, [`DOWN`] apart
/// from [`UPRIGHT_TOP`] on, [`UPRIGHT_LEFT`] from its left edge.
const UPRIGHT_LEFT: u32 = 76;
const UPRIGHT_TOP: u32 = 44;
const DOWN: u32 = 80;
/// What an upright picture's key ends with, after its flow's name.
const UPRIGHT: &str = "-upright";

/// One flow's picture: its bytes, its width and its height in pixels, and
/// the top edge of its steps' boxes.
struct Picture {
    flow: &'static str,
    bytes: &'static [u8],
    width: u32,
    height: u32,
    top: u32,
}

const PICTURES: [Picture; 5] = [
    Picture {
        flow: "Discharge",
        bytes: include_bytes!("pictures/discharge.png"),
        width: 832,
        height: 116,
        top: 34,
    },
    Picture {
        flow: "Load",
        bytes: include_bytes!("pictures/load.png"),
        width: 1020,
        height: 116,
        top: 34,
    },
    // Smaller than its boxes, which reach 584 across and 82 down.
    Picture {
        flow: "Restow",
        bytes: include_bytes!("pictures/restow.png"),
        width: 290,
        height: 52,
        top: 34,
    },
    Picture {
        flow: lanes::COUNT,
        bytes: include_bytes!("pictures/count.png"),
        width: 1020,
        height: 148,
        top: 66,
    },
    Picture {
        flow: lanes::TALLY,
        bytes: include_bytes!("pictures/tally.png"),
        width: 832,
        height: 148,
        top: 66,
    },
];

/// Each flow's upright picture (#2972), 300 pixels wide: its boxes from
/// [`UPRIGHT_TOP`] down. `top` is unused: its boxes stand in a column.
const UPRIGHTS: [Picture; 5] = [
    Picture {
        flow: "Discharge",
        bytes: include_bytes!("pictures/discharge-upright.png"),
        width: 300,
        height: 376,
        top: UPRIGHT_TOP,
    },
    Picture {
        flow: "Load",
        bytes: include_bytes!("pictures/load-upright.png"),
        width: 300,
        height: 456,
        top: UPRIGHT_TOP,
    },
    Picture {
        flow: "Restow",
        bytes: include_bytes!("pictures/restow-upright.png"),
        width: 300,
        height: 296,
        top: UPRIGHT_TOP,
    },
    Picture {
        flow: lanes::COUNT,
        bytes: include_bytes!("pictures/count-upright.png"),
        width: 300,
        height: 456,
        top: UPRIGHT_TOP,
    },
    Picture {
        flow: lanes::TALLY,
        bytes: include_bytes!("pictures/tally-upright.png"),
        width: 300,
        height: 376,
        top: UPRIGHT_TOP,
    },
];

/// Where the box of the step `nth` (from 0) stands in a wide picture whose
/// boxes' top edge is `top`.
fn across(top: u32) -> impl Fn(u32) -> (u32, u32) {
    move |nth| (LEFT + nth * STRIDE, top)
}

/// Where the box of the step `nth` (from 0) stands in an upright picture.
fn down(nth: u32) -> (u32, u32) {
    (UPRIGHT_LEFT, UPRIGHT_TOP + nth * DOWN)
}

/// The *Diagram* tab of a transfer of flow `flow` whose trace is `trace`:
/// its flow's picture with the steps it took marked, or, where the steps'
/// boxes don't fit the picture, a note and the picture alone. Nothing for a
/// flow with no picture.
pub(crate) fn diagram(flow: &str, trace: &[lanes::Entry]) -> Vec<Value> {
    let Some(picture) = PICTURES.iter().find(|picture| picture.flow == flow) else {
        return Vec::new();
    };
    let mut block = json!({
        "type": "picture", "width": picture.width, "height": picture.height,
        "file": {
            "key": format!("{KEY}{}", flow.to_lowercase()), "path": format!("{flow}/model"),
            "content_type": "image/png", "size": picture.bytes.len(), "unchanging": true,
        },
    });
    let marks = marks(across(picture.top), trace);
    let steps = lanes::Course::of(flow).map_or(0, |course| course.steps.len());
    if fits(picture, steps) {
        block["marks"] = json!(marks);
        return vec![block];
    }
    vec![
        json!({
            "type": "note", "tone": "info", "actions": [],
            "text": format!(
                "The yard draws {flow}'s picture smaller than it measures its steps, so no step is marked on it."
            ),
        }),
        block,
    ]
}

/// The words of the button that opens a transfer's picture as a dialog
/// (spec #2939, #2949).
const DIALOG: &str = "Model";

/// The picture of the transfer keyed `transfer`, of flow `flow`, whose trace
/// is `trace`, as a dialog (spec #2939, #2949), from the 1.16.0 build on:
/// what every tab of it sends. From the 1.17.0 build on the upright picture
/// (#2972), whose inline copy a transfer's *Overview* draws in its side
/// column; before, the same picture as *Diagram*'s under the same key, so
/// its bytes are read once. The marks of [`diagram`], in the order the transfer reached them, each labelled with
/// its step's number in the run as *Step by step*'s row says it (a loop's
/// three boxes the loop's one number, where *Diagram* says the flow's step),
/// opening that step (`step`, a loop's three marks the loop) on the tab
/// open, and saying in its detail its kind, when it began, and for a loop
/// how many passes ran it and the loop it called, a chip opening the loop on
/// *Variables*. Headed in words of its own beside the button's from the
/// 1.17.0 build on (#2976).
/// Where the boxes don't fit, no marks, as inline. `None` for a
/// flow with no picture and in an older build.
pub(crate) fn model(transfer: &str, flow: &str, trace: &[lanes::Entry]) -> Option<Value> {
    if !cfg!(since_1_16) {
        return None;
    }
    let upright = cfg!(since_1_17);
    let pictures = if upright { &UPRIGHTS } else { &PICTURES };
    let picture = pictures.iter().find(|picture| picture.flow == flow)?;
    let (key, path) = if upright {
        (
            format!("{KEY}{}{UPRIGHT}", flow.to_lowercase()),
            format!("{flow}/model{UPRIGHT}"),
        )
    } else {
        (
            format!("{KEY}{}", flow.to_lowercase()),
            format!("{flow}/model"),
        )
    };
    let mut block = json!({
        "type": "picture", "dialog": DIALOG, "width": picture.width, "height": picture.height,
        "file": {
            "key": key, "path": path,
            "content_type": "image/png", "size": picture.bytes.len(), "unchanging": true,
        },
    });
    if upright {
        block["heading"] = json!(format!("The {flow} flow, as the yard runs it"));
    }
    let steps = lanes::Course::of(flow).map_or(0, |course| course.steps.len());
    if !upright && !fits(picture, steps) {
        return Some(block);
    }
    let path = format!("transfer/{transfer}");
    let place: Box<dyn Fn(u32) -> (u32, u32)> = if upright {
        Box::new(down)
    } else {
        Box::new(across(picture.top))
    };
    let marks: Vec<Value> = marks(place, trace)
        .into_iter()
        .map(|mut mark| {
            let at: usize = mark["state"]["entry"][0]
                .as_str()
                .and_then(|at| at.parse().ok())
                .unwrap_or(0);
            let Some(crate::variables::Opened {
                number,
                first,
                looped,
            }) = crate::variables::opened(flow, trace, at)
            else {
                return mark;
            };
            let entry = &trace[at];
            let fact = |label: &str, value: String| json!({ "label": label, "value": value, "tone": null });
            let mut facts = vec![
                fact("Kind", crate::variables::kind_of(entry.step_name).to_owned()),
                fact("Began", into_the_run(trace[first].at_ms - trace[0].at_ms)),
            ];
            let step = first.to_string();
            // The step's number in the run, as its row says it (spec #2939,
            // *A column*): a loop's boxes each carry the loop's.
            mark["label"] = json!(number.to_string());
            mark["state"] = json!({ crate::variables::PICK: [step] });
            mark["detail"] = match looped {
                Some((label, passes)) => {
                    facts.push(fact("Passes", passes.to_string()));
                    let state = json!({ "tab": [crate::variables::TAB], crate::variables::PICK: [step] });
                    let chip = json!({
                        "context": flow, "name": label, "count": passes, "path": path, "state": state,
                    });
                    json!({ "facts": facts, "called": [chip] })
                }
                None => json!({ "facts": facts }),
            };
            mark
        })
        .collect();
    block["marks"] = json!(marks);
    Some(block)
}

/// `ms` after a run's first entry, in words: `12.4 s into the run`.
fn into_the_run(ms: i64) -> String {
    let tenths = ms.max(0) / 100;
    format!("{}.{} s into the run", tenths / 10, tenths % 10)
}

/// Whether the boxes of all `steps` steps lie within `picture`.
fn fits(picture: &Picture, steps: usize) -> bool {
    let last = u32::try_from(steps.saturating_sub(1)).unwrap_or(u32::MAX);
    LEFT + last * STRIDE + BOX.0 <= picture.width && picture.top + BOX.1 <= picture.height
}

/// A mark for each step `trace` reached, in the order it reached each last,
/// so the one it stands at is drawn over the others.
fn marks(box_at: impl Fn(u32) -> (u32, u32), trace: &[lanes::Entry]) -> Vec<Value> {
    let headings: Vec<(usize, &lanes::Entry)> = trace
        .iter()
        .enumerate()
        .filter(|(_, entry)| entry.heading)
        .collect();
    let last = headings.last().map(|(at, _)| *at);
    let ends = lanes::ends(trace);
    headings
        .iter()
        .enumerate()
        .filter(|(n, (_, entry))| !headings[n + 1..].iter().any(|(_, e)| e.step == entry.step))
        .map(|(_, (at, entry))| {
            // As the steps bar's: where it stands, then how it ended there.
            let place = format!("{}, {}", entry.step_name, entry.text.to_lowercase());
            let (tone, tip) = match ends {
                _ if Some(*at) != last => ("ok", place),
                Some(end) => (end.tone, format!("{place}. {}", end.text)),
                None => ("info", format!("{place}. Running")),
            };
            let (x, y) = box_at(u32::try_from(entry.step - 1).unwrap_or(0));
            let mut mark = json!({
                "x": x, "y": y, "width": BOX.0, "height": BOX.1,
                "shape": "box", "radius": RADIUS,
                "label": entry.step.to_string(), "tone": tone, "tip": tip,
                "state": { "tab": [crate::family::pages::TRACE_TAB], "entry": [at.to_string()] },
            });
            let passes: std::collections::BTreeSet<usize> = headings
                .iter()
                .filter(|(_, e)| e.step == entry.step)
                .filter_map(|(_, e)| e.pass)
                .collect();
            if passes.len() > 1 {
                mark["count"] = json!(passes.len());
            }
            mark
        })
        .collect()
}

/// The byte read of a picture (#2866): the bytes of the picture keyed `key`,
/// written into `sink`. `None` for a key that is no picture's, a message's.
pub(crate) fn loose_bytes(
    key: &str,
    sink: &mut ByteSink,
) -> Result<Option<LooseAnswer>, SourceError> {
    let Some(flow) = key.strip_prefix(KEY) else {
        return Ok(None);
    };
    let (flow, pictures) = match flow.strip_suffix(UPRIGHT) {
        Some(flow) => (flow, &UPRIGHTS),
        None => (flow, &PICTURES),
    };
    let picture = pictures
        .iter()
        .find(|picture| picture.flow.to_lowercase() == flow)
        .ok_or_else(|| SourceError::protocol(format!("no flow has the picture {key:?}")))?;
    sink.write(picture.bytes)?;
    Ok(Some(LooseAnswer::Read))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every flow has a picture, a PNG as wide and as high as its block says,
    /// and only `Restow`'s is too small for its steps' boxes.
    #[test]
    fn every_flow_has_a_picture_of_the_size_it_says() {
        for (flow, steps) in lanes::FLOWS {
            let picture = PICTURES
                .iter()
                .find(|picture| picture.flow == flow)
                .unwrap_or_else(|| panic!("{flow} has no picture"));
            assert_eq!(&picture.bytes[..8], b"\x89PNG\r\n\x1a\n", "{flow}");
            let at = |n: usize| u32::from_be_bytes(picture.bytes[n..n + 4].try_into().unwrap());
            assert_eq!(
                (at(16), at(20)),
                (picture.width, picture.height),
                "{flow}'s header"
            );
            assert_eq!(fits(picture, steps.len()), flow != "Restow", "{flow}");
        }
    }

    /// Every flow has an upright picture (#2972), a PNG as wide and as high
    /// as its block says, that holds every step's box.
    #[test]
    fn every_flow_has_an_upright_picture_its_boxes_fit() {
        for (flow, steps) in lanes::FLOWS {
            let picture = UPRIGHTS
                .iter()
                .find(|picture| picture.flow == flow)
                .unwrap_or_else(|| panic!("{flow} has no upright picture"));
            assert_eq!(&picture.bytes[..8], b"\x89PNG\r\n\x1a\n", "{flow}");
            let at = |n: usize| u32::from_be_bytes(picture.bytes[n..n + 4].try_into().unwrap());
            assert_eq!(
                (at(16), at(20)),
                (picture.width, picture.height),
                "{flow}'s header"
            );
            let last = u32::try_from(steps.len() - 1).unwrap();
            let (x, y) = down(last);
            assert!(
                x + BOX.0 <= picture.width && y + BOX.1 <= picture.height,
                "{flow}"
            );
        }
    }
}
