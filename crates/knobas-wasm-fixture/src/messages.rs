//! A transfer's messages (spec #2838, #2842, interface 1.13.0): the loose
//! files its *Messages* tab lists, and their bytes, which the byte read
//! answers on a press.
//!
//! Every transfer carries the same five invented messages, written in this
//! order by the first steps of its flow, as the mockup's process did:
//!
//! - `statusIn.json.gz`: 213 bytes of gzip with JSON inside.
//! - `ordersOut.edi`: a one-line EDIFACT interchange in ISO 8859-1, its
//!   buyer `Müller GmbH`.
//! - `invoiceOut`: XML with a PDF in base64 inside. Its path has no ending
//!   and its text no XML declaration, so the viewer opens it in the XML view
//!   by its content type and by nothing else.
//! - `desadvOut.idoc`: a one-line IDoc.
//! - `statusIn.json.gz` again (#2848): the gzip variable written a second
//!   time, its JSON's `status` changed, following the first, so the viewer
//!   offers *Compare with before* on it and compares two JSON bodies.
//!
//! A message once written never changes, so each is marked as never
//! changing: one written again is a new message.
//! Its key is the transfer's key and its place (`reefer-0042-m1`), so a key
//! names one transfer's message wherever it is asked. The view carries none
//! of the bytes: only the byte read hands them over.
//!
//! Three ways open a message in one press (#2847): a chip on the trace entry
//! that heads the step that wrote it, the links of a stopped transfer's
//! *Problem* block (the message its step read and the answer it got), and
//! *Overview*'s short list, which names the first [`SHORT`] and says how
//! many there are (#2869). Each opens the *Messages* tab with it picked. A
//! transfer's row of the yard links its *Messages* tab ([`row_link`], #2869).

use knobas_adapter_sdk::spi::page::PageAddress;
use knobas_adapter_sdk::spi::view::LooseAt;
use knobas_adapter_sdk::{ByteSink, LooseAnswer, SourceError};
use serde_json::{Value, json};

/// The view-state key of the *Messages* tab's pick: the picked message's key.
pub(crate) const PICK: &str = "message";

/// The value of `tab` that opens a transfer's *Messages* tab.
pub(crate) const TAB: &str = "messages";

/// One message: its name after the flow's, its content type, its bytes, and
/// the place (from 1) of the message it follows, where it is one written
/// again.
struct Message {
    name: &'static str,
    content_type: &'static str,
    bytes: &'static [u8],
    follows: Option<usize>,
}

const MESSAGES: [Message; 5] = [
    Message {
        name: "statusIn.json.gz",
        content_type: "application/gzip",
        bytes: include_bytes!("messages/status.json.gz"),
        follows: None,
    },
    Message {
        name: "ordersOut.edi",
        content_type: "application/edifact",
        bytes: include_bytes!("messages/orders.edi"),
        follows: None,
    },
    Message {
        name: "invoiceOut",
        content_type: "application/xml",
        bytes: include_bytes!("messages/invoice.xml"),
        follows: None,
    },
    Message {
        name: "desadvOut.idoc",
        content_type: "text/plain",
        bytes: include_bytes!("messages/desadv.idoc"),
        follows: None,
    },
    Message {
        name: "statusIn.json.gz",
        content_type: "application/gzip",
        bytes: include_bytes!("messages/status-again.json.gz"),
        follows: Some(1),
    },
];

/// The key of transfer `transfer`'s message at `place` (from 1).
fn key(transfer: &str, place: usize) -> String {
    format!("{transfer}-m{place}")
}

/// The *Messages* tab of transfer `transfer` of flow `flow`, whose steps are
/// `steps`: a file list of its messages in the order written, each with the
/// step that wrote it under its name, picked by [`PICK`].
pub(crate) fn file_list(transfer: &str, flow: &str, steps: &[&str]) -> Value {
    let files: Vec<Value> = MESSAGES
        .iter()
        .enumerate()
        .map(|(at, message)| {
            let step = steps
                .get(at % steps.len().max(1))
                .copied()
                .unwrap_or("Start");
            let mut file = json!({
                "key": key(transfer, at + 1),
                "path": format!("{flow}/{}", message.name),
                "content_type": message.content_type,
                "size": message.bytes.len(),
                "unchanging": true,
            });
            if let Some(place) = message.follows {
                file["follows"] = json!(key(transfer, place));
            }
            json!({ "file": file, "line": format!("Written by {step}") })
        })
        .collect();
    json!({ "type": "file_list", "pick": PICK, "files": files })
}

