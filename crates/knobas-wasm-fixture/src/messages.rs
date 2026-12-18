//! A transfer's messages (spec #2838, #2842, interface 1.13.0): the loose
//! files its *Messages* tab lists, and their bytes, which the byte read
//! answers on a press.
//!
//! Every transfer carries the same five invented messages, written in this
//! order by the first steps of its flow, as the mockup's process did. A
//! message's path is the flow and the variable and has no ending (#2891), so
//! one variable has one path in every transfer and on every read:
//!
//! - `statusIn`: 213 bytes of gzip with JSON inside.
//! - `ordersOut`: a one-line EDIFACT interchange in ISO 8859-1, its
//!   buyer `Müller GmbH`.
//! - `invoiceOut`: XML with a PDF in base64 inside, its text with no XML
//!   declaration. The yard learns its content type and its size from the
//!   first read of its bytes, as a real server tells them, so the list names
//!   neither until then ([`learned`], #2891).
//! - `desadvOut`: a one-line IDoc.
//! - `statusIn` again (#2848): the gzip variable written a second
//!   time, its JSON's `status` changed, at the same path, following the
//!   first, so the viewer offers *Compare with before* on it and compares two
//!   JSON bodies.
//!
//! A message once written never changes, so each is marked as never
//! changing: one written again is a new message. But for the IDoc (#2844),
//! which the yard marks as one that may change, so knobas reads it again on
//! each press.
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
//!
//! A **failed** transfer wrote three more (#2843), one for each other
//! outcome of the byte read:
//!
//! - `manifestOut` (`<transfer>-big`): [`BIG`] bytes, past the yard's
//!   own limit, [`LIMIT`], so the read answers *too large* with its size.
//! - `statusOut` (`<transfer>-kept`): the yard no longer has it, but
//!   kept it as an item of the kind [`MESSAGE`] (`message-<transfer>`),
//!   whose payload holds its bytes in hex and when it was kept, the
//!   transfer's end. Every sync that hands a failed transfer hands that
//!   item too ([`kept_items`]). Handed the payload, the read answers the
//!   bytes as kept; handed none, as no longer there.
//! - `ackIn` (`<transfer>-gone`): no longer there and never kept.
//!
//! The byte read does not look up whether the transfer it is asked about
//! failed: a key of these shapes is answered for any transfer.
//!
//! **Written again by a recovery** (spec #2879, #2883): *Recover with
//! changes…* hands a message back as bytes ([`rewrite`]). Where they differ
//! from the version read, the kept memory keeps them as a new version,
//! `<key>-r<n>`, which the variable holds from then on ([`current_file`]),
//! and *Messages* lists after the flow's, following the version before it,
//! so it reads as written again with *Compare with before*.
//!
//! **The keys budget's long invoice** (#2886): where the config says
//! `"form_message_lines"`, a waiting transfer's recovery form names a long
//! invoice of that many lines of goods ([`form_file`]), at the invoice's key
//! with the count after it, which the byte read makes again from the key
//! alone. *Messages* lists the invoice as written.

use crate::family::pages::Shown;
use crate::lanes::{Course, Spot};
use knobas_adapter_sdk::spi::page::PageAddress;
use knobas_adapter_sdk::spi::view::LooseAt;
use knobas_adapter_sdk::spi::{EntityRef, KindInfo};
use knobas_adapter_sdk::{ByteSink, LooseAnswer, SourceError, SyncItem, memory};
use serde_json::{Value, json};

/// The kind a kept message is an item of (#2843).
pub(crate) const MESSAGE: &str = "message";

/// The most a message the yard hands over may hold: 1 MiB.
pub(crate) const LIMIT: u64 = 1024 * 1024;

/// The size of the message past [`LIMIT`]: 3 MiB.
pub(crate) const BIG: u64 = 3 * 1024 * 1024;

/// What the kept memory counts the byte reads under, where the config says
/// `"kept_script": true` (#2844): a test reads it back with `kept:get`.
pub(crate) const ASKS: &str = "loose-asks";

