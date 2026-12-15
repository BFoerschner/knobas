//! The direct action crosses the boundary (spec #2870, #2874, 1.15.0,
//! ADR-0065): a lane's *Test*, the fixture's one direct check, is sent
//! through the `Source` object at once with every field of its form, a
//! secret's value among them, and answers its line or its reason. The host
//! holds it as it holds a password write: the component's log lines are
//! dropped while it runs, a secret is redacted from its error, none of its
//! requests is sent twice, and an action the descriptor does not declare
//! direct is refused by name with nothing sent. It needs no permission. A
//! component built against 1.14.0 declares none.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use knobas_source::Tone;
use knobas_source::direct::{DirectAction, DirectAnswer, DirectDecl, DirectField, DirectLine};
use knobas_source::instance::SourceInstance;
use knobas_source::passwords::SecretText;
use knobas_source::{Source, SourceError};
use serde_json::json;

const GATE: &str = "Tide-Gauge-7";

fn instance(id: &str, config: serde_json::Value) -> SourceInstance {
    SourceInstance {
        id: id.to_owned(),
        kind: "wasm-fixture".to_owned(),
        display_name: "Harbour yard".to_owned(),
        base_url: "https://yard.example".to_owned(),
        auth: None,
        secret: None,
        account: None,
        config,
    }
}

/// The yard with its lanes, holding no permission.
fn yard(id: &str, config: serde_json::Value) -> Box<dyn Source> {
    let mut config = config;
    config["lanes"] = json!(true);
    knobas_wasm_host::load_fixture()
        .build(instance(id, config))
        .expect("the yard builds")
}

/// A lane's *Test* with the speed limit `speed` and a gate code typed: every
/// field of its form, the gate code a secret.
fn tested(source: &str, speed: &str) -> DirectAction {
    let plain = |id: &str, read: &str, edited: &str| DirectField::Plain {
        id: id.into(),
        read: read.into(),
        edited: edited.into(),
    };
    DirectAction {
        id: "test_lane_settings".into(),
        entity: format!("{source}:lane-reefer"),
        address: None,
        fields: vec![
            plain("key", "lane-reefer", "lane-reefer"),
            plain("name", "Reefer lane", "Reefer lane"),
            plain("note", "", ""),
            plain("speed", "25", speed),
            plain("mode", "steady", "steady"),
            plain("night", "false", "false"),
            DirectField::Secret {
                id: "gate".into(),
                set: false,
                edited: Some(SecretText::new(GATE)),
            },
        ],
    }
}

/// How a stand-in yard answers each request: a `GET` of the lane is
/// answered fine unless the yard hangs up on everything.
#[derive(Clone, Copy)]
enum Answers {
    Fine,
    /// The values handed (`PUT`) refused with this body.
    Refuse(&'static str),
    HangUp,
}

/// A stand-in yard: each request's line and body, and the connections.
async fn stand_in(answers: Answers) -> (String, Arc<Mutex<Vec<String>>>, Arc<AtomicUsize>) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let received: Arc<Mutex<Vec<String>>> = Arc::default();
    let connections = Arc::new(AtomicUsize::new(0));
    let (log, count) = (Arc::clone(&received), Arc::clone(&connections));
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            count.fetch_add(1, Ordering::SeqCst);
            let log = Arc::clone(&log);
            tokio::spawn(async move {
                let mut buf = Vec::new();
                let mut chunk = [0u8; 4096];
                let head_end = loop {
                    if let Some(at) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        break at + 4;
                    }
                    match socket.read(&mut chunk).await {
                        Ok(0) | Err(_) => return,
                        Ok(n) => buf.extend_from_slice(&chunk[..n]),
                    }
                };
                let head = String::from_utf8_lossy(&buf[..head_end]).into_owned();
                let length = head
                    .lines()
                    .find_map(|line| {
                        let (name, value) = line.split_once(':')?;
                        name.eq_ignore_ascii_case("content-length")
                            .then(|| value.trim().parse::<usize>().ok())?
                    })
                    .unwrap_or(0);
                while buf.len() < head_end + length {
                    match socket.read(&mut chunk).await {
                        Ok(0) | Err(_) => break,
                        Ok(n) => buf.extend_from_slice(&chunk[..n]),
                    }
                }
                let line: Vec<&str> = head.split_whitespace().take(2).collect();
                let body = String::from_utf8_lossy(&buf[head_end..]).into_owned();
                log.lock()
                    .unwrap()
                    .push(format!("{} {body}", line.join(" ")));
                let reads = line.first() == Some(&"GET");
                let reply = match answers {
                    Answers::Fine => "HTTP/1.1 200 OK\r\ncontent-length: 0\r\n\r\n".to_owned(),
                    Answers::Refuse(_) if reads => {
                        "HTTP/1.1 200 OK\r\ncontent-length: 0\r\n\r\n".to_owned()
                    }
                    Answers::Refuse(body) => format!(
                        "HTTP/1.1 422 Unprocessable Entity\r\ncontent-length: {}\r\n\r\n{body}",
                        body.len()
                    ),
                    Answers::HangUp => String::new(),
                };
                let _ = socket.write_all(reply.as_bytes()).await;
                let _ = socket.shutdown().await;
            });
        }
    });
    (address, received, connections)
}