/// The view state that opens transfer `transfer`'s message at `place` (from
/// 1) on its *Messages* tab, and the address's path.
fn opening(transfer: &str, place: usize) -> (String, Value) {
    let path = format!("{}{transfer}", crate::family::pages::TRANSFER);
    (
        path,
        json!({ "message": [key(transfer, place)], "tab": [TAB] }),
    )
}

/// The place (from 1) of the step of a flow of `steps` steps that wrote the
/// message at `place`: the steps write them in turn, as [`file_list`] says.
fn written_by(place: usize, steps: usize) -> usize {
    (place - 1) % steps.max(1) + 1
}

/// The chips of a trace entry of transfer `transfer` that heads step `step`
/// (from 1) of a flow of `steps` steps (#2847): one for each message that
/// step wrote, named as the message, opening the *Messages* tab with it
/// picked. None for a step that wrote none.
pub(crate) fn chips(transfer: &str, step: usize, steps: usize) -> Vec<Value> {
    (1..=MESSAGES.len())
        .filter(|place| written_by(*place, steps) == step)
        .map(|place| {
            let (path, state) = opening(transfer, place);
            json!({ "label": MESSAGES[place - 1].name, "path": path, "state": state })
        })
        .collect()
}

/// The links of transfer `transfer`'s *Problem* block where it stopped at
/// step `step` (from 1) (#2847): the message the step read, the one the step
/// before it wrote, and the answer it got, the one it wrote itself. A first
/// step read none, and a step past the last message got none.
pub(crate) fn links(transfer: &str, step: usize) -> Vec<Value> {
    let link = |label: &str, place: usize| {
        let message = MESSAGES.get(place.checked_sub(1)?)?;
        let (path, state) = opening(transfer, place);
        Some(json!({ "label": format!("{label}: {}", message.name), "path": path, "state": state }))
    };
    [
        link("Message read", step.saturating_sub(1)),
        link("Answer", step),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// The most messages *Overview*'s short list names (#2869): the rest are
/// the *Messages* tab's.
pub(crate) const SHORT: usize = 4;

/// The link on transfer `transfer`'s row of the yard (story 57, #2869): its
/// *Messages* tab, one press from the list.
pub(crate) fn row_link(transfer: &str) -> Value {
    let path = format!("{}{transfer}", crate::family::pages::TRANSFER);
    json!({ "label": "Messages", "path": path, "state": { "tab": [TAB] } })
}

/// *Overview*'s short list of transfer `transfer`'s messages (#2847): the
/// *Messages* tab's list drawn short, without the viewer, each row opening
/// that tab with its message picked. Cut at the first [`SHORT`], saying how
/// many there are (#2869), so the fixture's view uses a file list's `total`.
pub(crate) fn short_list(transfer: &str, flow: &str, steps: &[&str]) -> Value {
    let mut list = file_list(transfer, flow, steps);
    list["opens"] = json!({ "tab": [TAB] });
    if let Some(files) = list["files"].as_array_mut()
        && files.len() > SHORT
    {
        let total = files.len();
        files.truncate(SHORT);
        list["total"] = json!(total);
    }
    list
}

/// The byte read of a message (#2842): the bytes of the message keyed `key`
/// of the transfer whose address `at` is, written into `sink`. An `at` that
/// is no transfer's address on the fixture's page, an item's detail among
/// them, names no loose file, and a key that is no message of that transfer
/// is no message: each a protocol error. `None` would say the fixture reads
/// no loose files at all.
pub(crate) fn loose_bytes(
    at: &LooseAt,
    key: &str,
    sink: &mut ByteSink,
) -> Result<Option<LooseAnswer>, SourceError> {
    let transfer = match at {
        LooseAt::Page(PageAddress { page, path, .. }) if page == crate::ROLE => {
            path.strip_prefix(crate::family::pages::TRANSFER)
        }
        _ => None,
    }
    .ok_or_else(|| SourceError::protocol(format!("no view of {at:?} names a loose file")))?;
    let message = (1..=MESSAGES.len())
        .find(|place| key == self::key(transfer, *place))
        .map(|place| &MESSAGES[place - 1])
        .ok_or_else(|| {
            SourceError::protocol(format!("transfer {transfer} wrote no message {key:?}"))
        })?;
    if message.bytes.len() as u64 > sink.cap() {
        return Ok(Some(LooseAnswer::TooLarge {
            size: Some(message.bytes.len() as u64),
        }));
    }
    sink.write(message.bytes)?;
    Ok(Some(LooseAnswer::Read))
}
