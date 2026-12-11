//! The XPath step (#2901): the table it shares with the query field, what
//! it hands on, how it fails and where it stops.

use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use super::super::{PipeStep, steps};
use super::compile::compile;
use super::eval::{Halt, Value, answer};
use super::outline::{CDATA, COMMENT, DOC, EL, Outline, PI, TEXT};
use super::read::{Unread, read};

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/doc");

/// A node as the table writes it (`fixtures/doc/xpath-table.json`).
fn written(o: &Outline<'_>, id: u32) -> String {
    if id >= o.n() {
        return format!("@{}={}", o.name_of(id), o.string_of(id));
    }
    match o.rows[id as usize].kind {
        EL => format!("<{}>", o.name_of(id)),
        DOC => "/".to_owned(),
        COMMENT => format!("<!--{}-->", o.string_of(id)),
        PI => format!("<?{} {}?>", o.name_of(id), o.string_of(id)),
        TEXT | CDATA => o.string_of(id),
        _ => "?".to_owned(),
    }
}

/// What the step's engine answers for a table's case, as the table writes it.
fn answered(text: &str, xpath: &str) -> serde_json::Value {
    let stop = AtomicBool::new(false);
    let o = read(text, &stop).expect("the table's document reads");
    let got = compile(xpath)
        .map_err(Halt::Said)
        .and_then(|e| answer(&o, &e, 2_000_000, &stop));
    match got {
        Ok(Value::Nodes(ids)) => {
            serde_json::json!({ "nodes": ids.iter().map(|id| written(&o, *id)).collect::<Vec<_>>() })
        }
        Ok(Value::Str(s)) => serde_json::json!({ "value": s }),
        Ok(Value::Num(x)) => serde_json::json!({ "value": super::eval::num_str(x) }),
        Ok(Value::Bool(b)) => serde_json::json!({ "value": b.to_string() }),
        Err(Halt::Said(e)) => serde_json::json!({ "error": e.message, "at": e.at }),
        Err(Halt::Stopped) => serde_json::json!({ "stopped": true }),
    }
}

