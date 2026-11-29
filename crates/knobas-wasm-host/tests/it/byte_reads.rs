//! File bytes cross through a host-owned sink (#2672, spec #2638): a
//! component built against `knobas:adapter@1.8.0` writes a file's bytes into
//! `byte-sink` as it reads them and answers what they are and what they
//! stand at; the host collects them in its own memory and holds the cap. A
//! component built against 1.7.0 or earlier exports no byte read: it loads
//! and reads no bytes, the trait's default.

use knobas_source::instance::SourceInstance;
use knobas_source::view::{BYTES_CAP, FileBytes, Standing};
use knobas_source::{Source, SourceError};
use knobas_wasm_host::limits::Limits;
use knobas_wasm_host::{WasmAdapter, load_fixture};
use serde_json::json;

const REPO: &str = "quay:harbour/quay-ops";
const MAIN_SHA: &str = "4f1c2a9e0b7d3c5a8e6f1b2d4c7a9e0f3b5d8c1a";

/// The fixture's PNG and PDF as they are on disk, not as the fixture says.
const CRANE_PNG: &[u8] = include_bytes!("../../../knobas-wasm-fixture/assets/crane-4.png");
const BERTH_PDF: &[u8] = include_bytes!("../../../knobas-wasm-fixture/assets/berth-manual.pdf");

fn instance(config: serde_json::Value) -> SourceInstance {
    SourceInstance {
        id: "quay".to_owned(),
        kind: "wasm-fixture".to_owned(),
        display_name: "Quay code".to_owned(),
        base_url: String::new(),
        auth: None,
        secret: None,
        account: None,
        config,
    }
}

fn code_host(adapter: &WasmAdapter, config: serde_json::Value) -> Box<dyn Source> {
    adapter.build(instance(config)).expect("the fixture builds")
}

/// The README's image and the manual it links cross whole, through the
/// `Source` object: at a full sha the answer says it is fixed, at the
/// repository's own branch that it moves. Asked before the read, the
/// standing says nothing.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_readme_s_image_and_its_pdf_cross_as_their_bytes() {
    let source = code_host(&load_fixture(), json!({ "code": true }));
    let png = source
        .file_bytes_with_standing(REPO, "docs/crane-4.png", Some(MAIN_SHA), BYTES_CAP)
        .await
        .expect("the read crosses");
    assert_eq!(png.answer, Some(FileBytes::Read(CRANE_PNG.to_vec())));
    assert!(CRANE_PNG.starts_with(b"\x89PNG\r\n\x1a\n"));
    assert_eq!(png.standing, Some(Standing::Fixed));

    let pdf = source
        .file_bytes_with_standing(REPO, "docs/berth-manual.pdf", None, BYTES_CAP)
        .await
        .expect("the read crosses");
    assert_eq!(pdf.answer, Some(FileBytes::Read(BERTH_PDF.to_vec())));
    assert!(BERTH_PDF.starts_with(b"%PDF-"));
    assert_eq!(pdf.standing, Some(Standing::Moving), "at a branch");

    assert_eq!(
        source
            .file_bytes(REPO, "docs/crane-4.png", Some(MAIN_SHA), BYTES_CAP)
            .await
            .expect("the read crosses"),
        png.answer,
        "the answer without its standing"
    );
    assert_eq!(
        source.bytes_standing(REPO, "docs/crane-4.png", Some(MAIN_SHA)),
        Standing::Live,
        "no guest call runs before the read: the standing comes with the answer"
    );
}

/// A file the source says is longer than the cap is too large with its
/// size, and none of it crosses.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_file_longer_than_the_cap_is_too_large_with_its_size() {
    let source = code_host(&load_fixture(), json!({ "code": true }));
    let answer = source
        .file_bytes(REPO, "docs/crane-4.png", Some(MAIN_SHA), 100)
        .await
        .expect("an answer, not an error");
    assert_eq!(
        answer,
        Some(FileBytes::TooLarge {
            size: CRANE_PNG.len() as u64
        })
    );
}

