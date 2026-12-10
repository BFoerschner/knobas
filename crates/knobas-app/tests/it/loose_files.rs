//! **A loose file on an adapter page** (spec #2838, #2842, #2843, ADR-0069):
//! the fixture installed from its manifest, a source of it added with its
//! yard on and its clock pinned, a transfer's *Messages* tab read through
//! `sources::crud::page_view` as the page asks it, and a message's bytes read
//! through the commands' bodies (`loose_bytes_inner`, `loose_piped_inner`),
//! with the real pipeline behind them. The fixture counts the byte reads it
//! is asked in its kept memory (`"kept_script": true`), read back with
//! `kept:get loose-asks`.

use std::sync::Arc;

use knobas_app::commands::sources::LooseRead;
use knobas_app::file_pipeline::{PipeOutput, PipeRun, PipeStep};
use knobas_app::sources::Registry;
use knobas_secrets::{MemoryStore, SecretStore};
use knobas_source::page::PageAddress;
use knobas_source::view::{Block, LooseAt, LooseFile};
use knobas_sync::scheduler::AdapterRegistry;
use sqlx::PgPool;

use crate::external_adapter_install::{add_source, install_fixture, scratch};

const PAGE: &str = "wasm-fixture:survey-desk";

struct Yard {
    pool: PgPool,
    registry: Arc<dyn AdapterRegistry>,
    secrets: Arc<dyn SecretStore>,
    live: knobas_app::sources::live::LiveSources,
    /// The source as `add_source` built it, which a sync runs through.
    built: Box<dyn knobas_source::Source>,
    _store: tempfile::TempDir,
}

/// The yard's config: its clock pinned at noon, its byte reads counted.
fn at_noon() -> serde_json::Value {
    serde_json::json!({ "lanes": true, "now": "2026-12-01T12:00:00Z", "kept_script": true })
}

/// The fixture installed and its yard added as source `yard`, keyless, in a
/// session that holds its page reads in the scratch database.
async fn yard(label: &str) -> Yard {
    // The jq step runs in a child: the app's own binary (#2314), the one
    // Cargo built beside this test.
    knobas_app::file_pipeline::use_helper(env!("CARGO_BIN_EXE_knobas-app"));
    let (pool, _connector) = scratch(label).await;
    let store = tempfile::tempdir().unwrap();
    let registry = Registry::default();
    install_fixture(&pool, &registry, store.path()).await;
    let built = add_source(&pool, &registry, "yard", at_noon()).await;
    sqlx::query("update knobas.source_config set auth_kind = 'none' where id = 'yard'")
        .execute(&pool)
        .await
        .unwrap();
    let live = knobas_app::sources::live::LiveSources::default();
    live.hold_in(pool.clone());
    Yard {
        pool,
        registry: Arc::new(registry),
        secrets: Arc::new(MemoryStore::new()),
        live,
        built,
        _store: store,
    }
}

impl Yard {
    async fn view(&self, address: &PageAddress) -> knobas_source::view::SourceView {
        knobas_app::sources::crud::page_view(
            &self.pool,
            &self.secrets,
            &self.registry,
            &self.live,
            "yard",
            address,
        )
        .await
        .expect("the read runs")
        .expect("the fixture brings the page")
    }

    /// The key of the yard's first transfer at noon.
    async fn transfer(&self) -> String {
        self.view(&PageAddress::new(PAGE, ""))
            .await
            .every_block()
            .into_iter()
            .find_map(|block| match block {
                Block::Table { rows, .. } => rows.first().map(|row| row.key.clone()),
                _ => None,
            })
            .expect("the yard holds a transfer at noon")
    }

    /// The loose files transfer `transfer`'s *Messages* tab names.
    async fn files(&self, transfer: &str) -> Vec<LooseFile> {
        self.view(&messages_tab(transfer))
            .await
            .every_block()
            .into_iter()
            .find_map(|block| match block {
                Block::FileList { files, .. } => {
                    Some(files.iter().map(|entry| entry.file.clone()).collect())
                }
                _ => None,
            })
            .expect("a file list")
    }

    /// Transfer `transfer`'s loose file keyed `<transfer>-<suffix>`.
    async fn file(&self, transfer: &str, suffix: &str) -> LooseFile {
        let key = format!("{transfer}-{suffix}");
        self.files(transfer)
            .await
            .into_iter()
            .find(|file| file.key == key)
            .unwrap_or_else(|| panic!("{transfer}'s messages name {key}"))
    }