/// The view-state key of the *Messages* tab's pick: the picked message's key.
pub(crate) const PICK: &str = "message";

/// The value of `tab` that opens a transfer's *Messages* tab.
pub(crate) const TAB: &str = "messages";

/// One message: its name after the flow's, its content type, its bytes,
/// whether the yard marks it as never changing, the place (from 1) of
/// the message it follows, where it is one written again, and whether its
/// content type and size are known only once its bytes were read.
struct Message {
    name: &'static str,
    content_type: &'static str,
    bytes: &'static [u8],
    unchanging: bool,
    follows: Option<usize>,
    late: bool,
}

const MESSAGES: [Message; 5] = [
    Message {
        name: "statusIn",
        content_type: "application/gzip",
        bytes: include_bytes!("messages/status.json.gz"),
        unchanging: true,
        follows: None,
        late: false,
    },
    Message {
        name: "ordersOut",
        content_type: "application/edifact",
        bytes: include_bytes!("messages/orders.edi"),
        unchanging: true,
        follows: None,
        late: false,
    },
    Message {
        name: "invoiceOut",
        content_type: "application/xml",
        bytes: include_bytes!("messages/invoice.xml"),
        unchanging: true,
        follows: None,
        late: true,
    },
    Message {
        name: "desadvOut",
        content_type: "text/plain",
        bytes: include_bytes!("messages/desadv.idoc"),
        unchanging: false,
        follows: None,
        late: false,
    },
    Message {
        name: "statusIn",
        content_type: "application/gzip",
        bytes: include_bytes!("messages/status-again.json.gz"),
        unchanging: true,
        follows: Some(1),
        late: false,
    },
];

/// The key of transfer `transfer`'s message at `place` (from 1).
fn key(transfer: &str, place: usize) -> String {
    format!("{transfer}-m{place}")
}

/// What the kept memory holds a message written again by a recovery under
/// (spec #2879, #2883): `rewritten:<key>` the count, and
/// `rewritten:<key>-r<n>` the bytes of the `n`th, from 1.
const REWRITTEN: &str = "rewritten:";

/// How many times a recovery wrote transfer `transfer`'s message at `place`
/// again (#2883).
fn rewrites(transfer: &str, place: usize) -> usize {
    memory::get_text(&format!("{REWRITTEN}{}", key(transfer, place)))
        .and_then(|count| count.parse().ok())
        .unwrap_or(0)
}

/// The key of the `n`th version a recovery wrote of transfer `transfer`'s
/// message at `place` (#2883); the 0th is the message as the flow wrote it.
fn version_key(transfer: &str, place: usize, n: usize) -> String {
    match n {
        0 => key(transfer, place),
        n => format!("{}-r{n}", key(transfer, place)),
    }
}

/// The bytes of the `n`th version of transfer `transfer`'s message at
/// `place` (#2883).
fn version_bytes(transfer: &str, place: usize, n: usize) -> Option<Vec<u8>> {
    match n {
        0 => Some(MESSAGES[place - 1].bytes.to_vec()),
        n => memory::get(&format!("{REWRITTEN}{}", version_key(transfer, place, n))),
    }
}

/// The loose file the variable of transfer `transfer` of flow `flow` holds
/// now for its message at `place` (#2883): the last version a recovery
/// wrote, which follows the one before it, else the message as written.
pub(crate) fn current_file(transfer: &str, flow: &str, place: usize) -> Value {
    let n = rewrites(transfer, place);
    if n == 0 {
        return file(transfer, flow, place);
    }
    rewritten_file(transfer, flow, place, n)
}

/// The loose file of the `n`th version (from 1) a recovery wrote of
/// transfer `transfer`'s message at `place` (#2883): at the same path,
/// following the version before it, so *Messages* lists it as written again
/// and offers *Compare with before*.
fn rewritten_file(transfer: &str, flow: &str, place: usize, n: usize) -> Value {
    let message = &MESSAGES[place - 1];
    let size = version_bytes(transfer, place, n).map_or(0, |bytes| bytes.len());
    json!({
        "key": version_key(transfer, place, n),
        "path": format!("{flow}/{}", message.name),
        "content_type": message.content_type,
        "size": size,
        "unchanging": true,
        "follows": version_key(transfer, place, n - 1),
    })
}

