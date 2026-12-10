//! A loose file across the WIT boundary (spec #2838, #2842, ADR-0069): a
//! transfer's *Messages* tab names its messages in a *file list* block, each
//! a loose file with its key, path, content type and size and none of its
//! bytes; the byte read hands the bytes over on a press, through the host's
//! sink. A component built against 1.12.0 names no loose file and reads
//! none.

use knobas_source::Source;
use knobas_source::page::PageAddress;
use knobas_source::view::{BYTES_CAP, Block, FileListEntry, LooseAt, LooseBytes};
use serde_json::json;

use crate::pages::yard;

const PAGE: &str = "wasm-fixture:survey-desk";

fn at_noon() -> serde_json::Value {
    json!({ "lanes": true, "now": "2026-12-01T12:00:00Z" })
}

/// Transfer `key`'s address with its *Messages* tab open.
fn messages_tab(key: &str) -> PageAddress {
    let mut address = PageAddress::new(PAGE, format!("transfer/{key}"));
    address.state.insert("tab".into(), vec!["messages".into()]);
    address
}

/// The key of a transfer the yard holds at noon: its table's first row.
async fn some_transfer(source: &dyn Source) -> String {
    let view = source
        .page_view(&PageAddress::new(PAGE, ""))
        .await
        .expect("the yard crosses")
        .expect("the fixture has the page");
    view.every_block()
        .into_iter()
        .find_map(|block| match block {
            Block::Table { rows, .. } => rows.first().map(|row| row.key.clone()),
            _ => None,
        })
        .expect("the yard holds a transfer at noon")
}

/// The file lists `address` answers, crossed typed, and the view's JSON.
async fn file_lists(
    source: &dyn Source,
    address: &PageAddress,
) -> (Vec<(String, Vec<FileListEntry>)>, String) {
    let view = source
        .page_view(address)
        .await
        .expect("the read crosses")
        .expect("the fixture has the page");
    let lists = view
        .every_block()
        .into_iter()
        .filter_map(|block| match block {
            Block::FileList { files, pick, .. } => Some((pick.clone(), files.clone())),
            _ => None,
        })
        .collect();
    (lists, serde_json::to_string(&view).expect("a view"))
}

/// A loose file as the test reads it: key, name, content type, size, and
/// whether it never changes.
type Shown<'a> = (&'a str, &'a str, Option<&'a str>, Option<u64>, bool);

/// The *Messages* tab crosses as one file list of the four messages, in the
/// order written, each a loose file with its key, path, content type, size
/// and a line under its name, picked by `message`; the view holds not a byte
/// of any message, and its head names the tab.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_transfer_s_messages_cross_as_loose_files_without_their_bytes() {
    let source = yard(&knobas_wasm_host::load_fixture(), at_noon());
    let key = some_transfer(source.as_ref()).await;
    let (lists, json) = file_lists(source.as_ref(), &messages_tab(&key)).await;
    let [(pick, files)] = lists.as_slice() else {
        panic!("one file list: {lists:?}");
    };
    assert_eq!(pick, "message");
    let shown: Vec<Shown> = files
        .iter()
        .map(|entry| {
            let f = &entry.file;
            let name = f.path.rsplit('/').next().unwrap_or_default();
            (
                f.key.as_str(),
                name,
                f.content_type.as_deref(),
                f.size,
                f.unchanging,
            )
        })
        .collect();
    let m = |n: u8| format!("{key}-m{n}");
    let (m1, m2, m3, m4, m5) = (m(1), m(2), m(3), m(4), m(5));
    assert_eq!(
        shown,
        [
            (
                m1.as_str(),
                "statusIn",
                Some("application/gzip"),
                Some(213),
                true
            ),
            (
                m2.as_str(),
                "ordersOut",
                Some("application/edifact"),
                Some(185),
                true
            ),
            (
                m3.as_str(),
                "invoiceOut",
                // Known only once its bytes were read (#2891).
                None,
                None,
                true
            ),
            (
                m4.as_str(),
                "desadvOut",
                Some("text/plain"),
                Some(121),
                // The one the yard marks as may-change (#2844).
                false
            ),
            (
                m5.as_str(),
                "statusIn",
                Some("application/gzip"),
                Some(210),
                true
            ),
        ]
    );
    assert!(
        files.iter().all(|entry| entry
            .line
            .as_deref()
            .is_some_and(|line| line.starts_with("Written by "))),
        "{files:?}"
    );
    for content in [
        "delivered",
        "Müller",
        "M\\u00fcller",
        "JVBERi0",
        "EDI_DC40",
        "INV-0042",
    ] {
        assert!(
            !json.contains(content),
            "the view carries {content:?}: {json}"
        );
    }
    let (_, overview) = file_lists(
        source.as_ref(),
        &PageAddress::new(PAGE, format!("transfer/{key}")),
    )
    .await;
    assert!(overview.contains(r#""name":"Messages""#), "{overview}");
}

/// A source that learns a message's content type and size from its bytes, as
/// the Orchestra adapter does (#2891), names them from the next view on: the
/// path stays the one it was, with no ending, and no other message moves.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_content_type_learned_from_the_read_is_named_by_the_next_view() {
    let source = yard(&knobas_wasm_host::load_fixture(), at_noon());
    let key = some_transfer(source.as_ref()).await;
    let tab = messages_tab(&key);
    let files = async || {
        let (lists, _) = file_lists(source.as_ref(), &tab).await;
        let [(_, files)] = lists.as_slice() else {
            panic!("one file list: {lists:?}");
        };
        files
            .iter()
            .map(|entry| entry.file.clone())
            .collect::<Vec<_>>()
    };
    let before = files().await;
    assert_eq!((&before[2].content_type, before[2].size), (&None, None));
    source
        .loose_bytes(&LooseAt::Page(tab.clone()), &before[2].key, None, 1 << 20)
        .await
        .expect("the byte read runs")
        .expect("the fixture reads loose files");
    let mut named = before;
    named[2].content_type = Some("application/xml".into());
    named[2].size = Some(710);
    assert_eq!(files().await, named);
    assert!(named[2].path.ends_with("/invoiceOut"), "{:?}", named[2]);
}

