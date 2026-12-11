//! **File pipelines** (#2264, spec #2234 step 5): the steps between a file's
//! bytes and its renderer, at the IPC seam (`entity_file_piped_inner`), over
//! a fake source that hands out the bytes a test put in it.
//!
//! * Every built-in step round trips through the command.
//! * Order is the pipeline's: `gunzip → jq` draws JSON, `jq → gunzip` fails at jq.
//! * The cap is checked while a step writes: a gzip bomb is refused at it,
//!   and a far bigger one is refused as fast.
//! * A run over a file at a sha is kept by (sha, path, pipeline): the same
//!   pipeline again is the same answer with no work; another filter is run.

use std::collections::HashMap;
use std::io::Write as _;
use std::sync::{Arc, Mutex};

use knobas_app::file_pipeline::saved::{self, CommandStepDraft};
use knobas_app::file_pipeline::{
    Limits, PipeFormat, PipeOutput, PipeRun, PipeStep, PipeWhy, SIZE_CAP,
};
use knobas_app::renderers::{self, RendererDefault};
use knobas_app::sources::live::LiveSources;
use knobas_app::sources::{self, NewSource, Registry, SecretInput};
use knobas_secrets::{MemoryStore, SecretStore};
use knobas_source::instance::SourceInstance;
use knobas_source::view::{FileBytes, Standing};
use knobas_source::{AuthMethod, Source, SourceDescriptor, SourceError};
use knobas_sync::scheduler::AdapterRegistry;
use sqlx::PgPool;

const SHA: &str = "4c1d0aa4c1d0aa4c1d0aa4c1d0aa4c1d0aa4c1d0";

/// The files the fake serves.
#[derive(Default)]
struct Shelf {
    files: Mutex<HashMap<String, Vec<u8>>>,
}

struct Building(Arc<Shelf>);

impl AdapterRegistry for Building {
    fn descriptors(&self) -> Vec<SourceDescriptor> {
        Registry::for_process().descriptors()
    }
    fn build(&self, instance: SourceInstance) -> Result<Box<dyn Source>, SourceError> {
        Ok(Box::new(Fake {
            instance,
            shelf: self.0.clone(),
        }))
    }
}

struct Fake {
    instance: SourceInstance,
    shelf: Arc<Shelf>,
}

#[async_trait::async_trait]
impl Source for Fake {
    fn descriptor(&self) -> SourceDescriptor {
        let mut d = Registry::for_process()
            .descriptors()
            .into_iter()
            .find(|d| d.adapter_kind == "mock")
            .expect("the mock is compiled in");
        d.id = self.instance.id.clone();
        d
    }
    async fn test_connection(&self) -> Result<knobas_source::ConnectionInfo, SourceError> {
        Ok(knobas_source::ConnectionInfo::default())
    }
    async fn sync(
        &self,
        cursor: Option<knobas_source::Cursor>,
        _sink: &mut (dyn knobas_source::Sink + Send),
    ) -> Result<knobas_source::Cursor, SourceError> {
        Ok(cursor.unwrap_or_default())
    }
    async fn write(
        &self,
        _op: knobas_source::WriteOp,
    ) -> Result<knobas_source::WriteReceipt, SourceError> {
        Err(SourceError::protocol("read-only"))
    }
    async fn reachable_transitions(&self, _entity: &str) -> Result<Vec<String>, SourceError> {
        Ok(Vec::new())
    }
    async fn view(
        &self,
        _entity: &str,
        _section: Option<&str>,
    ) -> Result<Option<knobas_source::view::SourceView>, SourceError> {
        Ok(None)
    }
    async fn file_bytes(
        &self,
        _entity: &str,
        path: &str,
        _commit: Option<&str>,
        cap: u64,
    ) -> Result<Option<FileBytes>, SourceError> {
        let files = self.shelf.files.lock().unwrap();
        let bytes = files
            .get(path)
            .ok_or_else(|| SourceError::protocol(format!("no file {path:?}")))?;
        Ok(Some(if bytes.len() as u64 > cap {
            FileBytes::TooLarge {
                size: bytes.len() as u64,
            }
        } else {
            FileBytes::Read(bytes.clone())
        }))
    }
    fn bytes_standing(&self, _entity: &str, _path: &str, commit: Option<&str>) -> Standing {
        if commit.is_some() {
            Standing::Fixed
        } else {
            Standing::Live
        }
    }
}