/// The yard, its *Test* asking the stand-in at `address` first.
fn asking(address: &str, id: &str, config: serde_json::Value) -> Box<dyn Source> {
    let mut config = config;
    config["lanes"] = json!(true);
    config["test_asks"] = json!(format!("http://{address}"));
    knobas_wasm_host::load_fixture()
        .with_hosts(vec![
            knobas_wasm_host::allow::HostPattern::parse(address).unwrap(),
        ])
        .build(instance(id, config))
        .expect("the yard builds")
}

/// The descriptor declares the lane's *Test* as a direct check, with no
/// permission held; sent, it answers the fixture's line for a speed it
/// takes and its reason for one over 40, and the yard it asks is read once
/// and handed every value, the gate code in the clear, once.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_lane_s_test_crosses_with_its_secret_and_answers_its_line_or_its_reason() {
    let (address, received, _) = stand_in(Answers::Fine).await;
    let source = asking(&address, "yard", json!({}));
    assert_eq!(
        source.descriptor().direct_actions,
        [
            DirectDecl::new("test_lane_settings").checking(),
            DirectDecl::new("save_lane_settings"),
            // A waiting transfer's *Recover with changes…* (#2882).
            DirectDecl::new("recover_with_changes").only(),
        ]
    );
    assert_eq!(
        source.direct_action(tested("yard", "35")).await.unwrap(),
        DirectAnswer::Done {
            line: Some(DirectLine {
                tone: Tone::Ok,
                text: "The yard would take these settings.".into()
            })
        }
    );
    let DirectAnswer::Refused { reason } =
        source.direct_action(tested("yard", "45")).await.unwrap()
    else {
        panic!("over 40 is refused")
    };
    assert_eq!(
        reason,
        "Reefer lane can't be set faster than 40 km/h: 45 km/h is over it"
    );
    let sent = received.lock().unwrap().clone();
    assert_eq!(sent.len(), 4, "a read and a hand-over a test: {sent:?}");
    assert!(
        sent[0].starts_with("GET /yard/reefer "),
        "the lane is read first: {sent:?}"
    );
    assert!(
        sent[1].starts_with("PUT /yard/reefer/test ") && sent[1].contains(GATE),
        "the yard is handed the gate code as typed: {sent:?}"
    );
}