/// The place of the invoice, the XML message with a PDF inside.
const INVOICE: usize = 3;

/// What a long invoice's key holds after the invoice's own (#2886): its
/// count of lines, so the byte read makes it again from the key alone.
const LONG: &str = "-lines";

/// The goods a long invoice's lines name, in turn, as the dev fake's.
const GOODS: [&str; 5] = [
    "Lashing rod, galvanised",
    "Twistlock, semi-automatic",
    "Turnbuckle, 70 t",
    "Reefer plug cover",
    "Corner casting guard",
];

/// The long invoice of `lines` lines of goods (#2886), which a waiting
/// transfer's recovery form names where the config's
/// `"form_message_lines"` asks: the keys budget types into it. Its key is
/// the invoice's with the count after [`LONG`], its path the invoice's, and
/// it never changes. *Messages* lists the invoice as written, so its own
/// keys meet no long one.
#[cfg_attr(not(since_1_16), allow(dead_code))]
fn long_file(transfer: &str, flow: &str, lines: usize) -> Value {
    let message = &MESSAGES[INVOICE - 1];
    json!({
        "key": format!("{}{LONG}{lines}", key(transfer, INVOICE)),
        "path": format!("{flow}/{}", message.name),
        "content_type": message.content_type,
        "size": long_invoice(lines).len(),
        "unchanging": true,
    })
}

/// The loose file a waiting transfer's recovery form names for its message
/// at `place` (#2883, #2886): the long invoice of `lines` lines where the
/// config asks for one and no recovery wrote the invoice again, else the
/// version the variable holds now ([`current_file`]).
#[cfg_attr(not(since_1_16), allow(dead_code))]
pub(crate) fn form_file(transfer: &str, flow: &str, place: usize, lines: usize) -> Value {
    if lines > 0 && place == INVOICE && rewrites(transfer, place) == 0 {
        return long_file(transfer, flow, lines);
    }
    current_file(transfer, flow, place)
}

/// The lines of the long invoice keyed `key` of transfer `transfer`, `None`
/// for any other key.
fn long_lines(transfer: &str, key: &str) -> Option<usize> {
    key.strip_prefix(&self::key(transfer, INVOICE))?
        .strip_prefix(LONG)?
        .parse()
        .ok()
}

/// The invoice with `lines` lines of goods after its attachment, before its
/// end tag: the dev fake's long invoice (`?fake-page-message=<n>`), byte for
/// byte.
pub(crate) fn long_invoice(lines: usize) -> Vec<u8> {
    let xml = String::from_utf8_lossy(MESSAGES[INVOICE - 1].bytes);
    let end = xml.rfind("</invoice>").unwrap_or(xml.len());
    let mut out = String::with_capacity(xml.len() + lines * 100);
    out.push_str(&xml[..end]);
    out.push_str("  <lines>\n");
    for no in 1..=lines {
        out.push_str(&format!(
            "    <line no=\"{no}\" sku=\"SKU-{no:05}\" qty=\"{}\" unit=\"EA\" price=\"{}.00\">{}</line>\n",
            no % 9 + 1,
            (no * 37) % 900 + 10,
            GOODS[(no - 1) % GOODS.len()],
        ));
    }
    out.push_str("  </lines>\n");
    out.push_str(&xml[end..]);
    out.into_bytes()
}