/// A message written again (#2848) crosses with the key of the one it
/// follows: the fifth is the gzip variable written a second time, at the
/// first one's path, and no other message follows one.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_message_written_again_crosses_with_the_one_it_follows() {
    let source = yard(&knobas_wasm_host::load_fixture(), at_noon());
    let key = some_transfer(source.as_ref()).await;
    let (lists, json) = file_lists(source.as_ref(), &messages_tab(&key)).await;
    let [(_, files)] = lists.as_slice() else {
        panic!("one file list: {lists:?}");
    };
    let follows: Vec<(&str, Option<&str>)> = files
        .iter()
        .map(|entry| (entry.file.key.as_str(), entry.file.follows.as_deref()))
        .collect();
    let m = |n: u8| format!("{key}-m{n}");
    assert_eq!(
        follows,
        [
            (m(1).as_str(), None),
            (m(2).as_str(), None),
            (m(3).as_str(), None),
            (m(4).as_str(), None),
            (m(5).as_str(), Some(m(1).as_str())),
        ]
    );
    assert_eq!(files[4].file.path, files[0].file.path);
    assert!(
        json.contains(&format!(r#""follows":"{}""#, m(1))),
        "the field crosses as `follows`: {json}"
    );
    let at = LooseAt::Page(messages_tab(&key));
    let mut read = Vec::new();
    for n in [1, 5] {
        match source
            .loose_bytes(&at, &m(n), None, BYTES_CAP)
            .await
            .expect("the read crosses")
        {
            Some(LooseBytes::Read(bytes)) => read.push(bytes),
            other => panic!("message {n}'s bytes: {other:?}"),
        }
    }
    assert_eq!(read[1][..2], [0x1f, 0x8b], "gzip's magic");
    assert_ne!(read[0], read[1], "written again, otherwise");
}

/// The byte read answers a message's bytes as written: the gzip one is 213
/// bytes of gzip, the EDIFACT one ISO 8859-1 with its `ü` a single byte.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_byte_read_answers_a_message_s_bytes() {
    let source = yard(&knobas_wasm_host::load_fixture(), at_noon());
    let key = some_transfer(source.as_ref()).await;
    let at = LooseAt::Page(messages_tab(&key));
    let read = |n: u8| {
        let (source, at, key) = (&source, &at, &key);
        async move {
            match source
                .loose_bytes(at, &format!("{key}-m{n}"), None, BYTES_CAP)
                .await
                .expect("the read crosses")
            {
                Some(LooseBytes::Read(bytes)) => bytes,
                other => panic!("message {n}'s bytes: {other:?}"),
            }
        }
    };
    let gzip = read(1).await;
    assert_eq!(gzip.len(), 213);
    assert_eq!(gzip[..2], [0x1f, 0x8b], "gzip's magic");
    let edi = read(2).await;
    assert!(edi.windows(6).any(|w| w == b"M\xfcller"), "ISO 8859-1's ü");
    assert!(std::str::from_utf8(&edi).is_err(), "not UTF-8");
    assert!(read(3).await.starts_with(b"<invoice "));
}