/// The fixture logs the values it was handed; while the action runs the
/// host drops the line and writes only how many it dropped.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_log_lines_of_a_direct_action_are_dropped() {
    const ID: &str = "yard-quiet-2874";
    let lines = crate::limits::logged();
    let source = yard(ID, json!({}));
    source
        .direct_action(tested(ID, "35"))
        .await
        .expect("the test answers");
    let ours: Vec<String> = lines
        .lock()
        .unwrap()
        .iter()
        .filter(|(source, _)| source == ID)
        .map(|(_, message)| message.clone())
        .collect();
    assert!(
        ours.iter()
            .all(|line| !line.contains("testing the settings") && !line.contains(GATE)),
        "the values reached the log: {ours:?}"
    );
    assert!(
        ours.iter().any(|line| line.contains(
            "wrote 1 log lines while it read or wrote a protected value; they were dropped"
        )),
        "{ours:?}"
    );
}

/// A yard that refuses the values quoting the gate code: the host takes the
/// code out of the words before the error reaches the app.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_refusal_that_quotes_a_secret_is_redacted() {
    let (address, received, _) =
        stand_in(Answers::Refuse("the gate code Tide-Gauge-7 is taken")).await;
    let source = asking(&address, "yard", json!({}));
    let answer = source.direct_action(tested("yard", "35")).await;
    let Err(SourceError::Protocol {
        status: Some(422),
        message,
    }) = answer
    else {
        panic!("refused with the yard's status: {answer:?}");
    };
    assert_eq!(message, "the gate code [redacted] is taken");
    assert_eq!(
        received.lock().unwrap().len(),
        2,
        "the read and the hand-over, once each"
    );
}

/// A yard that hangs up on the action is not sent it again: it is
/// unconfirmed, and the yard saw one request on one connection. The request
/// it hung up on is the action's read of the lane, a `GET`: the host sends
/// any other read it was hung up on once more (#2657), so only the call's
/// send-once (a password write's treatment) keeps this one to one.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_direct_action_the_yard_hung_up_on_is_never_sent_again() {
    let (address, received, connections) = stand_in(Answers::HangUp).await;
    let source = asking(&address, "yard", json!({}));
    let answer = source.direct_action(tested("yard", "35")).await;
    assert!(
        matches!(answer, Err(SourceError::Unconfirmed { .. })),
        "{answer:?}"
    );
    let sent = received.lock().unwrap().clone();
    assert_eq!(sent.len(), 1, "one request: {sent:?}");
    assert!(sent[0].starts_with("GET /yard/reefer "), "{sent:?}");
    assert_eq!(connections.load(Ordering::SeqCst), 1, "on one connection");
}

/// A source action the descriptor does not declare direct (a version's
/// *Revert…*, which is queued) is refused by name, and nothing reaches the
/// yard: the host does not call the component, which would send it
/// (`"performs_undeclared"`).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_action_not_declared_direct_is_refused_with_nothing_sent() {
    let (address, received, _) = stand_in(Answers::Fine).await;
    let source = asking(&address, "yard", json!({ "performs_undeclared": true }));
    let mut revert = tested("yard", "35");
    revert.id = "revert_lane_settings".into();
    let answer = source.direct_action(revert).await;
    assert!(
        matches!(&answer, Err(SourceError::Protocol { status: None, message })
            if message.contains("\"revert_lane_settings\"") && message.contains("nothing was sent")),
        "{answer:?}"
    );
    assert!(received.lock().unwrap().is_empty());
}

/// A component built against 1.14.0 declares no direct action, and its
/// *Test* is refused by name without a call.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_1_14_component_declares_no_direct_action() {
    let older = knobas_wasm_host::load_fixture_at(&knobas_wasm_host::fixture_component_v1_14())
        .build(instance(
            "yard",
            json!({ "lanes": true, "now": "2026-12-01T12:00:00Z" }),
        ))
        .expect("it builds");
    assert!(older.descriptor().direct_actions.is_empty());
    let answer = older.direct_action(tested("yard", "35")).await;
    assert!(
        matches!(answer, Err(SourceError::Protocol { status: None, .. })),
        "{answer:?}"
    );
}