/// A recovery's message (#2883): the variable `name` of transfer `transfer`
/// handed back as `read`, the key the form was read with, and `edited`, its
/// bytes. Refused, with the fixture's reason, where the variable holds
/// another message now; written again, as a new version the variable then
/// holds, where the bytes differ from the version read; left as it is
/// where they don't, or where `edited` is `None`.
///
/// # Errors
///
/// The reason it is refused, in the fixture's words; or the kept memory's
/// refusal.
pub(crate) fn rewrite(
    transfer: &str,
    name: &str,
    read: &str,
    edited: Option<&[u8]>,
) -> Result<(), String> {
    let Some(place) = (1..=MESSAGES.len())
        .rev()
        .find(|place| MESSAGES[place - 1].name == name && read.starts_with(&key(transfer, *place)))
    else {
        return Err(format!("{transfer} holds no message {name} keyed {read}."));
    };
    let n = rewrites(transfer, place);
    let now = version_key(transfer, place, n);
    // A form that named the long invoice (#2886) was read from the invoice as
    // written: what it sends back is a version of that one.
    let read = match long_lines(transfer, read) {
        Some(_) if n == 0 => now.as_str(),
        _ => read,
    };
    if read != now {
        return Err(format!(
            "{name} of {transfer} is {now} now, not {read}: it was written again since the form was read."
        ));
    }
    let Some(edited) = edited else {
        return Ok(());
    };
    if version_bytes(transfer, place, n).as_deref() == Some(edited) {
        return Ok(());
    }
    let next = version_key(transfer, place, n + 1);
    memory::set(&format!("{REWRITTEN}{next}"), edited)?;
    memory::set_text(
        &format!("{REWRITTEN}{}", key(transfer, place)),
        &(n + 1).to_string(),
    )
}

/// Whether the message variable `name` holds is an EDIFACT interchange,
/// which a recovery checks opens as one (#2883).
pub(crate) fn is_edifact(name: &str) -> bool {
    MESSAGES
        .iter()
        .any(|message| message.name == name && message.content_type == "application/edifact")
}

/// What the kept memory holds the message keyed `key` under once its bytes
/// were read: from then on the list names its content type and size (#2891).
fn learned(key: &str) -> String {
    format!("loose-learned:{key}")
}

/// The loose file transfer `transfer` of flow `flow` wrote as its message at
/// `place` (from 1).
pub(crate) fn file(transfer: &str, flow: &str, place: usize) -> Value {
    let message = &MESSAGES[place - 1];
    let key = key(transfer, place);
    let known = !message.late || memory::get_text(&learned(&key)).is_some();
    let mut file = json!({
        "key": key,
        "path": format!("{flow}/{}", message.name),
        "unchanging": message.unchanging,
    });
    if known {
        file["content_type"] = json!(message.content_type);
        file["size"] = json!(message.bytes.len());
    }
    if let Some(place) = message.follows {
        file["follows"] = json!(self::key(transfer, place));
    }
    file
}

