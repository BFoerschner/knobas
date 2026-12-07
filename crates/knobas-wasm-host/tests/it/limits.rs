//! Every call has a deadline and a memory cap (ADR-0028, #1204), at the SPI:
//! a fixture that passes one fails its call naming the limit, and a source
//! beside it is not held up.

use knobas_source::contract::VecSink;
use knobas_source::instance::SourceInstance;
use knobas_source::{Source, SourceError};
use knobas_wasm_host::limits::Limits;
use knobas_wasm_host::load_fixture;
use knobas_wasm_host::manifest::{Manifest, Refusal};

fn source(id: &str, fault: &str, limits: Limits) -> Box<dyn Source> {
    let instance = SourceInstance {
        id: id.to_owned(),
        kind: "wasm-fixture".to_owned(),
        display_name: "Harbour surveys".to_owned(),
        base_url: "https://surveys.example".to_owned(),
        auth: None,
        secret: None,
        account: None,
        config: serde_json::json!({ "fault": fault }),
    };
    match load_fixture().with_limits(limits).build(instance) {
        Ok(source) => source,
        Err(e) => panic!("the fixture must build: {e:?}"),
    }
}

fn protocol_message(answer: Result<String, SourceError>) -> String {
    match answer {
        Err(SourceError::Protocol { message, .. }) => message,
        other => panic!("expected a protocol error naming the limit, got {other:?}"),
    }
}

#[tokio::test]
async fn a_fixture_that_allocates_past_its_cap_is_stopped_naming_it() {
    let limits = Limits {
        memory_mib: 16,
        ..Limits::default()
    };
    let hog = source("hog", "hog", limits);
    let answer = hog.sync(None, &mut VecSink(Vec::new())).await;
    assert_eq!(
        protocol_message(answer),
        "the external adapter \"wasm-fixture\" was stopped at its memory cap of 16 MiB"
    );
}

fn manifest_with(limits: serde_json::Value) -> Result<Manifest, Refusal> {
    Manifest::parse(
        &serde_json::json!({
            "adapter_kind": "wasm-fixture",
            "adapter_version": "0.1.0",
            "interface_version": "1.0.0",
            "artifact": { "file": "fixture.wasm", "sha256": "0".repeat(64) },
            "limits": limits,
        })
        .to_string(),
    )
}

#[test]
fn a_manifest_asking_above_the_host_maximum_is_refused() {
    for (asked, says) in [
        (
            serde_json::json!({ "deadline_secs": 3_601 }),
            "limits.deadline_secs 3601 is outside what this knobas allows (1 to 3600)",
        ),
        (
            serde_json::json!({ "memory_mib": 1_025 }),
            "limits.memory_mib 1025 is outside what this knobas allows (1 to 1024)",
        ),
        (
            serde_json::json!({ "deadline_secs": 0 }),
            "limits.deadline_secs 0 is outside",
        ),
    ] {
        let refused = manifest_with(asked.clone()).err().map(|e| e.to_string());
        assert!(
            refused.as_deref().is_some_and(|m| m
                .starts_with("the manifest's limits are refused: ")
                && m.contains(says)),
            "{asked}: {refused:?}"
        );
    }
}

/// A host log line: the source it names and its message.
pub(crate) type Line = (String, String);

/// Every log line the host wrote for a source in this binary, through a
/// subscriber set once (a call may run on a thread of its own).
pub(crate) fn logged() -> &'static std::sync::Mutex<Vec<Line>> {
    use tracing_subscriber::layer::SubscriberExt as _;

    struct Catch;
    #[derive(Default)]
    struct Fields {
        source: Option<String>,
        message: String,
        /// Every other field, ` name=value` each: an error a line carries
        /// beside its message (#2662).
        rest: String,
    }
    impl tracing::field::Visit for Fields {
        fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
            if field.name() == "source" {
                self.source = Some(value.to_owned());
            } else {
                self.rest.push_str(&format!(" {}={value}", field.name()));
            }
        }
        fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
            match field.name() {
                "message" => self.message = format!("{value:?}"),
                "source" => self.source = Some(format!("{value:?}")),
                name => self.rest.push_str(&format!(" {name}={value:?}")),
            }
        }
    }
    impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for Catch {
        fn on_event(
            &self,
            event: &tracing::Event<'_>,
            _: tracing_subscriber::layer::Context<'_, S>,
        ) {
            let mut fields = Fields::default();
            event.record(&mut fields);
            if let Some(source) = fields.source {
                LINES
                    .lock()
                    .unwrap()
                    .push((source, fields.message + &fields.rest));
            }
        }
    }
    static LINES: std::sync::Mutex<Vec<Line>> = std::sync::Mutex::new(Vec::new());
    static SET: std::sync::Once = std::sync::Once::new();
    SET.call_once(|| {
        tracing::subscriber::set_global_default(tracing_subscriber::registry().with(Catch))
            .expect("no other subscriber in this binary");
    });
    &LINES
}