    async fn read(&self, at: &LooseAt, file: &LooseFile) -> (LooseRead, Vec<u8>) {
        knobas_app::commands::sources::loose_bytes_inner(
            &self.pool,
            &self.secrets,
            &self.registry,
            &self.live,
            "yard",
            at,
            file,
        )
        .await
        .expect("the byte read runs")
    }

    async fn bytes(&self, at: &LooseAt, file: &LooseFile) -> Vec<u8> {
        match self.read(at, file).await {
            (LooseRead::Read, bytes) => bytes,
            other => panic!("{}'s bytes: {other:?}", file.key),
        }
    }

    async fn piped(&self, at: &LooseAt, file: &LooseFile, steps: &[PipeStep]) -> PipeRun {
        knobas_app::commands::sources::loose_piped_inner(
            &self.pool,
            &self.secrets,
            &self.registry,
            &self.live,
            ("yard", at, file),
            steps,
            &[],
        )
        .await
        .expect("the pipeline runs")
    }

    /// How many byte reads the fixture was asked so far, as its kept memory
    /// counts them.
    async fn asked(&self) -> u64 {
        let kept = knobas_app::sources::crud::reachable_transitions(
            &self.pool,
            &self.secrets,
            &self.registry,
            &self.live,
            "yard:kept:get loose-asks",
        )
        .await
        .expect("the script runs");
        match kept.as_slice() {
            [n] if n == "none" => 0,
            [n] => n.parse().expect("a count"),
            other => panic!("one answer: {other:?}"),
        }
    }

    /// One sync of the yard into the mirror.
    async fn sync(&self) {
        let mut conn = self.pool.acquire().await.unwrap();
        knobas_sync::run_from_stored_cursor(&mut conn, &self.pool, self.built.as_ref())
            .await
            .expect("the yard syncs");
    }

    /// A transfer the yard holds failed at noon, as its page lists it.
    async fn failed(&self) -> String {
        self.view(&PageAddress::new(PAGE, ""))
            .await
            .every_block()
            .into_iter()
            .find_map(|block| match block {
                Block::Table { rows, .. } => rows
                    .iter()
                    .find(|row| {
                        serde_json::to_string(&row.cells.first())
                            .is_ok_and(|cell| cell.contains("\"failed\""))
                    })
                    .map(|row| row.key.clone()),
                _ => None,
            })
            .expect("the yard holds a failed transfer at noon")
    }
}

fn messages_tab(key: &str) -> PageAddress {
    let mut address = PageAddress::new(PAGE, format!("transfer/{key}"));
    address.state.insert("tab".into(), vec!["messages".into()]);
    address
}

/// The transfer's *Messages* tab names its four messages and not a byte of
/// any, and the answer the page holds for it, in `sync.held_read`, holds
/// their names and sizes and none of their content.
#[tokio::test]
async fn the_messages_tab_names_four_loose_files_and_holds_no_content() {
    let y = yard("loose-files-view").await;
    let key = y.transfer().await;
    let view = y.view(&messages_tab(&key)).await;
    let files: Vec<(String, Option<u64>)> = view
        .every_block()
        .into_iter()
        .find_map(|block| match block {
            Block::FileList { files, .. } => Some(
                files
                    .iter()
                    .map(|entry| (entry.file.path.clone(), entry.file.size))
                    .collect(),
            ),
            _ => None,
        })
        .expect("a file list");
    let names: Vec<&str> = files
        .iter()
        .map(|(path, _)| path.rsplit('/').next().unwrap_or_default())
        .collect();
    assert_eq!(
        names,
        [
            "statusIn.json.gz",
            "ordersOut.edi",
            "invoiceOut",
            "desadvOut.idoc"
        ]
    );

    let held: Vec<String> = sqlx::query_scalar(
        "select answer::text from sync.held_read where source_id = 'yard' and answer::text like '%file_list%'",
    )
    .fetch_all(&y.pool)
    .await
    .unwrap();
    let [held] = held.as_slice() else {
        panic!("the tab's answer is held once: {held:?}");
    };
    assert!(
        held.contains("statusIn.json.gz") && held.contains("213"),
        "{held}"
    );
    for content in ["delivered", "Müller", "JVBERi0", "EDI_DC40", "INV-0042"] {
        assert!(
            !held.contains(content),
            "the held read keeps {content:?}: {held}"
        );
    }
}

