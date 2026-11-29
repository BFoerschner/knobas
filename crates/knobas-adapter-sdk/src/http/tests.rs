//! The client over a scripted server ([`Script`]): redirects, the cap, the
//! readings of what came back, and several requests at once. What the host
//! does with the requests is tested through the host, with the fixture
//! (`crates/knobas-wasm-host/tests/it/sdk_http.rs`).

use std::cell::RefCell;
use std::collections::HashMap;

use super::read::{Fault, Stage};
use super::*;

/// A URL and the headers it was asked with.
type Sent = (String, Vec<(String, String)>);

/// A server that answers each URL as scripted, and the log of what was
/// handed over and waited on.
#[derive(Default)]
struct Script {
    answers: HashMap<String, Result<Answer, Fault>>,
    log: RefCell<Vec<String>>,
    /// Each request's headers, as handed over.
    sent: RefCell<Vec<Sent>>,
}

impl Script {
    fn answer(mut self, url: &str, status: u16, headers: &[(&str, &str)], body: &str) -> Self {
        self.answers.insert(
            url.to_owned(),
            Ok(Answer {
                status,
                headers: headers
                    .iter()
                    .map(|(n, v)| ((*n).to_owned(), (*v).to_owned()))
                    .collect(),
                body: body.as_bytes().to_vec(),
                ..Answer::default()
            }),
        );
        self
    }

    fn fault(mut self, url: &str, stage: Stage, code: &str) -> Self {
        self.answers.insert(
            url.to_owned(),
            Err(Fault {
                stage,
                code: code.into(),
            }),
        );
        self
    }

    fn log(&self) -> Vec<String> {
        self.log.borrow().clone()
    }
}

impl Wire for Script {
    type Pending = String;
    fn start(&self, request: &Outgoing<'_>) -> Result<String, Fault> {
        self.log
            .borrow_mut()
            .push(format!("start {:?} {}", request.method, request.url));
        self.sent
            .borrow_mut()
            .push((request.url.to_owned(), request.headers.to_vec()));
        Ok(request.url.to_owned())
    }
    fn finish(&self, url: String, cap: u64) -> Result<Answer, Fault> {
        self.log.borrow_mut().push(format!("finish {url}"));
        let mut answer = self
            .answers
            .get(&url)
            .cloned()
            .unwrap_or_else(|| panic!("no answer scripted for {url}"))?;
        if answer.body.len() as u64 > cap {
            answer.body.truncate(usize::try_from(cap).unwrap() + 1);
            answer.over_cap = true;
        }
        Ok(answer)
    }
}

const BASE: &str = "http://wiki.test/rest";

fn client() -> Client {
    Client::new(&format!("{BASE}/"))
}

#[test]
fn a_path_joins_the_base_url_and_keeps_its_prefix() {
    assert_eq!(client().url_for("/pages"), "http://wiki.test/rest/pages");
    assert_eq!(client().url_for("pages"), "http://wiki.test/rest/pages");
    assert_eq!(
        client().url_for("https://mirror.test/x"),
        "https://mirror.test/x"
    );
    // A URL in the query does not make the path absolute.
    assert_eq!(
        client().url_for("/login?next=https://wiki.test/x"),
        "http://wiki.test/rest/login?next=https://wiki.test/x"
    );
    assert_eq!(
        client()
            .get("/search")
            .query(&[("q", "tide & berth"), ("page", "2")])
            .url(),
        "http://wiki.test/rest/search?q=tide+%26+berth&page=2"
    );
}

/// **A read follows a redirect**, relative or not, and answers the
/// target's answer, from the target's URL.
#[test]
fn a_read_follows_a_redirect_to_its_target() {
    let script = Script::default()
        .answer(
            "http://wiki.test/rest/old",
            301,
            &[("location", "new?x=1")],
            "",
        )
        .answer(
            "http://wiki.test/rest/new?x=1",
            302,
            &[("location", "/rest/last?back=http://wiki.test/rest/old")],
            "",
        )
        .answer(
            "http://wiki.test/rest/last?back=http://wiki.test/rest/old",
            200,
            &[],
            "landed",
        );
    let response = send_on(&script, &client(), client().get("/old")).unwrap();
    assert_eq!(response.text(), "landed");
    assert_eq!(
        response.url,
        "http://wiki.test/rest/last?back=http://wiki.test/rest/old"
    );
    assert_eq!(script.log().len(), 6, "{:?}", script.log());
}

