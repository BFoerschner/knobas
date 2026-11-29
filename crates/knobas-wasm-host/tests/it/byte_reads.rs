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