struct Fixture {
    pool: PgPool,
    /// Keeps this test's own database ([`fixture`]) for as long as it runs.
    _db: knobas_db::embedded::Connector,
    secrets: Arc<dyn SecretStore>,
    registry: Arc<dyn AdapterRegistry>,
    shelf: Arc<Shelf>,
    live: LiveSources,
    entity: String,
}

/// The jq step runs in a child: the app's own binary (#2314). A test
/// binary is not it, so it is pointed at the one Cargo built beside it.
fn helper() {
    knobas_app::file_pipeline::use_helper(env!("CARGO_BIN_EXE_knobas-app"));
}

/// `file_pipeline::run_bytes`, with the jq helper in place.
async fn run_bytes(steps: &[PipeStep], bytes: Vec<u8>, name: &str, limits: Limits) -> PipeRun {
    helper();
    knobas_app::file_pipeline::run_bytes(steps, bytes, name, limits).await
}

/// A source over a fake, on a database of the test's own: the saved command
/// steps, named pipelines and renderer defaults are app-wide rows, so tests
/// sharing the file's database ran the steps another test had just saved
/// (#2323).
async fn fixture() -> Fixture {
    helper();
    let db = knobas_db::test_util::scratch_database("file_pipelines").await;
    let pool = db
        .pool(4)
        .await
        .expect("a pool onto this test's own database");
    let shelf = Arc::new(Shelf::default());
    let id = format!("pipe-{}", &uuid::Uuid::new_v4().simple().to_string()[..12]);
    let f = Fixture {
        pool,
        _db: db,
        secrets: Arc::new(MemoryStore::default()),
        registry: Arc::new(Building(shelf.clone())),
        shelf,
        live: LiveSources::default(),
        entity: format!("{id}:owner/repo"),
    };
    sources::crud::add(
        &f.pool,
        &f.secrets,
        f.registry.as_ref(),
        NewSource {
            id,
            adapter_kind: "mock".to_owned(),
            display_name: "Fake".to_owned(),
            base_url: "https://pipes.example.invalid".to_owned(),
            auth_kind: AuthMethod::Pat,
            config: serde_json::json!({}),
            secret: SecretInput::of("pat"),
            sync_interval_secs: 300,
            enabled: true,
            sync_by_hand: None,
        },
    )
    .await
    .unwrap();
    f
}

impl Fixture {
    fn put(&self, path: &str, bytes: impl Into<Vec<u8>>) {
        self.shelf
            .files
            .lock()
            .unwrap()
            .insert(path.to_owned(), bytes.into());
    }

    /// `steps` over `path` at [`SHA`], through the command's body.
    async fn pipe(&self, path: &str, steps: &[PipeStep]) -> PipeRun {
        knobas_app::commands::entity::entity_file_piped_inner(
            &self.pool,
            &self.secrets,
            &self.registry,
            &self.live,
            &self.entity,
            path,
            Some(SHA),
            steps,
        )
        .await
        .expect("the read")
    }
}

/// The output's name and text, or the run's failure.
fn done(run: &PipeRun) -> (&str, &str) {
    match run {
        PipeRun::Done {
            name,
            output: PipeOutput::Text { text },
        } => (name, text),
        other => panic!("not text: {other:?}"),
    }
}

fn failure(run: &PipeRun) -> &knobas_app::file_pipeline::PipeFailure {
    match run {
        PipeRun::Failed { failure } => failure,
        other => panic!("did not fail: {other:?}"),
    }
}