/// The *Messages* tab of transfer `transfer` of flow `flow`, whose steps are
/// `steps`: a file list of its messages in the order written, each with the
/// step that wrote it under its name, picked by [`PICK`]; a failed one's
/// three more after them (#2843). Where the address shows a window of the
/// trace (#2861), only the messages its entries wrote, the three at the end
/// where it holds the trace's end, and which entries they come from.
pub(crate) fn file_list(
    transfer: &str,
    flow: &str,
    steps: &[&str],
    failed: bool,
    shown: &Shown,
) -> Value {
    let part = shown.part();
    let mut files: Vec<Value> = (1..=MESSAGES.len())
        .filter(|place| part.is_none() || shown.places.contains(place))
        .map(|place| {
            let by = writer(flow, steps.len(), place).step;
            let step = steps.get(by - 1).copied().unwrap_or("Start");
            json!({ "file": file(transfer, flow, place), "line": format!("Written by {step}") })
        })
        .collect();
    // What a recovery wrote again (#2883), after the messages the flow
    // wrote, each following the version before it.
    if part.is_none() {
        for place in 1..=MESSAGES.len() {
            for n in 1..=rewrites(transfer, place) {
                files.push(json!({
                    "file": rewritten_file(transfer, flow, place, n),
                    "line": "Written by Recover with changes",
                }));
            }
        }
    }
    if failed && shown.to_the_end() {
        let last = steps.last().copied().unwrap_or("Start");
        let kept = kept_bytes(transfer);
        files.extend([
            json!({
                "file": {
                    "key": format!("{transfer}-big"), "path": format!("{flow}/manifestOut"),
                    "content_type": "application/xml", "size": BIG, "unchanging": true,
                },
                "line": format!("Written by {last}"),
            }),
            json!({
                "file": {
                    "key": format!("{transfer}-kept"), "path": format!("{flow}/statusOut"),
                    "content_type": "application/xml", "size": kept.len(), "unchanging": true,
                    "item": { "kind": MESSAGE, "key": item_key(transfer) },
                },
                "line": format!("Written by {last}"),
            }),
            json!({
                "file": {
                    "key": format!("{transfer}-gone"), "path": format!("{flow}/ackIn"),
                    "content_type": "application/json", "unchanging": true,
                },
                "line": format!("Written by {last}"),
            }),
        ]);
    }
    // A message written again stands without the one it follows where the
    // window begins between them: the list names no file it does not hold.
    let listed: Vec<Value> = files.iter().map(|one| one["file"]["key"].clone()).collect();
    for one in &mut files {
        if let Some(file) = one["file"].as_object_mut()
            && file.get("follows").is_some_and(|at| !listed.contains(at))
        {
            file.remove("follows");
        }
    }
    if let Some(part) = part {
        return json!({ "type": "file_list", "pick": PICK, "files": files, "window": part });
    }
    json!({ "type": "file_list", "pick": PICK, "files": files })
}

/// The entry of `trace`, the trace of transfer `transfer` of flow `flow`, at
/// which the message keyed `key` was written (#2861): the heading of the step
/// that wrote it, a failed transfer's three more at its end. `None` for a key
/// that is none of its messages', or of one not written yet.
#[cfg(since_1_14)]
pub(crate) fn entry_of(
    key: &str,
    transfer: &str,
    flow: &str,
    trace: &[crate::lanes::Entry],
) -> Option<usize> {
    let name = key.strip_prefix(transfer)?.strip_prefix('-')?;
    if ["big", "kept", "gone"].contains(&name) {
        return trace.len().checked_sub(1);
    }
    let place = name.strip_prefix('m')?.parse().ok()?;
    let wrote = |entry: &crate::lanes::Entry| {
        entry.heading && written_at(flow, entry.step, entry.pass).contains(&place)
    };
    trace.iter().position(wrote)
}

/// The kind of a kept message, for the descriptor: never refreshed, and a
/// sync hands only the failed transfers' (#2843).
pub(crate) fn kind() -> KindInfo {
    KindInfo {
        id: MESSAGE.into(),
        label: "Message".into(),
        plural: "Messages".into(),
        monogram: "MS".into(),
        full_sync_exhaustive: false,
        refreshes: false,
        title_stays_in_mirror: false,
        searchable: true,
    }
}

/// What a kept message's item key starts with; its transfer's key follows.
const ITEM_PREFIX: &str = "message-";

/// The item key transfer `transfer`'s kept message is synced under.
fn item_key(transfer: &str) -> String {
    format!("{ITEM_PREFIX}{transfer}")
}

/// Whether item key `key` is a kept message's.
pub(crate) fn is_kept_item(key: &str) -> bool {
    key.starts_with(ITEM_PREFIX)
}

/// The bytes of transfer `transfer`'s kept message, `statusOut`.
fn kept_bytes(transfer: &str) -> Vec<u8> {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<status transfer=\"{transfer}\">\n  <state>held at the quay</state>\n</status>\n"
    )
    .into_bytes()
}

