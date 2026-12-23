//! What a fresh instance costs per call (#2650, spec #2638): a timing run,
//! not a test, so it is ignored and asserts nothing about the numbers. It
//! prints one table, which
//! `docs/decisions/2026-11-29-what-a-guest-call-costs-and-what-the-host-s-http-does.md`
//! records. Run it in the release profile, as knobas ships, on a settled
//! machine (`scripts/machine-load.sh`):
//!
//! ```text
//! cargo test --release -p knobas-wasm-host --test it guest_cost -- --ignored --nocapture
//! ```
//!
//! Every call instantiates the component in a store of its own. Three calls
//! are timed, each through the host's public surface:
//!
//! - **nothing, source**: `test_connection` on a built source whose config
//!   names no fetch, which the fixture answers at once. The path every
//!   network call takes: a store, the component instantiated, its `adapter`
//!   constructed from the instance, one call, on the caller's runtime.
//! - **nothing, docs**: the docs projection of a kind the fixture draws no
//!   page for, which it answers `none` at once. The path a pure call takes
//!   today (`WasmAdapter::project`): no host reachable, its own thread and
//!   runtime, a store, the component instantiated, one call.
//! - **page, docs**: the projection of a small page (a heading, three
//!   paragraphs, a list), for a drawing call that does some work.
//! - **tree ask** and **tree view** (#2676): the code host's two drawing
//!   calls from a stored tree, the second over `main`'s two levels, on the
//!   same path as the docs projection (no host reachable, a thread and
//!   runtime of their own), through the built source.
//!
//! *Cold* is the first call of a freshly loaded adapter and source, which is
//! what the first page open after a start or an adapter's rebuild pays (the
//! load itself already instantiated the component for its probes). *Warm*
//! is every call after twenty that went before it.

use std::time::{Duration, Instant};

use knobas_source::instance::SourceInstance;
use knobas_source::{AuthMethod, Source};
use knobas_wasm_host::WasmAdapter;
use serde_json::json;

const COLD: usize = 20;
const WARM_UP: usize = 20;
const WARM: usize = 500;

fn instance() -> SourceInstance {
    SourceInstance {
        id: "berths".to_owned(),
        kind: "wasm-fixture".to_owned(),
        display_name: "Harbour berths".to_owned(),
        base_url: "https://harbour.example".to_owned(),
        auth: Some(AuthMethod::Pat),
        secret: Some("tok-2650-berth-9b1e".to_owned()),
        account: None,
        config: json!({}),
    }
}

/// The fixture, loaded as a process loads it first: what an earlier load
/// compiled is forgotten (#2954), so this one compiles, and shares no compiled
/// code that a call has touched.
fn load() -> WasmAdapter {
    forget();
    load_timed()
}

fn load_timed() -> WasmAdapter {
    WasmAdapter::load(&knobas_wasm_host::fixture_component()).expect("the fixture loads")
}

fn forget() {
    let fixture = std::fs::read(knobas_wasm_host::fixture_component()).expect("it is built");
    knobas_wasm_host::forget_compiled(&fixture);
}

fn page() -> serde_json::Value {
    json!({
        "key": "page-x",
        "space": { "key": "HARB" },
        "body": "<h2>Berthing</h2><p>Five knots inside the breakwater.</p>\
                 <p>Report to the harbour master on arrival.</p>\
                 <ul><li>Fenders out</li><li>Lines ready</li><li>VHF 12</li></ul>\
                 <p>Seven berths free at the north quay.</p>",
    })
}

/// One kind of call, timed on a loaded adapter and the source it built.
enum Call {
    NothingSource,
    NothingDocs,
    PageDocs,
    TreeAsk,
    TreeView,
}

const REPO: &str = "berths:harbour/quay-ops";

fn repository() -> serde_json::Value {
    json!({ "full_name": "harbour/quay-ops", "default_branch": "main" })
}