fn gzip(bytes: &[u8]) -> Vec<u8> {
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    encoder.write_all(bytes).unwrap();
    encoder.finish().unwrap()
}

fn jq(filter: &str) -> PipeStep {
    PipeStep::Jq {
        filter: filter.to_owned(),
    }
}

const EVENTS: &str = r#"{"events":[{"at":"08:14","level":"info","code":200},{"at":"08:15","level":"error","code":503,"msg":"retry"}]}"#;

/// Order is the pipeline's: jq first reads gzip, which is not JSON.
#[tokio::test]
async fn steps_run_in_their_order() {
    let f = fixture().await;
    f.put("events.json.gz", gzip(EVENTS.as_bytes()));
    let run = f.pipe("events.json.gz", &[jq("."), PipeStep::Gunzip]).await;
    let failed = failure(&run);
    assert_eq!((failed.index, failed.name.as_str()), (0, "jq"));
    assert!(failed.error.contains("not JSON"), "{}", failed.error);
}

/// A gzip bomb: 201 MiB of zeros in 201 gzip members of 1 MiB, ~200 KiB on
/// the wire. Refused at the cap, naming the cap and the input's size.
#[tokio::test]
async fn a_gzip_bomb_is_refused_at_the_cap() {
    let f = fixture().await;
    let member = gzip(&vec![0u8; 1024 * 1024]);
    let bomb = member.repeat(201);
    f.put("bomb.json.gz", bomb.clone());
    let run = f.pipe("bomb.json.gz", &[PipeStep::Gunzip, jq(".")]).await;
    let failed = failure(&run);
    assert_eq!((failed.index, failed.why), (0, PipeWhy::TooLarge));
    assert_eq!(failed.input.size, bomb.len() as u64);
    assert!(
        failed.error.ends_with(" of input expands past 200 MiB"),
        "{}",
        failed.error
    );
    assert!(
        failed
            .error
            .starts_with("gunzip was stopped at the size cap")
    );
    assert_eq!(SIZE_CAP, 200 * 1024 * 1024);
}