/// 64 MiB streamed with no size through a component capped at 16 MiB: the
/// host's sink stops it at the cap and answers too large, and the component
/// is not stopped for its memory, since it never holds the file.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_file_streamed_past_the_cap_is_too_large_and_the_component_is_not_stopped() {
    let adapter = load_fixture().with_limits(Limits {
        memory_mib: 16,
        ..Limits::default()
    });
    let source = code_host(&adapter, json!({ "code": true, "large_file_mib": 64 }));
    let answer = source
        .file_bytes(REPO, "docs/hull-scan.bin", Some(MAIN_SHA), BYTES_CAP)
        .await;
    match answer {
        Ok(Some(FileBytes::TooLarge { size })) => assert!(size > BYTES_CAP, "{size}"),
        other => panic!("too large, not {other:?}"),
    }
    let under = source
        .file_bytes(REPO, "docs/hull-scan.bin", Some(MAIN_SHA), 128 << 20)
        .await;
    assert!(
        matches!(&under, Ok(Some(FileBytes::Read(bytes))) if bytes.len() == 64 << 20),
        "under a larger cap the whole file crosses, past the component's own memory"
    );
}

/// A repository's archive opened in the JAR view is read through the file
/// bytes at the view's cap, 1 GiB (`knobas_app::archive::ARCHIVE_CAP`,
/// #2680): 64 MiB streamed through a component capped at 16 MiB crosses
/// whole, so the component never held it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_read_at_the_archive_cap_streams_past_the_component_s_memory() {
    let adapter = load_fixture().with_limits(Limits {
        memory_mib: 16,
        ..Limits::default()
    });
    let source = code_host(&adapter, json!({ "code": true, "large_file_mib": 64 }));
    let read = source
        .file_bytes(REPO, "docs/hull-scan.bin", Some(MAIN_SHA), 1 << 30)
        .await;
    match read {
        Ok(Some(FileBytes::Read(bytes))) => {
            assert_eq!(bytes.len(), 64 << 20);
            assert!(bytes.iter().all(|b| *b == b'h'));
        }
        other => panic!("the whole file, not {:?}", other.map(|r| r.map(|_| ()))),
    }
}

/// A path that is no file at that commit is the source's 404, as a forge's
/// raw read answers it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_path_that_is_no_file_is_a_404() {
    let source = code_host(&load_fixture(), json!({ "code": true }));
    let answer = source
        .file_bytes(REPO, "telemetry/crane.toml", Some(MAIN_SHA), BYTES_CAP)
        .await;
    assert!(
        matches!(
            answer,
            Err(SourceError::Protocol {
                status: Some(404),
                ..
            })
        ),
        "{answer:?}"
    );
}

/// A component built against any frozen world exports no byte read: it
/// loads, and reads no bytes with no standing, the trait's default.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn older_components_load_and_read_no_bytes() {
    for path in [
        knobas_wasm_host::fixture_component_v1_0(),
        knobas_wasm_host::fixture_component_v1_3(),
        knobas_wasm_host::fixture_component_v1_5(),
        knobas_wasm_host::fixture_component_v1_6(),
        knobas_wasm_host::fixture_component_v1_7(),
    ] {
        let old = WasmAdapter::load(&path).expect("an older 1.x loads");
        let source = code_host(&old, json!({}));
        let answer = source
            .file_bytes_with_standing(REPO, "docs/crane-4.png", Some(MAIN_SHA), BYTES_CAP)
            .await
            .expect("the default answers");
        assert_eq!(answer.answer, None, "{}", path.display());
        assert_eq!(answer.standing, None, "{}", path.display());
    }
}

// -- artifact and attachment bytes (#2673) -------------------------------------

use knobas_source::run::{DownloadSink, DownloadTarget};
use knobas_source::view::ATTACHMENT_CAP;

const RUN: &str = "quay:run-1";
const TICKET: &str = "quay:BERTH-1";
/// The ticket's attachments, as the fixture emits their addresses with no
/// base URL: ids it resolves itself.
const TICKET_PNG: &str = "attachments/BERTH-1/crane-4.png";
const TICKET_PDF: &str = "attachments/BERTH-1/berth-manual.pdf";

/// A download sink that keeps what it is given.
#[derive(Default)]
struct Kept {
    name: Option<String>,
    bytes: Vec<u8>,
}

#[async_trait::async_trait]
impl DownloadSink for Kept {
    async fn start(&mut self, file_name: &str) -> Result<(), SourceError> {
        self.name = Some(file_name.to_owned());
        Ok(())
    }
    async fn write(&mut self, bytes: &[u8]) -> Result<(), SourceError> {
        self.bytes.extend_from_slice(bytes);
        Ok(())
    }
}