/// **A write is never redirected**: the write's own answer is refused with
/// the redirect's status, naming where it pointed, and nothing more is
/// sent.
#[test]
fn a_write_answered_with_a_redirect_is_refused_and_not_followed() {
    for method in [Method::Post, Method::Put, Method::Patch, Method::Delete] {
        let script = Script::default().answer(
            "http://wiki.test/rest/pages",
            302,
            &[("location", "http://wiki.test/login")],
            "",
        );
        let error = send_on(&script, &client(), client().request(method, "/pages")).unwrap_err();
        assert!(
            matches!(&error, SourceError::Protocol { status: Some(302), message }
                if message.contains("redirected to http://wiki.test/login")),
            "{error:?}"
        );
        assert_eq!(script.log().len(), 2, "{method:?}: {:?}", script.log());
    }
}

#[test]
fn a_read_redirected_round_and_round_gives_up_after_the_limit() {
    let script = Script::default().answer(
        "http://wiki.test/rest/loop",
        302,
        &[("location", "/rest/loop")],
        "",
    );
    let error = send_on(&script, &client(), client().get("/loop")).unwrap_err();
    assert!(
        matches!(&error, SourceError::Protocol { status: None, message } if message.contains("more than 10 redirects")),
        "{error:?}"
    );
    assert_eq!(script.log().len(), 2 * (MAX_REDIRECTS + 1));
}

/// The component's own `Authorization` stays with the origin it set it for.
#[test]
fn a_redirect_to_another_origin_carries_no_authorization() {
    let script = Script::default()
        .answer(
            "http://wiki.test/rest/a",
            302,
            &[("location", "http://wiki.test/rest/b")],
            "",
        )
        .answer(
            "http://wiki.test/rest/b",
            302,
            &[("location", "https://cdn.test/c")],
            "",
        )
        .answer("https://cdn.test/c", 200, &[], "");
    send_on(
        &script,
        &client(),
        client()
            .get("/a")
            .header("Authorization", "Bearer pass")
            .header("Proxy-Authorization", "Basic proxy")
            .header("Cookie", "session=1"),
    )
    .unwrap();
    let sent = script.sent.borrow();
    let carries = |i: usize, name: &str| sent[i].1.iter().any(|(n, _)| n == name);
    for name in ["authorization", "proxy-authorization", "cookie"] {
        assert!(carries(0, name) && carries(1, name), "{name}");
        assert!(!carries(2, name), "{name}: {:?}", sent[2]);
    }
}

/// **A body past the cap is refused**, naming the cap; a failing status
/// keeps its class and says why it carries no excerpt.
#[test]
fn a_body_past_the_cap_is_refused() {
    let script = Script::default()
        .answer("http://wiki.test/rest/big", 200, &[], &"x".repeat(2048))
        .answer("http://wiki.test/rest/fits", 200, &[], &"x".repeat(1024))
        .answer("http://wiki.test/rest/down", 503, &[], &"x".repeat(2048));
    let small = client().with_max_body(1024);
    let error = send_on(&script, &small, small.get("/big")).unwrap_err();
    assert_eq!(
        format!("{error:?}"),
        format!(
            "{:?}",
            SourceError::protocol(
                "http://wiki.test/rest/big: the answer is larger than 1 KiB, the most knobas \
                 reads of one answer"
            )
        )
    );
    assert!(exchange_on(&script, &small, small.get("/big")).is_err());
    assert_eq!(
        send_on(&script, &small, small.get("/fits"))
            .unwrap()
            .body
            .len(),
        1024
    );
    let error = send_on(&script, &small, small.get("/down")).unwrap_err();
    assert!(
        matches!(&error, SourceError::Protocol { status: Some(503), message } if message.contains("larger than 1 KiB")),
        "{error:?}"
    );
}

