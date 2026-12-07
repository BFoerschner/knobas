//! A code host's files cross for the store and for *Everything* (#2680, spec
//! #2638): a component built against `knobas:adapter@1.8.0` writes one file
//! through `trees.read-blob`, or the whole tree at a commit as one archive
//! through `trees.read-archive`, into the host's `byte-sink` as it reads. The
//! host keeps the archive, unpacks it and hands the files the pass wants; the
//! component never holds it and gets no disk. A component built against 1.7.0
//! or earlier reads neither: the trait's defaults.

use std::collections::BTreeMap;

use knobas_source::{Source, SourceError};
use knobas_wasm_host::WasmAdapter;
use serde_json::json;

use crate::memory::{Listener, adapter, build, instance_as};

const REPO: &str = "quay:harbour/quay-ops";
const MAIN_SHA: &str = "4f1c2a9e0b7d3c5a8e6f1b2d4c7a9e0f3b5d8c1a";

/// The fixture's README on `main`, as its repository holds it.
const README: &str = "# Quay operations\n\nHow the harbour runs its quay cranes.\n\n![Quay crane 4](docs/crane-4.png)\n\nThe berth manual is [docs/berth-manual.pdf](docs/berth-manual.pdf).\n";

/// The fixture's PDF as it is on disk, not as the fixture says.
const BERTH_PDF: &[u8] = include_bytes!("../../../knobas-wasm-fixture/assets/berth-manual.pdf");

/// The fixture's code host on `listener`, with `config` added to its code
/// corpus.
fn code_host_on(
    listener: &Listener,
    adapter: &WasmAdapter,
    config: serde_json::Value,
) -> Box<dyn Source> {
    let mut all = json!({ "code": true, "rate_per_sec": 1000, "rate_burst": 1000 });
    for (key, value) in config.as_object().cloned().unwrap_or_default() {
        all[key] = value;
    }
    build(adapter, instance_as("quay", &listener.url, all, "tok-2680"))
}

/// The files `read_archive` handed, by path, those `wanted` lets through,
/// and the requests it answered.
async fn archive(
    source: &dyn Source,
    wanted: impl Fn(&str) -> bool + Sync,
) -> (Result<Option<u32>, SourceError>, BTreeMap<String, Vec<u8>>) {
    let mut got = BTreeMap::new();
    let mut each = |path: String, bytes: Vec<u8>| {
        got.insert(path, bytes);
    };
    let answer = source
        .read_archive(REPO, MAIN_SHA, &wanted, &mut each)
        .await;
    (answer, got)
}

/// The tree at a commit crosses as one archive: the host unpacks it and
/// hands each file the pass wants, by its path in the tree, and none it
/// refuses. One request, counted by the host.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_archive_hands_the_wanted_files_by_their_paths() {
    let listener = Listener::start().await;
    let source = code_host_on(&listener, &adapter(), json!({}));
    let (answer, got) = archive(source.as_ref(), |path| path != "docs/crane-4.png").await;
    assert_eq!(answer.expect("the archive crosses"), Some(1));
    assert_eq!(
        got.keys().map(String::as_str).collect::<Vec<_>>(),
        ["README.md", "docs/berth-manual.pdf"]
    );
    assert_eq!(got["README.md"], README.as_bytes());
    assert_eq!(got["docs/berth-manual.pdf"], BERTH_PDF);
    assert_eq!(listener.times(&format!("/archive/{MAIN_SHA}")), 1);
}

/// Bytes that are no archive fail the read as a protocol error naming the
/// adapter, and hand nothing.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn bytes_that_are_no_archive_fail_the_read() {
    let listener = Listener::start().await;
    let source = code_host_on(&listener, &adapter(), json!({ "archive": "broken" }));
    let (answer, got) = archive(source.as_ref(), |_| true).await;
    assert!(
        matches!(&answer, Err(SourceError::Protocol { message, .. }) if message.contains("archive")),
        "{answer:?}"
    );
    assert!(got.is_empty());
}