/// **Every built-in step round trips at the IPC seam.**
#[tokio::test]
async fn every_built_in_step_round_trips() {
    let f = fixture().await;
    let json = r#"{"name":"knobas","tags":["a","b"],"n":1}"#;
    f.put("doc.json", json);
    f.put(
        "doc.json.b64",
        "eyJuYW1lIjoia25vYmFzIiwidGFncyI6WyJhIiwiYiJdLCJuIjoxfQ==\n",
    );
    f.put("doc.json.gz", gzip(json.as_bytes()));
    f.put(
        "doc.json.zst",
        ruzstd::encoding::compress_to_vec(
            json.as_bytes(),
            ruzstd::encoding::CompressionLevel::Fastest,
        ),
    );
    let mut bz = bzip2::write::BzEncoder::new(Vec::new(), bzip2::Compression::fast());
    bz.write_all(json.as_bytes()).unwrap();
    f.put("doc.json.bz2", bz.finish().unwrap());
    let mut xz = Vec::new();
    lzma_rs::xz_compress(&mut json.as_bytes(), &mut xz).unwrap();
    f.put("doc.json.xz", xz);
    f.put("doc.yaml", "name: knobas\ntags:\n  - a\n  - b\nn: 1\n");
    f.put(
        "doc.toml",
        "name = \"knobas\"\nn = 1\n[deps]\nserde = \"1\"\n",
    );
    f.put("blob.bin", vec![0x1f, 0x8b, b'h', b'i', 0, 255]);

    for path in [
        "doc.json.gz",
        "doc.json.zst",
        "doc.json.bz2",
        "doc.json.xz",
        "doc.json.b64",
    ] {
        let step = match path.rsplit('.').next().unwrap() {
            "gz" => PipeStep::Gunzip,
            "zst" => PipeStep::Unzstd,
            "bz2" => PipeStep::Bunzip2,
            "xz" => PipeStep::Unxz,
            _ => PipeStep::Base64Decode,
        };
        assert_eq!(
            done(&f.pipe(path, &[step]).await),
            ("doc.json", json),
            "{path}"
        );
    }
    assert_eq!(
        done(&f.pipe("doc.json", &[PipeStep::Base64Encode]).await),
        (
            "doc.json.b64",
            "eyJuYW1lIjoia25vYmFzIiwidGFncyI6WyJhIiwiYiJdLCJuIjoxfQ=="
        )
    );
    assert_eq!(
        done(&f.pipe("doc.json", &[jq(".tags[0]")]).await),
        ("doc.json", "\"a\"\n")
    );
    let pretty_json =
        "{\n  \"name\": \"knobas\",\n  \"tags\": [\n    \"a\",\n    \"b\"\n  ],\n  \"n\": 1\n}\n";
    assert_eq!(
        done(
            &f.pipe(
                "doc.json",
                &[PipeStep::Pretty {
                    format: PipeFormat::Json
                }]
            )
            .await
        ),
        ("doc.json", pretty_json)
    );
    assert_eq!(
        done(
            &f.pipe(
                "doc.yaml",
                &[PipeStep::Pretty {
                    format: PipeFormat::Yaml
                }]
            )
            .await
        ),
        ("doc.yaml", "name: knobas\ntags:\n- a\n- b\nn: 1\n")
    );
    assert_eq!(
        done(
            &f.pipe(
                "doc.toml",
                &[PipeStep::Pretty {
                    format: PipeFormat::Toml
                }]
            )
            .await
        ),
        (
            "doc.toml",
            "name = \"knobas\"\nn = 1\n\n[deps]\nserde = \"1\"\n"
        )
    );
    let convert = |from, to| PipeStep::Convert { from, to };
    assert_eq!(
        done(
            &f.pipe("doc.json", &[convert(PipeFormat::Json, PipeFormat::Yaml)])
                .await
        ),
        ("doc.yaml", "name: knobas\ntags:\n- a\n- b\nn: 1\n")
    );
    assert_eq!(
        done(
            &f.pipe("doc.yaml", &[convert(PipeFormat::Yaml, PipeFormat::Json)])
                .await
        ),
        ("doc.json", pretty_json)
    );
    assert_eq!(
        done(
            &f.pipe("doc.toml", &[convert(PipeFormat::Toml, PipeFormat::Json)])
                .await
        ),
        (
            "doc.json",
            "{\n  \"name\": \"knobas\",\n  \"n\": 1,\n  \"deps\": {\n    \"serde\": \"1\"\n  }\n}\n"
        )
    );
    assert_eq!(
        done(
            &f.pipe("doc.yaml", &[convert(PipeFormat::Yaml, PipeFormat::Toml)])
                .await
        ),
        (
            "doc.toml",
            "name = \"knobas\"\ntags = [\n    \"a\",\n    \"b\",\n]\nn = 1\n"
        )
    );
    assert_eq!(
        done(&f.pipe("blob.bin", &[PipeStep::HexDump]).await),
        (
            "blob.bin.hexdump",
            "00000000  1f 8b 68 69 00 ff                                 |..hi..|\n"
        )
    );
    // Bytes that are not text cross as base64, with their size.
    match f.pipe("doc.json", &[PipeStep::Gunzip]).await {
        PipeRun::Failed { failure } => assert_eq!(failure.name, "gunzip"),
        other => panic!("{other:?}"),
    }
    match f.pipe("blob.bin", &[]).await {
        PipeRun::Done {
            output: PipeOutput::Bytes { base64, size },
            ..
        } => assert_eq!((base64.as_str(), size), ("H4toaQD/", 6)),
        other => panic!("{other:?}"),
    }
}