#[test]
fn the_step_finds_what_the_query_field_finds_in_the_shared_table() {
    let table: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(format!("{FIXTURES}/xpath-table.json")).expect("the table"),
    )
    .expect("JSON");
    let documents = table["documents"].as_object().expect("documents");
    let text_of = |name: &str| match &documents[name] {
        serde_json::Value::Array(lines) => lines
            .iter()
            .map(|l| l.as_str().expect("a line"))
            .collect::<Vec<_>>()
            .join("\n"),
        other => std::fs::read_to_string(format!(
            "{FIXTURES}/files/tidewater/ledger-api/{}",
            other["fixture"].as_str().expect("a fixture")
        ))
        .expect("the fixture"),
    };
    let cases = table["cases"].as_array().expect("cases");
    assert!(cases.len() > 50, "{}", cases.len());
    let mut wrong = Vec::new();
    for case in cases {
        let doc = case["doc"].as_str().expect("doc");
        let xpath = case["xpath"].as_str().expect("xpath");
        let mut want = case.as_object().expect("a case").clone();
        want.remove("doc");
        want.remove("xpath");
        let want = serde_json::Value::Object(want);
        let got = answered(&text_of(doc), xpath);
        if got != want {
            wrong.push(format!("{doc}: {xpath}\n  want {want}\n  got  {got}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

fn ran(expression: &str, input: &str) -> Result<String, String> {
    let stop = AtomicBool::new(false);
    let step = PipeStep::Xpath {
        expression: expression.to_owned(),
    };
    steps::run(&step, input.as_bytes(), 64 * 1024 * 1024, &stop)
        .map(|out| String::from_utf8(out).expect("text"))
        .map_err(|failure| match failure {
            steps::Failure::Error(said) => said,
            other => format!("{other:?}"),
        })
}

const ENVELOPE: &str = r#"<?xml version="1.0"?>
<soap:Envelope xmlns:soap="urn:soap" xmlns="urn:msg" xmlns:x="urn:unused">
  <soap:Body>
    <Message id="m-7" soap:mustUnderstand="1">
      <Attachment kind="pdf"><Content>SGVsbG8=</Content></Attachment>
      <Attachment kind="txt"><Content>V29ybGQ=</Content></Attachment>
    </Message>
  </soap:Body>
</soap:Envelope>"#;

#[test]
fn several_results_are_a_line_each_and_one_has_nothing_added() {
    assert_eq!(
        ran("//Attachment/Content/text()", ENVELOPE).expect("ran"),
        "SGVsbG8=\nV29ybGQ="
    );
    assert_eq!(
        ran("//Attachment[@kind='pdf']/Content/text()", ENVELOPE).expect("ran"),
        "SGVsbG8="
    );
    assert_eq!(
        ran("//Attachment/@kind", ENVELOPE).expect("ran"),
        "pdf\ntxt"
    );
    assert_eq!(ran("count(//Attachment)", ENVELOPE).expect("ran"), "2");
    assert_eq!(ran("boolean(//Message)", ENVELOPE).expect("ran"), "true");
    assert_eq!(ran("string(//Message/@id)", ENVELOPE).expect("ran"), "m-7");
}

#[tokio::test]
async fn a_base64_value_and_then_base64_decode_give_the_attachment_byte_for_byte() {
    use base64::Engine as _;
    let attachment: Vec<u8> = (0u8..=255).chain(*b"%PDF").collect();
    let encoded = base64::engine::general_purpose::STANDARD.encode(&attachment);
    let file = format!(
        "<Envelope xmlns=\"urn:msg\"><Attachment><Content>{encoded}</Content></Attachment></Envelope>"
    );
    let ran = super::super::run_bytes(
        &[
            PipeStep::Xpath {
                expression: "//Attachment/Content/text()".to_owned(),
            },
            PipeStep::Base64Decode,
        ],
        file.into_bytes(),
        "inbox/message.xml",
        super::super::Limits::default(),
    )
    .await;
    let super::super::PipeRun::Done { name, output } = ran else {
        panic!("the chain ran: {ran:?}");
    };
    let super::super::PipeOutput::Bytes { base64, .. } = output else {
        panic!("bytes: {output:?}");
    };
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(base64)
        .expect("base64");
    assert_eq!(bytes, attachment);
    // What XPath gave is no longer XML, so it goes by no XML name.
    assert_eq!(name, "inbox/message");
}

#[tokio::test]
async fn an_element_goes_by_an_xml_name_and_text_by_none() {
    let named = |expression: &str| {
        let steps = [PipeStep::Xpath {
            expression: expression.to_owned(),
        }];
        async move {
            match super::super::run_bytes(
                &steps,
                ENVELOPE.as_bytes().to_vec(),
                "m/in.xml",
                super::super::Limits::default(),
            )
            .await
            {
                super::super::PipeRun::Done { name, .. } => name,
                other => panic!("ran: {other:?}"),
            }
        }
    };
    assert_eq!(named("//Message").await, "m/in.xml");
    assert_eq!(named("//Message/@id").await, "m/in");
}

#[test]
fn an_element_comes_out_as_written_with_the_declarations_from_above_that_it_needs() {
    let message = ran("//Message", ENVELOPE).expect("ran");
    assert_eq!(
        message,
        "<Message xmlns=\"urn:msg\" xmlns:soap=\"urn:soap\" id=\"m-7\" soap:mustUnderstand=\"1\">\n      \
         <Attachment kind=\"pdf\"><Content>SGVsbG8=</Content></Attachment>\n      \
         <Attachment kind=\"txt\"><Content>V29ybGQ=</Content></Attachment>\n    </Message>"
    );
    // It parses on its own, and its names stand in the namespaces they stood in.
    let stop = AtomicBool::new(false);
    let alone = read(&message, &stop).expect("the element reads on its own");
    let ask = |xpath: &str| match answer(&alone, &compile(xpath).expect("reads"), 1_000_000, &stop)
    {
        Ok(Value::Str(s)) => s,
        other => panic!("{xpath}: {other:?}"),
    };
    assert_eq!(ask("namespace-uri(/*)"), "urn:msg");
    assert_eq!(ask("namespace-uri(//Content)"), "urn:msg");
    assert_eq!(ask("namespace-uri(/*/@soap:mustUnderstand)"), "urn:soap");

    // A prefix only an element further down uses, and one the element declares itself, are not declared again.
    let body = ran("/soap:Envelope/soap:Body", ENVELOPE).expect("ran");
    assert!(
        body.starts_with("<soap:Body xmlns:soap=\"urn:soap\" xmlns=\"urn:msg\">"),
        "{body}"
    );
    assert!(!body.contains("urn:unused"), "{body}");
    let own = ran("/*", ENVELOPE).expect("ran");
    assert!(
        own.starts_with("<soap:Envelope xmlns:soap=\"urn:soap\" xmlns=\"urn:msg\" xmlns:x"),
        "{own}"
    );
    // No default namespace above: none is declared.
    assert_eq!(
        ran("//b", "<a><b x='1'>t</b></a>").expect("ran"),
        "<b x='1'>t</b>"
    );
}

#[test]
fn no_result_a_bad_expression_and_a_file_that_is_not_xml_each_say_which() {
    let none = ran("//Invoice", ENVELOPE).expect_err("no node");
    assert!(
        none.starts_with("nothing in the document answers //Invoice"),
        "{none}"
    );
    let empty = ran("string(//Missing)", ENVELOPE).expect_err("an empty answer");
    assert!(
        empty.contains("is empty, so there is nothing to hand on"),
        "{empty}"
    );
    let empty_attr = ran("//b/@x", "<a><b x=''/></a>").expect_err("an empty value");
    assert!(empty_attr.contains("is empty"), "{empty_attr}");

    let bad = ran("//Attachment[@kind='pdf'", ENVELOPE).expect_err("a bad expression");
    assert_eq!(
        bad,
        "the expression does not read as XPath 1.0, at character 25: A ] is missing: what opens at character 13 is not closed."
    );
    let bad = ran("ends-with(//Attachment, 'x')", ENVELOPE).expect_err("XPath 2.0");
    assert!(bad.starts_with("the expression does not read as XPath 1.0, at character 1: XPath 1.0 has no ends-with()."), "{bad}");

    let broken = ran("//a", "<a>\n  <b>\n</a>").expect_err("not XML");
    assert_eq!(
        broken,
        "the input is not XML: `</a>` closes nothing open here: `<b>` is open. (line 3)"
    );
    let json = ran("//a", "{\"a\": 1}").expect_err("JSON");
    assert!(
        json.starts_with("the input is not XML: Text stands before the first element."),
        "{json}"
    );
    let binary = ran("//a", "\u{0}").expect_err("bytes");
    assert!(binary.starts_with("the input is not XML"), "{binary}");
    let stop = AtomicBool::new(false);
    let latin1 = steps::run(
        &PipeStep::Xpath {
            expression: "//a".to_owned(),
        },
        b"<a>M\xfcller</a>",
        1024,
        &stop,
    );
    assert!(matches!(latin1, Err(steps::Failure::Error(said)) if said.contains("not UTF-8")));
}

#[test]
fn nested_entities_never_expand_and_an_external_one_is_never_read() {
    let mut laughs =
        String::from("<?xml version=\"1.0\"?>\n<!DOCTYPE lolz [\n <!ENTITY lol \"lol\">\n");
    for k in 1..=9 {
        let prev = if k == 1 {
            "lol".to_owned()
        } else {
            format!("lol{}", k - 1)
        };
        laughs.push_str(&format!(
            " <!ENTITY lol{k} \"{}\">\n",
            format!("&{prev};").repeat(10)
        ));
    }
    laughs.push_str(" <!ENTITY secret SYSTEM \"file:///etc/passwd\">\n]>\n<lolz><a>&lol9;</a><b>&secret;</b></lolz>");
    let started = Instant::now();
    assert_eq!(ran("string(//a)", &laughs).expect("ran"), "&lol9;");
    assert_eq!(ran("//b/text()", &laughs).expect("ran"), "&secret;");
    assert_eq!(ran("string-length(/lolz)", &laughs).expect("ran"), "14");
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "{:?}",
        started.elapsed()
    );
}

#[test]
fn an_expression_that_looks_at_too_much_is_stopped_at_the_field_s_budget() {
    let mut big = String::from("<r>");
    for i in 0..3000 {
        big.push_str(&format!("<i n=\"{i}\">{i}</i>"));
    }
    big.push_str("</r>");
    let started = Instant::now();
    let said = ran("//i[. = //i/@n][. != //i]", &big).expect_err("over the budget");
    assert_eq!(
        said,
        "Stopped: the query looked at more of the document than knobas lets one query look at."
    );
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "{:?}",
        started.elapsed()
    );
}

#[test]
fn the_worker_s_stop_flag_ends_a_query_that_runs_on() {
    let mut big = String::from("<r>");
    for i in 0..3000 {
        big.push_str(&format!("<i>{i}</i>"));
    }
    big.push_str("</r>");
    let stop = AtomicBool::new(true);
    let step = PipeStep::Xpath {
        expression: "//i[preceding-sibling::i]".to_owned(),
    };
    let ran = steps::run(&step, big.as_bytes(), 1024 * 1024, &stop);
    assert!(matches!(ran, Err(steps::Failure::Stopped)), "{ran:?}");
}

#[test]
fn every_element_of_a_deep_document_meets_the_cap_as_it_is_written() {
    // `//*` writes each element whole, so 20,000 nested elements of 140 KB
    // in all would come to 1.4 GB: the cap must refuse it as it grows.
    let deep = format!("{}{}", "<a>".repeat(20_000), "</a>".repeat(20_000));
    let stop = AtomicBool::new(false);
    let step = PipeStep::Xpath {
        expression: "//*".to_owned(),
    };
    let started = Instant::now();
    let ran = steps::run(&step, deep.as_bytes(), 1024 * 1024, &stop);
    assert!(matches!(ran, Err(steps::Failure::TooLarge)), "{ran:?}");
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "{:?}",
        started.elapsed()
    );
}

#[test]
fn the_worker_s_stop_flag_ends_the_reading_of_a_deep_document() {
    // Each of 40,000 levels declares a prefix, so each name's namespace is
    // looked up through every level above it: reading takes time that grows
    // with the depth, and the stop flag must end it as it reads.
    let deep = format!(
        "<p:r xmlns:p=\"urn:p\">{}{}</p:r>",
        "<p:a xmlns:x=\"urn:x\">".repeat(40_000),
        "</p:a>".repeat(40_000)
    );
    let stop = AtomicBool::new(true);
    let started = Instant::now();
    assert!(matches!(read(&deep, &stop), Err(Unread::Stopped)));
    assert!(
        started.elapsed() < Duration::from_millis(100),
        "{:?}",
        started.elapsed()
    );
}

#[test]
fn an_expression_nested_past_its_depth_is_refused_not_run() {
    let deep = format!("{}1{}", "(".repeat(5000), ")".repeat(5000));
    let said = ran(&deep, ENVELOPE).expect_err("too deep");
    assert!(said.contains("nests deeper than 64 levels"), "{said}");
    let fine = format!("{}1{}", "(".repeat(60), ")".repeat(60));
    assert_eq!(ran(&fine, ENVELOPE).expect("ran"), "1");
}