/// What came back reads as the built-ins' client reads it, through the
/// whole client: a status, a lost write, a quota stop.
#[test]
fn what_came_back_reads_as_the_built_ins_read_it() {
    let script = Script::default()
        .answer(
            "http://wiki.test/rest/gone",
            404,
            &[],
            "{\"message\":\"no\"}",
        )
        .answer("http://wiki.test/rest/who", 401, &[], "")
        .fault(
            "http://wiki.test/rest/w",
            Stage::Lost { timeout: false },
            "HttpProtocolError",
        )
        .fault(
            "http://wiki.test/rest/q",
            Stage::NotSent,
            "ConnectionLimitReached",
        );
    let c = client();
    assert_eq!(
        send_on(&script, &c, c.get("/gone")).unwrap_err().status(),
        Some(404)
    );
    assert_eq!(
        exchange_on(&script, &c, c.get("/gone")).unwrap().status,
        404
    );
    assert!(matches!(
        send_on(&script, &c, c.get("/who")),
        Err(SourceError::Unauthorized { status: Some(401) })
    ));
    assert!(matches!(
        send_on(&script, &c, c.post("/w").json(&1)),
        Err(SourceError::Unconfirmed { status: None, .. })
    ));
    assert!(matches!(
        send_on(&script, &c, c.get("/w")),
        Err(SourceError::Protocol { status: None, .. })
    ));
    assert!(matches!(
        send_on(&script, &c, c.put("/q").json(&1)),
        Err(SourceError::Protocol { status: None, message }) if message.contains("not sent")
    ));
}

#[test]
fn a_body_goes_with_its_type_and_length_and_json_is_asked_for() {
    let script = Script::default().answer("http://wiki.test/rest/f", 200, &[], "");
    send_on(
        &script,
        &client(),
        client().post("/f").form(&[("user", "a b"), ("pw", "x&y")]),
    )
    .unwrap();
    let sent = script.sent.borrow();
    let headers = &sent[0].1;
    let get = |name: &str| {
        headers
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    };
    assert_eq!(get("accept"), Some("application/json"));
    assert_eq!(
        get("content-type"),
        Some("application/x-www-form-urlencoded")
    );
    assert_eq!(get("content-length"), Some("17"));
}

/// **Several requests at once** (#2689): every request is handed over
/// before any answer is waited on, and a fault in one keeps the others'
/// answers, in the order given.
#[test]
fn a_set_is_handed_over_whole_before_any_answer_is_waited_on() {
    let script = Script::default()
        .answer("http://wiki.test/rest/1", 200, &[], "one")
        .fault(
            "http://wiki.test/rest/2",
            Stage::NeverConnected,
            "ConnectionRefused",
        )
        .answer("http://wiki.test/rest/3", 500, &[], "broke")
        .answer("http://wiki.test/rest/4", 200, &[], "four");
    let c = client();
    let answers = send_all_on(
        &script,
        &c,
        ["/1", "/2", "/3", "/4"].map(|path| c.get(path)),
    );
    let log = script.log();
    assert!(
        log[..4].iter().all(|line| line.starts_with("start")),
        "{log:?}"
    );
    assert_eq!(answers.len(), 4);
    assert_eq!(answers[0].as_ref().unwrap().text(), "one");
    assert!(matches!(answers[1], Err(SourceError::Unreachable(_))));
    assert_eq!(answers[2].as_ref().unwrap_err().status(), Some(500));
    assert_eq!(answers[3].as_ref().unwrap().text(), "four");
}

/// A read marked as sent once reads a lost answer as a write does.
#[test]
fn a_read_sent_once_reads_a_lost_answer_as_unconfirmed() {
    let script = Script::default()
        .fault(
            "http://wiki.test/rest/secret",
            Stage::Lost { timeout: false },
            "HttpProtocolError",
        )
        .answer("http://wiki.test/rest/gate", 502, &[], "");
    let c = client();
    assert!(matches!(
        send_on(&script, &c, c.get("/secret").sent_once()),
        Err(SourceError::Unconfirmed { status: None, .. })
    ));
    assert!(matches!(
        send_on(&script, &c, c.get("/gate").sent_once()),
        Err(SourceError::Unconfirmed {
            status: Some(502),
            ..
        })
    ));
    assert!(matches!(
        send_on(&script, &c, c.get("/gate")),
        Err(SourceError::Protocol {
            status: Some(502),
            ..
        })
    ));
}

#[test]
fn off_wasm_a_request_is_unreachable() {
    assert!(matches!(
        client().get_json::<serde_json::Value>("/x"),
        Err(SourceError::Unreachable(text)) if text.contains("no network")
    ));
}

/// The default cap is the built-ins' (`knobas_http::MAX_BODY`).
#[test]
fn the_default_cap_is_the_built_ins() {
    assert_eq!(MAX_BODY, knobas_http::MAX_BODY);
}
