//! **A loose file on an adapter page** (spec #2838, #2842, ADR-0069): the
//! fixture installed from its manifest, a source of it added with its yard on
//! and its clock pinned, a transfer's *Messages* tab read through
//! `sources::crud::page_view` as the page asks it, and a message's bytes read
//! through the commands' bodies (`loose_bytes_inner`, `loose_piped_inner`),
//! with the real pipeline behind them.

use std::sync::Arc;

use knobas_app::file_pipeline::{PipeOutput, PipeRun, PipeStep};
use knobas_app::sources::Registry;
use knobas_secrets::{MemoryStore, SecretStore};
use knobas_source::page::PageAddress;
use knobas_source::view::{Block, LooseAt};
use knobas_sync::scheduler::AdapterRegistry;
use sqlx::PgPool;

use crate::external_adapter_install::{add_source, install_fixture, scratch};

const PAGE: &str = "wasm-fixture:survey-desk";

pub(crate) struct Yard {
    pub(crate) pool: PgPool,
    pub(crate) registry: Arc<dyn AdapterRegistry>,
    pub(crate) secrets: Arc<dyn SecretStore>,
    pub(crate) live: knobas_app::sources::live::LiveSources,
    _store: tempfile::TempDir,
}

/// The fixture installed and its yard added as source `yard`, keyless, in a
/// session that holds its page reads in the scratch database.
pub(crate) async fn yard(label: &str) -> Yard {
    // The jq step runs in a child: the app's own binary (#2314), the one
    // Cargo built beside this test.
    knobas_app::file_pipeline::use_helper(env!("CARGO_BIN_EXE_knobas-app"));
    let (pool, _connector) = scratch(label).await;
    let store = tempfile::tempdir().unwrap();
    let registry = Registry::default();
    install_fixture(&pool, &registry, store.path()).await;
    add_source(
        &pool,
        &registry,
        "yard",
        serde_json::json!({ "lanes": true, "now": "2026-12-01T12:00:00Z" }),
    )
    .await;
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
        _store: store,
    }
}