/// A lane's *Save* sent directly (#2875), as the shell sends it where the
/// gate code changed: every field of the form, `changed` edited, and the
/// gate code `typed`, or left empty.
fn saved(source: &str, lane: &str, changed: &[(&str, &str)], typed: Option<&str>) -> DirectAction {
    let read = [
        ("key", format!("lane-{lane}")),
        (
            "name",
            format!("{}{} lane", lane[..1].to_uppercase(), &lane[1..]),
        ),
        ("note", String::new()),
        (
            "speed",
            if lane == "feeder" { "40" } else { "25" }.to_owned(),
        ),
        (
            "mode",
            if lane == "feeder" { "rush" } else { "steady" }.to_owned(),
        ),
        ("night", "false".to_owned()),
    ];
    let mut fields: Vec<DirectField> = read
        .into_iter()
        .map(|(id, read)| {
            let edited = changed
                .iter()
                .find(|(one, _)| *one == id)
                .map_or_else(|| read.clone(), |(_, value)| (*value).to_owned());
            DirectField::Plain {
                id: id.into(),
                read,
                edited,
            }
        })
        .collect();
    fields.push(DirectField::Secret {
        id: "gate".into(),
        set: lane == "reefer",
        edited: typed.map(SecretText::new),
    });
    DirectAction {
        id: "save_lane_settings".into(),
        entity: format!("{source}:lane-{lane}"),
        address: None,
        fields,
    }
}

/// **A Save that changes the gate code goes direct** (#2875): sent at once,
/// it answers done, hands the yard the code as typed, once, and the lane's
/// *Settings* then say only that a code is set, with the speed limit it
/// changed beside it; the newest version notes the code changed and holds
/// none of it, and nothing the page draws does. The fixture logs what it
/// was handed, and the host drops that line. A save the fixture would
/// refuse answers its reason, and a blank code is refused.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_save_that_changes_the_gate_code_is_sent_directly_and_keeps_only_that_one_is_set() {
    use knobas_source::page::PageAddress;
    use knobas_source::view::{Block, FormKind};
    const ID: &str = "yard-gate-2875";
    let lines = crate::limits::logged();
    let (address, received, _) = stand_in(Answers::Fine).await;
    let source = asking(&address, ID, json!({ "now": "2026-12-01T12:00:00Z" }));
    let settings = |lane: &str| {
        let mut at = PageAddress::new("wasm-fixture:survey-desk", "");
        at.state.insert("scope".into(), vec![lane.into()]);
        at.state.insert("tab".into(), vec!["settings".into()]);
        at
    };
    let gate_of = |view: &knobas_source::view::SourceView| match view.every_block().last() {
        Some(Block::Form { fields, .. }) => fields
            .iter()
            .find(|field| field.id == "gate")
            .map(|field| field.kind.clone()),
        other => panic!("a form: {other:?}"),
    };
    let before = source
        .page_view(&settings("feeder"))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(gate_of(&before), Some(FormKind::Secret { set: false }));

    let answer = source
        .direct_action(saved(ID, "feeder", &[("speed", "35")], Some(GATE)))
        .await
        .expect("the save answers");
    assert_eq!(answer, DirectAnswer::Done { line: None });
    let sent = received.lock().unwrap().clone();
    assert_eq!(sent.len(), 2, "a read and a hand-over: {sent:?}");
    assert!(sent[0].starts_with("GET /yard/feeder "), "{sent:?}");
    assert!(
        sent[1].starts_with("PUT /yard/feeder/save ") && sent[1].contains(GATE),
        "the yard is handed the gate code as typed: {sent:?}"
    );

    let after = source
        .page_view(&settings("feeder"))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(gate_of(&after), Some(FormKind::Secret { set: true }));
    let drawn = serde_json::to_string(&after).unwrap();
    assert!(
        !drawn.contains(GATE),
        "the page holds the gate code: {drawn}"
    );
    assert!(
        drawn.contains(r#"{"type":"text","text":"Speed limit 35; Gate code changed"}"#),
        "the newest version notes the change: {drawn}"
    );

    let refused = source
        .direct_action(saved(ID, "reefer", &[("name", " ")], Some("Quay-4")))
        .await
        .expect("a refusal is an answer");
    assert_eq!(
        refused,
        DirectAnswer::Refused {
            reason: "a lane's name can't be blank".into()
        }
    );
    let blank = source
        .direct_action(saved(ID, "reefer", &[], Some("  ")))
        .await
        .expect("a refusal is an answer");
    assert_eq!(
        blank,
        DirectAnswer::Refused {
            reason: "a gate code can't be blank".into()
        }
    );

    let ours: Vec<String> = lines
        .lock()
        .unwrap()
        .iter()
        .filter(|(source, _)| source == ID)
        .map(|(_, message)| message.clone())
        .collect();
    assert!(
        ours.iter()
            .all(|line| !line.contains("saving the settings") && !line.contains(GATE)),
        "the values reached the log: {ours:?}"
    );
}

