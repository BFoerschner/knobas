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

/// **A read sent once** reads a lost answer as a write does: unconfirmed,
/// never a silent retry.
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