impl Yard {
    pub(crate) async fn view(&self, address: &PageAddress) -> knobas_source::view::SourceView {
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
    pub(crate) async fn transfer(&self) -> String {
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

    async fn bytes(&self, at: &LooseAt, key: &str) -> Vec<u8> {
        knobas_app::commands::sources::loose_bytes_inner(
            &self.pool,
            &self.secrets,
            &self.registry,
            &self.live,
            "yard",
            at,
            key,
        )
        .await
        .expect("the byte read runs")
    }

    async fn piped(&self, at: &LooseAt, key: &str, path: &str, steps: &[PipeStep]) -> PipeRun {
        knobas_app::commands::sources::loose_piped_inner(
            &self.pool,
            &self.secrets,
            &self.registry,
            &self.live,
            ("yard", at, key),
            path,
            steps,
            &[],
        )
        .await
        .expect("the pipeline runs")
    }
}

pub(crate) fn messages_tab(key: &str) -> PageAddress {
    let mut address = PageAddress::new(PAGE, format!("transfer/{key}"));
    address.state.insert("tab".into(), vec!["messages".into()]);
    address
}

/// The transfer's *Messages* tab names its five messages and not a byte of
/// any, and the answer the page holds for it, in `sync.held_read`, holds
/// their names and sizes and none of their content.
#[tokio::test]
async fn the_messages_tab_names_five_loose_files_and_holds_no_content() {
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
            "desadvOut.idoc",
            "statusIn.json.gz"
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
    let gzip = y.bytes(&at, &format!("{key}-m1")).await;
    assert_eq!((gzip.len(), &gzip[..2]), (213, &[0x1f, 0x8b][..]));

    let run = y
        .piped(
            &at,
            &format!("{key}-m1"),
            "Discharge/statusIn.json.gz",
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

/// *Compare with before* (#2848): the message written again names the one it
/// follows, and gunzip, run through the app on both as on any loose file,
/// gives the two JSON texts the viewer's diff is made from: the same
/// shipment, its `status` changed.
#[tokio::test]
async fn gunzip_on_a_message_and_the_one_it_follows_gives_the_two_texts_compared() {
    let y = yard("loose-files-compare").await;
    let key = y.transfer().await;
    let address = messages_tab(&key);
    let files: Vec<knobas_source::view::LooseFile> = y
        .view(&address)
        .await
        .every_block()
        .into_iter()
        .find_map(|block| match block {
            Block::FileList { files, .. } => {
                Some(files.iter().map(|entry| entry.file.clone()).collect())
            }
            _ => None,
        })
        .expect("a file list");
    let after = files
        .iter()
        .find(|file| file.follows.is_some())
        .expect("a message written again");
    let before = files
        .iter()
        .find(|file| Some(&file.key) == after.follows.as_ref())
        .expect("the one it follows, in the same list");
    assert_eq!(before.path, after.path, "one variable written twice");

    let at = LooseAt::Page(address);
    let mut texts = Vec::new();
    for file in [before, after] {
        match y
            .piped(&at, &file.key, &file.path, &[PipeStep::Gunzip])
            .await
        {
            PipeRun::Done {
                output: PipeOutput::Text { text },
                ..
            } => texts.push(serde_json::from_str::<serde_json::Value>(&text).expect("JSON")),
            other => panic!("gunzip on {}: {other:?}", file.key),
        }
    }
    let [before, after] = texts.as_slice() else {
        unreachable!()
    };
    assert_eq!(before["shipment"]["status"], "delivered");
    assert_eq!(after["shipment"]["status"], "returned");
    let mut same = after.clone();
    same["shipment"]["status"] = before["shipment"]["status"].clone();
    assert_eq!(&same, before, "the status is the one change");
}

/// A key the view did not name is the adapter's refusal, said as an error.
#[tokio::test]
async fn a_key_no_view_named_is_refused() {
    let y = yard("loose-files-refused").await;
    let key = y.transfer().await;
    let error = knobas_app::commands::sources::loose_bytes_inner(
        &y.pool,
        &y.secrets,
        &y.registry,
        &y.live,
        "yard",
        &LooseAt::Page(messages_tab(&key)),
        "elsewhere-m1",
    )
    .await
    .expect_err("no such message");
    assert!(error.message.contains("wrote no message"), "{error:?}");
}

/// *Download* (#2849): what gunzip gave the gzip message is saved under the
/// message's name with the ending the step gives, `statusIn.json`, and a
/// second press takes a free name beside it. The decoded JSON is what lands.
/// A name given, as the value viewer gives its own (#2845), is the one used.
#[tokio::test]
async fn download_saves_what_the_chain_gave_under_the_message_s_name() {
    let y = yard("loose-files-download").await;
    let key = y.transfer().await;
    let at = LooseAt::Page(messages_tab(&key));
    let downloads = tempfile::tempdir().unwrap();
    let m1 = format!("{key}-m1");
    let save = |name: Option<&'static str>| {
        knobas_app::commands::sources::loose_piped_save_inner(
            &y.pool,
            &y.secrets,
            &y.registry,
            &y.live,
            ("yard", &at, &m1),
            "Discharge/statusIn.json.gz",
            &[PipeStep::Gunzip],
            &[],
            name,
            None,
            downloads.path(),
        )
    };
    let first = save(None).await.expect("the run is saved");
    let second = save(None).await.expect("the run is saved again");
    let named = save(Some("shipment-statusIn.json"))
        .await
        .expect("the run is saved under the name given");
    let name = |at: &std::path::Path| at.file_name().unwrap().to_string_lossy().into_owned();
    assert_eq!(
        (name(&first), name(&second), name(&named)),
        (
            "statusIn.json".to_owned(),
            "statusIn (1).json".to_owned(),
            "shipment-statusIn.json".to_owned()
        )
    );
    assert_eq!(first.parent(), Some(downloads.path()));
    let saved = std::fs::read_to_string(&first).unwrap();
    let json: serde_json::Value = serde_json::from_str(&saved).expect("JSON was saved");
    assert_eq!(json["shipment"]["status"], "delivered");
}

/// A message written again saves under a count (spec #2838, ruling S5,
/// #2869): both versions of `statusIn.json.gz` share one path, so the
/// shell names the version's place in its `follows` chain. m5, the second,
/// saves after gunzip as `statusIn-2.json` into a folder where m1 saved
/// `statusIn.json`, which keeps the plain name: no free-name fallback
/// tells them apart. Its JSON is the second version's.
#[tokio::test]
async fn download_of_a_message_written_again_saves_under_its_count() {
    let y = yard("loose-files-download-again").await;
    let key = y.transfer().await;
    let at = LooseAt::Page(messages_tab(&key));
    let downloads = tempfile::tempdir().unwrap();
    let save = |message: String, version: Option<u32>| {
        let at = at.clone();
        let dir = downloads.path().to_owned();
        let y = &y;
        async move {
            knobas_app::commands::sources::loose_piped_save_inner(
                &y.pool,
                &y.secrets,
                &y.registry,
                &y.live,
                ("yard", &at, &message),
                "Discharge/statusIn.json.gz",
                &[PipeStep::Gunzip],
                &[],
                None,
                version,
                &dir,
            )
            .await
        }
    };
    let first = save(format!("{key}-m1"), Some(1))
        .await
        .expect("m1 is saved");
    let again = save(format!("{key}-m5"), Some(2))
        .await
        .expect("m5 is saved");
    let name = |at: &std::path::Path| at.file_name().unwrap().to_string_lossy().into_owned();
    assert_eq!(
        (name(&first), name(&again)),
        ("statusIn.json".to_owned(), "statusIn-2.json".to_owned())
    );
    let json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&again).unwrap()).expect("JSON was saved");
    assert_eq!(json["shipment"]["status"], "returned");
}

/// A chain that fails saves nothing and says which step failed and why.
#[tokio::test]
async fn download_of_a_failed_chain_saves_nothing_and_says_why() {
    let y = yard("loose-files-download-failed").await;
    let key = y.transfer().await;
    let at = LooseAt::Page(messages_tab(&key));
    let downloads = tempfile::tempdir().unwrap();
    // The EDIFACT message is no gzip.
    let error = knobas_app::commands::sources::loose_piped_save_inner(
        &y.pool,
        &y.secrets,
        &y.registry,
        &y.live,
        ("yard", &at, &format!("{key}-m2")),
        "Discharge/ordersOut.edi",
        &[PipeStep::Gunzip],
        &[],
        None,
        None,
        downloads.path(),
    )
    .await
    .expect_err("a failed run is refused");
    assert!(
        error.message.starts_with("step 1, gunzip, failed:"),
        "{error:?}"
    );
    assert_eq!(std::fs::read_dir(downloads.path()).unwrap().count(), 0);
}

/// The value viewer inside a message (#2845, ADR-0059): `Take` cuts the XML
/// message's attachment out of the bytes the backend reads itself, and
/// base64 decode gives a PDF's bytes. The web view names the byte range,
/// never the value.
#[tokio::test]
async fn take_and_base64_on_the_xml_message_s_value_give_a_pdf() {
    let y = yard("loose-files-value").await;
    let key = y.transfer().await;
    let at = LooseAt::Page(messages_tab(&key));
    let message = format!("{key}-m3");
    let xml = y.bytes(&at, &message).await;
    let open = b"type=\"application/pdf\">";
    let from = xml
        .windows(open.len())
        .position(|w| w == open)
        .expect("the attachment's start tag")
        + open.len();
    let to = from
        + xml[from..]
            .iter()
            .position(|b| *b == b'<')
            .expect("the attachment's end tag");

    let run = y
        .piped(
            &at,
            &message,
            "Restow/invoiceOut",
            &[
                PipeStep::Take {
                    from: from as u64,
                    to: to as u64,
                    read: knobas_app::file_pipeline::TakeAs::XmlText,
                },
                PipeStep::Base64Decode,
            ],
        )
        .await;
    // The fixture's PDF is written in ASCII alone, so the run answers it as
    // text; a PDF with binary bytes would come as bytes. Either is the PDF.
    let pdf = match run {
        PipeRun::Done {
            output: PipeOutput::Text { text },
            ..
        } => text.into_bytes(),
        PipeRun::Done {
            output: PipeOutput::Bytes { base64, .. },
            ..
        } => {
            use base64::Engine as _;
            base64::engine::general_purpose::STANDARD
                .decode(base64)
                .expect("the output's base64")
        }
        other => panic!("the chain ran: {other:?}"),
    };
    assert!(
        pdf.starts_with(b"%PDF-1.4"),
        "{:?}",
        String::from_utf8_lossy(&pdf[..16.min(pdf.len())])
    );
    assert!(
        pdf.ends_with(b"%%EOF\n"),
        "{}",
        String::from_utf8_lossy(&pdf)
    );
}
