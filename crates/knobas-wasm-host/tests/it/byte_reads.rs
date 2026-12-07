//! File bytes cross through a host-owned sink (#2672, spec #2638): a
//! component built against `knobas:adapter@1.8.0` writes a file's bytes into
//! `byte-sink` as it reads them and answers what they are and what they
//! stand at; the host collects them in its own memory and holds the cap. A
//! component built against 1.7.0 or earlier exports no byte read: it loads
//! and reads no bytes, the trait's default.

use knobas_source::instance::SourceInstance;
use knobas_source::view::FileBytes;
use knobas_source::{Source, SourceError};
use knobas_wasm_host::{WasmAdapter, load_fixture};
use serde_json::json;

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

// -- artifact and attachment bytes (#2673) -------------------------------------

use knobas_source::run::DownloadSink;
use knobas_source::view::ATTACHMENT_CAP;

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