/// **The adapter checks that its target hasn't moved** (spec #2870, *The
/// direct action*): knobas compares nothing for a direct *Save*, so the
/// fixture reads the lane inside the action, as adapter #58 reads the entry
/// before it stores. A save whose form was read before another save changed
/// the speed limit is refused with the field that moved and what it holds
/// now, sends the yard nothing, and keeps nothing: not its mode, not its
/// gate code. A secret's value as read is whether one is set: a save whose
/// form said *not set* over a lane whose gate code another save set since is
/// refused too.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_direct_save_over_a_lane_that_moved_since_its_read_is_refused() {
    use knobas_source::page::PageAddress;
    use knobas_source::view::{Block, FormKind};
    const ID: &str = "yard-moved-2870";
    let (address, received, _) = stand_in(Answers::Fine).await;
    let source = asking(&address, ID, json!({ "now": "2026-12-01T12:00:00Z" }));
    let mut at = PageAddress::new("wasm-fixture:survey-desk", "");
    at.state.insert("scope".into(), vec!["feeder".into()]);
    at.state.insert("tab".into(), vec!["settings".into()]);

    let other = source
        .direct_action(saved(ID, "feeder", &[("speed", "35")], None))
        .await
        .expect("the other save answers");
    assert_eq!(other, DirectAnswer::Done { line: None });
    let asked = received.lock().unwrap().len();

    let stale = source
        .direct_action(saved(ID, "feeder", &[("mode", "quiet")], Some(GATE)))
        .await
        .expect("a refusal is an answer");
    assert_eq!(
        stale,
        DirectAnswer::Refused {
            reason: "Speed limit changed on the yard since the form was read: it is \"35\" now"
                .into()
        }
    );
    let sent = received.lock().unwrap().clone();
    assert_eq!(
        sent.len(),
        asked,
        "a save over a lane that moved went to the yard: {sent:?}"
    );
    let view = source.page_view(&at).await.unwrap().unwrap();
    let Some(Block::Form { fields, .. }) = view.every_block().last() else {
        panic!("a form: {view:?}");
    };
    let kind = |id: &str| {
        fields
            .iter()
            .find(|field| field.id == id)
            .map(|field| field.kind.clone())
    };
    assert_eq!(kind("gate"), Some(FormKind::Secret { set: false }));
    assert!(
        matches!(kind("mode"), Some(FormKind::Choice { ref value, .. }) if value == "rush"),
        "{:?}",
        kind("mode")
    );

    const GATED: &str = "yard-moved-gate-2870";
    let source = yard(GATED, json!({ "now": "2026-12-01T12:00:00Z" }));
    let first = source
        .direct_action(saved(GATED, "feeder", &[], Some(GATE)))
        .await
        .expect("the first code answers");
    assert_eq!(first, DirectAnswer::Done { line: None });
    let over = source
        .direct_action(saved(GATED, "feeder", &[], Some("Quay-Other")))
        .await
        .expect("a refusal is an answer");
    assert_eq!(
        over,
        DirectAnswer::Refused {
            reason: "Gate code changed on the yard since the form was read: it is set now".into()
        }
    );
}