/// The byte read answers a message's bytes through the app, and the real
/// pipeline, gunzip then jq, gives the gzip message's JSON field.
#[tokio::test]
async fn a_message_s_bytes_are_read_and_a_real_chain_decodes_them() {
    let y = yard("loose-files-bytes").await;
    let key = y.transfer().await;
    let at = LooseAt::Page(messages_tab(&key));
    let file = y.file(&key, "m1").await;
    let gzip = y.bytes(&at, &file).await;
    assert_eq!((gzip.len(), &gzip[..2]), (213, &[0x1f, 0x8b][..]));

    let run = y
        .piped(
            &at,
            &file,
            &[
                PipeStep::Gunzip,
                PipeStep::Jq {
                    filter: ".shipment.status".to_owned(),
                },
            ],
        )
        .await;
    match run {
        PipeRun::Done {
            output: PipeOutput::Text { text },
            ..
        } => assert_eq!(text.trim(), "\"delivered\""),
        other => panic!("the chain ran: {other:?}"),
    }
}

/// A key the view did not name is the adapter's refusal, said as an error.
#[tokio::test]
async fn a_key_no_view_named_is_refused() {
    let y = yard("loose-files-refused").await;
    let key = y.transfer().await;
    let mut file = y.file(&key, "m1").await;
    file.key = "elsewhere-m1".into();
    let error = knobas_app::commands::sources::loose_bytes_inner(
        &y.pool,
        &y.secrets,
        &y.registry,
        &y.live,
        "yard",
        &LooseAt::Page(messages_tab(&key)),
        &file,
    )
    .await
    .expect_err("no such message");
    assert!(error.message.contains("wrote no message"), "{error:?}");
}

/// A failed transfer's three more messages (#2843), each read through the
/// app's command: one past the fixture's own limit is too large with its
/// size and no cap of knobas', since the source refused it; one never kept
/// is no longer there; and the one the fixture kept as an item is no longer
/// there before a sync brings that item into the mirror, and after it is
/// answered from the item's payload, with when it was kept.
#[tokio::test]
async fn a_message_too_large_gone_or_kept_says_so() {
    let y = yard("loose-files-outcomes").await;
    let transfer = y.failed().await;
    let at = LooseAt::Page(messages_tab(&transfer));

    let big = y.file(&transfer, "big").await;
    assert_eq!(
        y.read(&at, &big).await,
        (
            LooseRead::TooLarge {
                size: Some(3 * 1024 * 1024),
                cap: None
            },
            Vec::new()
        )
    );
    let gone = y.file(&transfer, "gone").await;
    assert_eq!(y.read(&at, &gone).await, (LooseRead::Gone, Vec::new()));

    let kept = y.file(&transfer, "kept").await;
    assert!(kept.item.is_some(), "it names the item it is kept as: {kept:?}");
    assert_eq!(
        y.read(&at, &kept).await,
        (LooseRead::Gone, Vec::new()),
        "the mirror holds no item yet, so nothing is handed"
    );
    y.sync().await;
    let (read, bytes) = y.read(&at, &kept).await;
    let LooseRead::Kept { at: kept_at } = read else {
        panic!("answered from the payload: {read:?}");
    };
    assert!(
        chrono::DateTime::parse_from_rfc3339(&kept_at).is_ok(),
        "{kept_at}"
    );
    assert_eq!(Some(bytes.len() as u64), kept.size);
    assert!(
        String::from_utf8_lossy(&bytes).contains(&format!("transfer=\"{transfer}\"")),
        "the kept message's own bytes"
    );
}

/// Over knobas' cap of 50 MiB by the size its view gave, a loose file is too
/// large, said with that cap, and the fixture is never asked.
#[tokio::test]
async fn a_loose_file_over_the_cap_is_too_large_without_asking() {
    let y = yard("loose-files-cap").await;
    let key = y.transfer().await;
    let mut file = y.file(&key, "m1").await;
    let size = 60 * 1024 * 1024;
    file.size = Some(size);
    let before = y.asked().await;
    assert_eq!(
        y.read(&LooseAt::Page(messages_tab(&key)), &file).await,
        (
            LooseRead::TooLarge {
                size: Some(size),
                cap: Some(knobas_source::view::BYTES_CAP)
            },
            Vec::new()
        )
    );
    assert_eq!(y.asked().await, before, "the fixture was not asked");
}