/// The kept-message items of the failed transfers among `walk`: what the
/// yard keeps of a message once it is gone from it (#2843). Kept at the
/// transfer's end.
pub(crate) fn kept_items(source: &str, walk: &[SyncItem]) -> Vec<SyncItem> {
    walk.iter()
        .filter(|item| item.kind == crate::lanes::TRANSFER && item.payload["state"] == "failed")
        .map(|item| {
            let transfer = item.entity.key.as_str();
            let kept_at = item.payload["finished"]
                .as_str()
                .or_else(|| item.payload["started"].as_str())
                .unwrap_or_default();
            let hex: String = kept_bytes(transfer)
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect();
            SyncItem {
                entity: EntityRef::new(source, &item_key(transfer)),
                kind: MESSAGE.into(),
                title: format!("statusOut of {transfer}"),
                body_text: format!("statusOut, written by transfer {transfer}"),
                author: None,
                updated_at: item.updated_at,
                payload: json!({
                    "loose": format!("{transfer}-kept"),
                    "transfer": transfer,
                    "content_type": "application/xml",
                    "kept_at": kept_at,
                    "hex": hex,
                }),
                web_url: None,
                deleted: false,
            }
        })
        .collect()
}

/// The bytes a kept message's payload holds, where it is the payload of
/// the message keyed `key`.
fn unkept(payload: &Value, key: &str) -> Option<(Vec<u8>, String)> {
    if payload["loose"].as_str() != Some(key) {
        return None;
    }
    let hex = payload["hex"].as_str()?.as_bytes();
    let bytes = hex
        .chunks(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok())
        .collect::<Option<Vec<u8>>>()?;
    Some((bytes, payload["kept_at"].as_str()?.to_owned()))
}

/// The view state that opens transfer `transfer`'s message at `place`, the
/// first at 1, on its *Messages* tab, and the address's path. A link's state
/// takes the place of the address's own, so it carries `stay`
/// ([`Shown::messages`]).
pub(crate) fn opening(transfer: &str, place: usize, stay: &Value) -> (String, Value) {
    let path = format!("{}{transfer}", crate::family::pages::TRANSFER);
    let mut state = stay.clone();
    state["message"] = json!([key(transfer, place)]);
    state["tab"] = json!([TAB]);
    (path, state)
}

/// Where flow `flow`, of `steps` steps, wrote the message at `place`: the
/// steps write them in turn, a loop's in its first pass (#2859). The second
/// `statusIn` of a flow with a loop is written in a later pass: a `Count`'s
/// in its second, a `Tally`'s in its last but one, near its trace's end.
fn writer(flow: &str, steps: usize, place: usize) -> Spot {
    #[cfg(since_1_14)]
    match (flow, place) {
        (crate::lanes::COUNT, 5) => return Spot::pass(3, 2),
        (crate::lanes::TALLY, 5) => return Spot::pass(4, 129),
        (crate::lanes::COUNT, 2..=4) | (crate::lanes::TALLY, 3..=4) => {
            return Spot::pass(place, 1);
        }
        _ => {}
    }
    #[cfg(not(since_1_14))]
    let _ = flow;
    Spot::step((place - 1) % steps.max(1) + 1)
}

/// The places of the messages step `step` of flow `flow`, of the yard's,
/// wrote in pass `pass` (#2859).
pub(crate) fn written_at(flow: &str, step: usize, pass: Option<usize>) -> Vec<usize> {
    let steps = Course::of(flow).map_or(1, |course| course.steps.len());
    (1..=MESSAGES.len())
        .filter(|place| writer(flow, steps, *place) == Spot { step, pass })
        .collect()
}

/// The variable the message at `place` was written to.
#[cfg_attr(not(since_1_14), allow(dead_code))]
pub(crate) fn name(place: usize) -> &'static str {
    MESSAGES[place - 1].name
}

/// The chips of a trace entry of transfer `transfer` that heads a step
/// which wrote the messages at `places` (#2847): one for each, named as the
/// message, opening the *Messages* tab with it picked, and saying so where it
/// is one written again, so two chips of one entry read apart.
pub(crate) fn chips(transfer: &str, places: Vec<usize>, stay: &Value) -> Vec<Value> {
    places
        .into_iter()
        .map(|place| {
            let (path, state) = opening(transfer, place, stay);
            json!({ "label": label(place), "path": path, "state": state })
        })
        .collect()
}