/// **A direct Save takes a bay as the queued one does** (#2878, the final
/// review's L1): on a form widened to 40 fields, a bay typed into beside a
/// new gate code is saved as the queued *Save* and the fake save it, its
/// value taken and nothing of it kept. A direct save the fixture refuses (a
/// blank gate code, a field the form doesn't draw) is refused before the
/// yard is asked, so the yard is handed nothing, as for a lane that moved.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_direct_save_takes_a_bay_and_refuses_before_the_yard_is_asked() {
    const ID: &str = "yard-bays-2870";
    let (address, received, _) = stand_in(Answers::Fine).await;
    let source = asking(
        &address,
        ID,
        json!({ "now": "2026-12-01T12:00:00Z", "form_fields": 40 }),
    );
    let with_bay = |lane: &str, bay: &str, typed: Option<&str>| {
        let mut action = saved(ID, lane, &[], typed);
        action.fields.push(DirectField::Plain {
            id: bay.into(),
            read: "crane 3".into(),
            edited: "crane 9".into(),
        });
        action
    };

    let answer = source
        .direct_action(with_bay("feeder", "bay-20", Some(GATE)))
        .await
        .expect("the save answers");
    assert_eq!(answer, DirectAnswer::Done { line: None });
    let asked = received.lock().unwrap().len();
    assert_eq!(asked, 2, "a read and a hand-over");

    let blank = source
        .direct_action(saved(ID, "reefer", &[], Some("  ")))
        .await
        .expect("a refusal is an answer");
    assert_eq!(
        blank,
        DirectAnswer::Refused {
            reason: "a gate code can't be blank".into()
        }
    );
    let undrawn = source
        .direct_action(with_bay("reefer", "bay-99", Some("Quay-4")))
        .await
        .expect("a refusal is an answer");
    assert_eq!(
        undrawn,
        DirectAnswer::Refused {
            reason: "a lane's settings have no field \"bay-99\"".into()
        }
    );
    let sent = received.lock().unwrap().clone();
    assert_eq!(
        sent.len(),
        asked,
        "a save the fixture refuses went to the yard: {sent:?}"
    );
}

/// **A secret quoted in a direct answer is redacted** (spec #2870, story 50:
/// "so that a mistake of mine can't leak one"): an adapter that repeats the
/// gate code it was handed in its *Done* line or its refusal's reason
/// (`"quotes_secrets"`) has the code taken out of the words before the
/// answer leaves the host, as it is from an error.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_secret_quoted_in_a_direct_answer_s_line_or_reason_is_redacted() {
    const ID: &str = "yard-quotes-2870";
    let source = yard(
        ID,
        json!({ "quotes_secrets": true, "now": "2026-12-01T12:00:00Z" }),
    );
    assert_eq!(
        source.direct_action(tested(ID, "35")).await.unwrap(),
        DirectAnswer::Done {
            line: Some(DirectLine {
                tone: Tone::Ok,
                text: "The yard would take these settings. (gate code [redacted])".into()
            })
        }
    );
    assert_eq!(
        source.direct_action(tested(ID, "45")).await.unwrap(),
        DirectAnswer::Refused {
            reason: "Reefer lane can't be set faster than 40 km/h: 45 km/h is over it (gate code [redacted])"
                .into()
        }
    );
    assert_eq!(
        source
            .direct_action(saved(ID, "reefer", &[("name", " ")], Some("Quay-4")))
            .await
            .unwrap(),
        DirectAnswer::Refused {
            reason: "a lane's name can't be blank (gate code [redacted])".into()
        }
    );
}