/// JSON nested past jq's own parse limit is refused, as a step's input and
/// as a `fromjson` string, rather than parsed by recursion off the stack.
#[tokio::test]
async fn json_nested_too_deep_is_refused() {
    let deep = format!("{}{}", "[".repeat(5_000_000), "]".repeat(5_000_000));
    for step in [
        jq("."),
        PipeStep::Pretty {
            format: PipeFormat::Json,
        },
    ] {
        let run = run_bytes(
            std::slice::from_ref(&step),
            deep.clone().into_bytes(),
            "x.json",
            Limits::default(),
        )
        .await;
        let failed = failure(&run);
        assert_eq!(
            failed.error, "the input nests deeper than 10000 levels",
            "{step:?}"
        );
    }
    let quoted = serde_json::to_vec(&deep).unwrap();
    let run = run_bytes(&[jq("fromjson")], quoted, "x.json", Limits::default()).await;
    let failed = failure(&run);
    assert!(
        failed
            .error
            .starts_with("fromjson was given JSON that nests deeper"),
        "{failed:?}"
    );
    // Within the limit it parses, brackets in strings not counted.
    let run = run_bytes(
        &[jq("fromjson | .[0][0]")],
        br#""[[\"[[[[\"]]""#.to_vec(),
        "x.json",
        Limits::default(),
    )
    .await;
    assert_eq!(done(&run).1, "\"[[[[\"\n");
}

fn command(name: &str, command: &str) -> CommandStepDraft {
    CommandStepDraft {
        id: None,
        name: name.to_owned(),
        command: command.to_owned(),
        timeout_secs: None,
    }
}

fn step(id: &str) -> PipeStep {
    PipeStep::Command { id: id.to_owned() }
}

/// **A command step runs the person's saved command (#2265)**: `tr a-z A-Z`
/// uppercases the content, which reaches it on stdin; the output keeps the
/// file's name. A failing one is named by its saved name and says its
/// stderr; an id that is not saved fails naming it.
#[tokio::test]
async fn a_command_step_uppercases_the_content() {
    let f = fixture().await;
    let saved = saved::save_command_steps(
        &f.pool,
        &[
            command(" Upper ", "tr a-z A-Z"),
            command("Breaks", r#"sh -c "echo it broke >&2; exit 3""#),
        ],
    )
    .await
    .unwrap();
    assert_eq!(
        saved.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(),
        ["upper", "breaks"]
    );
    f.put("notes.txt", "hello, pipeline");
    let run = f.pipe("notes.txt", &[step("upper")]).await;
    assert_eq!(done(&run), ("notes.txt", "HELLO, PIPELINE"));

    let run = f.pipe("notes.txt", &[step("upper"), step("breaks")]).await;
    let failed = failure(&run);
    assert_eq!((failed.index, failed.name.as_str()), (1, "Breaks"));
    assert_eq!(failed.why, PipeWhy::Error);
    assert_eq!(failed.error, "it broke");
    assert_eq!(failed.input.head, "HELLO, PIPELINE");

    let run = f.pipe("notes.txt", &[step("gone")]).await;
    assert!(
        failure(&run)
            .error
            .contains("'gone' is not one of your command steps"),
        "{run:?}"
    );
}

/// A default per file pattern may name a pipeline and no renderer (the
/// output picks its own); one naming neither is refused. A row stored before
/// the field existed reads as naming no pipeline.
#[tokio::test]
async fn a_default_may_name_only_a_pipeline() {
    let f = fixture().await;
    let row = |renderer: &str, pipeline: Option<&str>| RendererDefault {
        pattern: "*.json.gz".to_owned(),
        renderer: renderer.to_owned(),
        pipeline: pipeline.map(str::to_owned),
        scope: None,
    };
    let saved = renderers::save_defaults(&f.pool, &[row("", Some(" events "))])
        .await
        .unwrap();
    assert_eq!(saved, [row("", Some("events"))]);
    let error = renderers::save_defaults(&f.pool, &[row(" ", Some(" "))])
        .await
        .unwrap_err();
    assert!(error.message.contains("*.json.gz"), "{}", error.message);
    let old: RendererDefault =
        serde_json::from_str(r#"{"pattern":"*.md","renderer":"source"}"#).unwrap();
    assert_eq!(old.pipeline, None);
}