/// `main`'s two levels, as the store would hand them to the tree view.
fn small_tree() -> knobas_source::tree::StoredTree {
    let item = |name: &str, mode: u32, sha: &str| knobas_source::tree::TreeItem {
        name: name.to_owned(),
        mode,
        size: 255,
        sha: sha.to_owned(),
    };
    knobas_source::tree::StoredTree {
        commit: "4f1c2a9e0b7d3c5a8e6f1b2d4c7a9e0f3b5d8c1a".to_owned(),
        root: "a".repeat(40),
        levels: [
            (
                "a".repeat(40),
                vec![
                    item("README.md", 0o100_644, &"b".repeat(40)),
                    item("docs", 0o040_000, &"c".repeat(40)),
                ],
            ),
            (
                "c".repeat(40),
                vec![
                    item("berth-manual.pdf", 0o100_644, &"d".repeat(40)),
                    item("crane-4.png", 0o100_644, &"e".repeat(40)),
                ],
            ),
        ]
        .into(),
        repository_url: None,
        blobs: std::collections::HashMap::new(),
    }
}

impl Call {
    fn name(&self) -> &'static str {
        match self {
            Self::NothingSource => "nothing, source",
            Self::NothingDocs => "nothing, docs",
            Self::PageDocs => "page, docs",
            Self::TreeAsk => "tree ask",
            Self::TreeView => "tree view",
        }
    }

    /// The time of one call on `adapter` and `source`.
    fn time(
        &self,
        runtime: &tokio::runtime::Runtime,
        adapter: &WasmAdapter,
        source: &dyn Source,
    ) -> Duration {
        let started = Instant::now();
        match self {
            Self::NothingSource => {
                let info = runtime
                    .block_on(source.test_connection())
                    .expect("answered");
                assert_eq!(info.account.as_deref(), Some("harbourmaster"));
            }
            Self::NothingDocs => assert!(adapter.project("survey", &json!({})).is_none()),
            Self::PageDocs => assert!(adapter.project("page", &page()).is_some()),
            Self::TreeAsk => assert!(
                source
                    .tree_ask(REPO, Some("files"), &repository())
                    .is_some()
            ),
            Self::TreeView => assert!(
                source
                    .tree_view(REPO, Some("files"), &repository(), &small_tree())
                    .is_some()
            ),
        }
        started.elapsed()
    }
}

fn quantile(sorted: &[Duration], q: f64) -> Duration {
    let at = ((sorted.len() - 1) as f64 * q).round() as usize;
    sorted[at]
}

fn ms(d: Duration) -> String {
    format!("{:.3}", d.as_secs_f64() * 1_000.0)
}

fn row(name: &str, mut samples: Vec<Duration>) -> String {
    samples.sort();
    format!(
        "| {name} | {} | {} | {} | {} | {} |",
        samples.len(),
        ms(quantile(&samples, 0.5)),
        ms(quantile(&samples, 0.95)),
        ms(samples[0]),
        ms(*samples.last().unwrap()),
    )
}

#[test]
#[ignore = "a timing run: `cargo test --release ... guest_cost -- --ignored --nocapture`"]
fn what_a_fresh_instance_costs_per_call() {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    let mut rows = vec![
        "| call | samples | median ms | p95 ms | min ms | max ms |".to_owned(),
        "|---|---|---|---|---|---|".to_owned(),
    ];
    let loads: Vec<Duration> = (0..5)
        .map(|_| {
            forget();
            let started = Instant::now();
            drop(load_timed());
            started.elapsed()
        })
        .collect();
    rows.push(row("load (compile and probes)", loads));
    for call in [
        Call::NothingSource,
        Call::NothingDocs,
        Call::PageDocs,
        Call::TreeAsk,
        Call::TreeView,
    ] {
        let cold: Vec<Duration> = (0..COLD)
            .map(|_| {
                let adapter = load();
                let source = adapter.build(instance()).expect("builds");
                call.time(&runtime, &adapter, &*source)
            })
            .collect();
        rows.push(row(&format!("{}, cold", call.name()), cold));
        let adapter = load();
        let source = adapter.build(instance()).expect("builds");
        for _ in 0..WARM_UP {
            call.time(&runtime, &adapter, &*source);
        }
        let warm: Vec<Duration> = (0..WARM)
            .map(|_| call.time(&runtime, &adapter, &*source))
            .collect();
        rows.push(row(&format!("{}, warm", call.name()), warm));
    }
    println!("\n{}\n", rows.join("\n"));
}