/// The host holds the cap: a read past it keeps nothing and says the file
/// is too large, the fixture's own word on its size.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_byte_read_past_its_cap_keeps_nothing() {
    let source = yard(&knobas_wasm_host::load_fixture(), at_noon());
    let key = some_transfer(source.as_ref()).await;
    let read = source
        .loose_bytes(
            &LooseAt::Page(messages_tab(&key)),
            &format!("{key}-m3"),
            None,
            100,
        )
        .await
        .expect("the read crosses");
    assert_eq!(read, Some(LooseBytes::TooLarge { size: Some(710) }));
}

/// A key the view did not name, or an `at` whose view names no loose file,
/// is the adapter's refusal, an error.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_key_no_view_named_fails_the_read() {
    let source = yard(&knobas_wasm_host::load_fixture(), at_noon());
    let key = some_transfer(source.as_ref()).await;
    let error = source
        .loose_bytes(
            &LooseAt::Page(messages_tab(&key)),
            "elsewhere-m1",
            None,
            BYTES_CAP,
        )
        .await
        .expect_err("no such message");
    assert!(error.to_string().contains("wrote no message"), "{error}");
    // Nor does a view that names no loose file: an item's detail, the yard's
    // first address. Each is a refusal, never "reads no loose files".
    for at in [
        LooseAt::Item(format!("yard:{key}")),
        LooseAt::Page(PageAddress::new(PAGE, "")),
    ] {
        let error = source
            .loose_bytes(&at, &format!("{key}-m1"), None, BYTES_CAP)
            .await
            .expect_err("no view of it names a loose file");
        assert!(
            error.to_string().contains("names a loose file"),
            "{at:?}: {error}"
        );
    }
}

/// A component built against 1.12.0 has no *Messages* tab, names no loose
/// file on the same address, and reads none: the trait's default.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_1_12_component_names_no_loose_file_and_reads_none() {
    let older = yard(
        &knobas_wasm_host::load_fixture_at(&knobas_wasm_host::fixture_component_v1_12()),
        at_noon(),
    );
    let key = some_transfer(older.as_ref()).await;
    let (lists, json) = file_lists(older.as_ref(), &messages_tab(&key)).await;
    assert!(lists.is_empty(), "{lists:?}");
    assert!(!json.contains("Messages"), "{json}");
    let read = older
        .loose_bytes(
            &LooseAt::Page(messages_tab(&key)),
            &format!("{key}-m1"),
            None,
            BYTES_CAP,
        )
        .await
        .expect("the default answers");
    assert_eq!(read, None);
}