/// A run's image artifact crosses whole through the sink, where a source
/// without the read answered nothing and the viewer said *No preview*; past
/// the cap it is too large with its size, and a path that is no artifact
/// file is the component's error.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_run_s_image_artifact_crosses_as_its_bytes() {
    let source = code_host(&load_fixture(), json!({}));
    assert_eq!(
        source
            .artifact_bytes(RUN, "crane-4.png", ATTACHMENT_CAP)
            .await
            .expect("the read crosses"),
        Some(FileBytes::Read(CRANE_PNG.to_vec()))
    );
    assert_eq!(
        source
            .artifact_bytes(RUN, "crane-4.png", 100)
            .await
            .unwrap(),
        Some(FileBytes::TooLarge {
            size: CRANE_PNG.len() as u64
        })
    );
    assert!(matches!(
        source
            .artifact_bytes(RUN, "no-such.png", ATTACHMENT_CAP)
            .await,
        Err(SourceError::Protocol { .. })
    ));
}

/// A ticket's attachment previews through the sink and saves through the
/// download target's attachment: the image whole, the manual streamed to
/// the file under the name the mirror lists.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_ticket_s_attachment_previews_and_saves() {
    let source = code_host(&load_fixture(), json!({ "tickets": true }));
    assert_eq!(
        source
            .attachment_bytes(TICKET, TICKET_PNG, ATTACHMENT_CAP)
            .await
            .expect("the read crosses"),
        Some(FileBytes::Read(CRANE_PNG.to_vec()))
    );
    let mut kept = Kept::default();
    assert!(
        source
            .download_attachment(TICKET, TICKET_PDF, "berth-manual.pdf", &mut kept)
            .await
            .expect("the download crosses")
    );
    assert_eq!(kept.name.as_deref(), Some("berth-manual.pdf"));
    assert_eq!(kept.bytes, BERTH_PDF);
}

/// An attachment address on a host the manifest does not declare, or of a
/// scheme that is no http(s), is refused by the host before the component
/// is called: nothing reaches the instance, nor the other host.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_attachment_address_outside_the_allowed_hosts_is_refused_unsent() {
    let (url, asked) = counting_instance().await;
    let address = url.trim_start_matches("http://").to_owned();
    let adapter = load_fixture().with_hosts(vec![
        knobas_wasm_host::allow::HostPattern::parse(&address).unwrap(),
    ]);
    let source = adapter
        .build(SourceInstance {
            base_url: url.clone(),
            ..instance(json!({ "tickets": true }))
        })
        .expect("the fixture builds");
    for foreign in [
        "https://elsewhere.example/attachments/BERTH-1/crane-4.png",
        "file:///etc/passwd",
        "//elsewhere.example/attachments/BERTH-1/crane-4.png",
    ] {
        let read = source
            .attachment_bytes(TICKET, foreign, ATTACHMENT_CAP)
            .await;
        assert!(
            matches!(&read, Err(SourceError::Protocol { status: None, message }) if message.contains("not on a host")),
            "{foreign}: {read:?}"
        );
        let mut kept = Kept::default();
        let saved = source
            .download_attachment(TICKET, foreign, "crane-4.png", &mut kept)
            .await;
        assert!(
            matches!(&saved, Err(SourceError::Protocol { status: None, .. })),
            "{foreign}: {saved:?}"
        );
        assert!(kept.name.is_none());
    }
    assert!(asked().is_empty(), "nothing was sent: {:?}", asked());
    // One on the instance itself is read, from there.
    let own = format!("{url}/attachments/BERTH-1/crane-4.png");
    assert_eq!(
        source
            .attachment_bytes(TICKET, &own, ATTACHMENT_CAP)
            .await
            .expect("the read crosses"),
        Some(FileBytes::Read(CRANE_PNG.to_vec()))
    );
    assert_eq!(asked(), ["GET /attachments/BERTH-1/crane-4.png"]);
}