/// The words of a chip that opens the message at `place`: its name, and that
/// it was written again where it was.
pub(crate) fn label(place: usize) -> String {
    let message = &MESSAGES[place - 1];
    match message.follows {
        Some(_) => format!("{} · written again", message.name),
        None => message.name.to_owned(),
    }
}

/// The links of transfer `transfer`'s *Problem* block where it stopped at
/// step `step` (from 1) (#2847): the message the step read, the one the step
/// before it wrote, and the answer it got, the one it wrote itself. A first
/// step read none, and a step past the last message got none.
pub(crate) fn links(transfer: &str, step: usize, stay: &Value) -> Vec<Value> {
    let link = |label: &str, place: usize| {
        let message = MESSAGES.get(place.checked_sub(1)?)?;
        let (path, state) = opening(transfer, place, stay);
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
pub(crate) fn short_list(
    transfer: &str,
    flow: &str,
    steps: &[&str],
    failed: bool,
    shown: &Shown,
) -> Value {
    let mut list = file_list(transfer, flow, steps, failed, shown);
    list["opens"] = shown.messages.clone().unwrap_or_else(|| json!({}));
    list["opens"]["tab"] = json!([TAB]);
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
    payload: Option<&Value>,
    sink: &mut ByteSink,
) -> Result<Option<LooseAnswer>, SourceError> {
    let transfer = match at {
        LooseAt::Page(PageAddress { page, path, .. }) if page == crate::ROLE => {
            path.strip_prefix(crate::family::pages::TRANSFER)
        }
        _ => None,
    }
    .ok_or_else(|| SourceError::protocol(format!("no view of {at:?} names a loose file")))?;
    // A failed transfer's three more (#2843).
    if key == format!("{transfer}-big") {
        return Ok(Some(LooseAnswer::TooLarge { size: Some(BIG) }));
    }
    if key == format!("{transfer}-gone") {
        return Ok(Some(LooseAnswer::Gone));
    }
    if key == format!("{transfer}-kept") {
        let Some((bytes, at)) = payload.and_then(|payload| unkept(payload, key)) else {
            return Ok(Some(LooseAnswer::Gone));
        };
        sink.write(&bytes)?;
        return Ok(Some(LooseAnswer::Kept { at }));
    }
    // The long invoice of a recovery form (#2886).
    if let Some(lines) = long_lines(transfer, key) {
        let bytes = long_invoice(lines);
        if bytes.len() as u64 > sink.cap().min(LIMIT) {
            return Ok(Some(LooseAnswer::TooLarge {
                size: Some(bytes.len() as u64),
            }));
        }
        sink.write(&bytes)?;
        return Ok(Some(LooseAnswer::Read));
    }
    // A version a recovery wrote again (#2883).
    if let Some(bytes) = key
        .rsplit_once("-r")
        .filter(|(of, n)| of.starts_with(transfer) && n.parse::<usize>().is_ok())
        .and_then(|_| memory::get(&format!("{REWRITTEN}{key}")))
    {
        sink.write(&bytes)?;
        return Ok(Some(LooseAnswer::Read));
    }
    let message = (1..=MESSAGES.len())
        .find(|place| key == self::key(transfer, *place))
        .map(|place| &MESSAGES[place - 1])
        .ok_or_else(|| {
            SourceError::protocol(format!("transfer {transfer} wrote no message {key:?}"))
        })?;
    if message.bytes.len() as u64 > sink.cap().min(LIMIT) {
        return Ok(Some(LooseAnswer::TooLarge {
            size: Some(message.bytes.len() as u64),
        }));
    }
    sink.write(message.bytes)?;
    if message.late {
        // A few bytes a message opened. A memory that is full leaves the
        // list as it was: the message is read all the same.
        let _ = memory::set_text(&learned(key), "read");
    }
    Ok(Some(LooseAnswer::Read))
}