/// A failed transfer's three more messages (#2843) cross as the byte read's
/// other outcomes: one past the yard's own limit is too large with its
/// size, below knobas' cap; one gone and never kept is no longer there; and
/// the one the yard kept as an item of its `message` kind, named by the
/// loose file, is answered from the payload the sync emitted for that item,
/// with when it was kept, and is no longer there handed none.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_failed_transfer_s_messages_answer_too_large_gone_and_kept() {
    let source = yard(&knobas_wasm_host::load_fixture(), at_noon());
    let mut sink = knobas_source::contract::VecSink(Vec::new());
    source.sync(None, &mut sink).await.expect("the yard syncs");
    let failed = sink
        .0
        .iter()
        .find(|item| item.kind == "transfer" && item.payload["state"] == "failed")
        .expect("the yard holds a failed transfer at noon")
        .entity
        .key
        .clone();
    let (lists, _) = file_lists(source.as_ref(), &messages_tab(&failed)).await;
    let [(_, files)] = lists.as_slice() else {
        panic!("one file list: {lists:?}");
    };
    let kept_file = files
        .iter()
        .find(|entry| entry.file.key == format!("{failed}-kept"))
        .expect("the kept message is listed")
        .file
        .clone();
    let item = kept_file.item.clone().expect("it names its item");
    assert_eq!(item.kind, "message");
    let synced = sink
        .0
        .iter()
        .find(|i| i.kind == item.kind && i.entity.key == item.key)
        .expect("the sync emits the item the loose file names");
    assert!(
        source
            .descriptor()
            .entity_kinds
            .iter()
            .any(|k| k.id == "message"),
        "the kind is declared"
    );

    let at = LooseAt::Page(messages_tab(&failed));
    let read = |key: String, payload: Option<serde_json::Value>| {
        let (source, at) = (&source, &at);
        async move {
            source
                .loose_bytes(at, &key, payload.as_ref(), BYTES_CAP)
                .await
                .expect("the read crosses")
        }
    };
    assert_eq!(
        read(format!("{failed}-big"), None).await,
        Some(LooseBytes::TooLarge {
            size: Some(3 * 1024 * 1024)
        })
    );
    assert_eq!(
        read(format!("{failed}-gone"), None).await,
        Some(LooseBytes::Gone)
    );
    assert_eq!(
        read(format!("{failed}-kept"), None).await,
        Some(LooseBytes::Gone)
    );
    match read(format!("{failed}-kept"), Some(synced.payload.clone())).await {
        Some(LooseBytes::Kept { bytes, at }) => {
            assert_eq!(Some(bytes.len() as u64), kept_file.size);
            assert!(bytes.starts_with(b"<?xml"), "{bytes:?}");
            assert_eq!(Some(at.as_str()), synced.payload["kept_at"].as_str());
            assert!(chrono::DateTime::parse_from_rfc3339(&at).is_ok(), "{at}");
        }
        other => panic!("kept: {other:?}"),
    }
}

/// The guide's section on loose files quotes the fixture's own code
/// (#2852): each Rust block in it is one fixture file's text, line for line
/// and in its order (indentation aside), where a line `// …` stands for
/// lines left out. So the example compiles with the fixture and cannot drift
/// from it. Every code block of the section is Rust, so none escapes the
/// check, and every piece between two `// …` holds a word, so none matches
/// on a lone brace.
#[test]
fn the_guide_s_loose_file_example_is_the_fixture_s_own_code() {
    const GUIDE: &str = include_str!("../../../../docs/adapters/pages.md");
    const FIXTURE: [(&str, &str); 2] = [
        (
            "messages.rs",
            include_str!("../../../knobas-wasm-fixture/src/messages.rs"),
        ),
        (
            "lib.rs",
            include_str!("../../../knobas-wasm-fixture/src/lib.rs"),
        ),
    ];
    let section = GUIDE
        .split("\n## ")
        .find(|part| part.starts_with("Loose files\n"))
        .expect("pages.md has a section `## Loose files`");
    let blocks: Vec<&str> = section
        .split("```rust\n")
        .skip(1)
        .map(|rest| rest.split("\n```").next().unwrap_or_default())
        .collect();
    let fences = section
        .lines()
        .filter(|line| line.trim_start().starts_with("```"))
        .count();
    assert_eq!(
        fences,
        2 * blocks.len(),
        "every code block of the section is a ```rust block the test reads"
    );
    assert!(
        blocks.len() >= 4,
        "the section quotes the fixture's file list, its byte read, the kept entry and the opening: {blocks:?}"
    );
    let sources: Vec<(&str, Vec<&str>)> = FIXTURE
        .iter()
        .map(|(name, text)| (*name, text.lines().map(str::trim).collect()))
        .collect();
    for block in blocks {
        let lines: Vec<&str> = block.lines().map(str::trim).collect();
        let pieces: Vec<&[&str]> = lines
            .split(|line| *line == "// …")
            .filter(|piece| piece.iter().any(|line| !line.is_empty()))
            .collect();
        for piece in &pieces {
            assert!(
                piece
                    .iter()
                    .any(|line| line.chars().any(char::is_alphanumeric)),
                "a quoted piece holds no word, so it would match anywhere: {piece:?}"
            );
        }
        // The pieces in order, each after the one before, in one file.
        let quoted = |source: &[&str]| {
            let mut from = 0;
            pieces.iter().all(|piece| {
                match source[from..]
                    .windows(piece.len())
                    .position(|at| at == *piece)
                {
                    Some(at) => {
                        from += at + piece.len();
                        true
                    }
                    None => false,
                }
            })
        };
        assert!(
            sources.iter().any(|(_, source)| quoted(source)),
            "the guide quotes lines none of the fixture's {:?} holds in this order:\n{}",
            sources.iter().map(|(name, _)| *name).collect::<Vec<_>>(),
            block
        );
    }
}