/// An attachment address with an account in it is refused, and the refusal
/// names it without the account: a component that put the source's own
/// secret in the address does not get it into the log or the health line
/// (the final review of #2638, finding 4).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_refused_attachment_address_carries_no_account_into_the_error() {
    const SECRET: &str = "tok-review-final-7d3e";
    let source = load_fixture()
        .build(SourceInstance {
            secret: Some(SECRET.to_owned()),
            ..instance(json!({ "tickets": true }))
        })
        .expect("the fixture builds");
    for address in [
        format!("https://berth:{SECRET}@elsewhere.example/attachments/BERTH-1/crane-4.png"),
        format!("https://{SECRET}@elsewhere.example/attachments/BERTH-1/crane-4.png"),
        format!("https://{SECRET}:x@elsewhere.example/attachments/BERTH-1/crane-4.png"),
    ] {
        let read = source
            .attachment_bytes(TICKET, &address, ATTACHMENT_CAP)
            .await;
        let mut kept = Kept::default();
        let saved = source
            .download_attachment(TICKET, &address, "crane-4.png", &mut kept)
            .await;
        for answer in [read.map(|_| ()), saved.map(|_| ())] {
            match answer {
                Err(SourceError::Protocol {
                    status: None,
                    message,
                }) => {
                    assert!(message.contains("not on a host"), "{message}");
                    assert!(!message.contains(SECRET), "{message}");
                    assert!(message.contains("elsewhere.example"), "{message}");
                }
                other => panic!("{address}: {other:?}"),
            }
        }
    }
}

/// A stand-in instance that answers every request `200` and records each as
/// `"METHOD /path"`.
async fn counting_instance() -> (String, impl Fn() -> Vec<String>) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let received: std::sync::Arc<std::sync::Mutex<Vec<String>>> = std::sync::Arc::default();
    let log = std::sync::Arc::clone(&received);
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let log = std::sync::Arc::clone(&log);
            tokio::spawn(async move {
                let mut buf = Vec::new();
                let mut chunk = [0u8; 1024];
                while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
                    match socket.read(&mut chunk).await {
                        Ok(0) | Err(_) => return,
                        Ok(n) => buf.extend_from_slice(&chunk[..n]),
                    }
                }
                let head = String::from_utf8_lossy(&buf).into_owned();
                let line: Vec<&str> = head.split_whitespace().take(2).collect();
                log.lock().unwrap().push(line.join(" "));
                let _ = socket
                    .write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\nok")
                    .await;
                let _ = socket.shutdown().await;
            });
        }
    });
    (url, move || received.lock().unwrap().clone())
}

/// A component built against any frozen world reads no artifact and no
/// attachment, the trait's defaults, and keeps its run downloads: the host
/// never hands it an attachment target.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn older_components_read_no_artifact_or_attachment_and_keep_their_downloads() {
    for path in [
        knobas_wasm_host::fixture_component_v1_3(),
        knobas_wasm_host::fixture_component_v1_5(),
        knobas_wasm_host::fixture_component_v1_6(),
        knobas_wasm_host::fixture_component_v1_7(),
    ] {
        let old = WasmAdapter::load(&path).expect("an older 1.x loads");
        let source = code_host(&old, json!({ "tickets": true }));
        let at = path.display();
        assert_eq!(
            source
                .artifact_bytes(RUN, "crane-4.png", ATTACHMENT_CAP)
                .await
                .unwrap(),
            None,
            "{at}"
        );
        assert_eq!(
            source
                .attachment_bytes(TICKET, TICKET_PNG, ATTACHMENT_CAP)
                .await
                .unwrap(),
            None,
            "{at}"
        );
        let mut kept = Kept::default();
        assert!(
            !source
                .download_attachment(TICKET, TICKET_PNG, "crane-4.png", &mut kept)
                .await
                .unwrap(),
            "{at}"
        );
        assert!(kept.name.is_none(), "{at}");
        let mut log = Kept::default();
        assert!(
            source
                .download(RUN, &DownloadTarget::Log, &mut log)
                .await
                .unwrap(),
            "{at} keeps its run downloads"
        );
        assert_eq!(log.name.as_deref(), Some("run-42.log"), "{at}");
    }
    // 1.0.0 has no downloads at all, and reads none of these either.
    let first = WasmAdapter::load(&knobas_wasm_host::fixture_component_v1_0()).unwrap();
    let source = code_host(&first, json!({}));
    assert_eq!(
        source
            .artifact_bytes(RUN, "crane-4.png", ATTACHMENT_CAP)
            .await
            .unwrap(),
        None
    );
    assert_eq!(
        source
            .attachment_bytes(TICKET, TICKET_PNG, ATTACHMENT_CAP)
            .await
            .unwrap(),
        None
    );
    let mut kept = Kept::default();
    assert!(
        !source
            .download_attachment(TICKET, TICKET_PNG, "crane-4.png", &mut kept)
            .await
            .unwrap()
    );
}
