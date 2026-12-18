//! An external source's pages draw from the mirror first (#2677, spec
//! #2638): `mirrors.mirror-view` and `mirrors.mirror-listing` are pure calls
//! (no HTTP, the docs projection's deadline), and which kind a section's
//! listing holds is the descriptor's `mirror_listings`. A component built
//! against 1.7.0 or earlier has neither, loads, and draws nothing from the
//! mirror, the trait's default.

use knobas_source::contract::VecSink;
use knobas_source::instance::SourceInstance;
use knobas_source::{AuthMethod, Source, SyncItem};
use knobas_wasm_host::{WasmAdapter, load_fixture};
use serde_json::json;

const REPO: &str = "quay:harbour/quay-ops";
const PR: &str = "quay:harbour/quay-ops#1";

fn instance(base_url: &str, config: serde_json::Value) -> SourceInstance {
    SourceInstance {
        id: "quay".to_owned(),
        kind: "wasm-fixture".to_owned(),
        display_name: "Quay code".to_owned(),
        base_url: base_url.to_owned(),
        auth: Some(AuthMethod::Pat),
        secret: Some("never-crosses".to_owned()),
        account: None,
        config,
    }
}

fn code_host() -> Box<dyn Source> {
    load_fixture()
        .build(instance("https://code.example", json!({ "code": true })))
        .expect("the fixture builds")
}

/// What the sync wrote, as the mirror holds it.
async fn synced(source: &dyn Source) -> Vec<SyncItem> {
    let mut sink = VecSink(Vec::new());
    source.sync(None, &mut sink).await.expect("the sync runs");
    sink.0
}

fn payload(items: &[SyncItem], id: &str) -> serde_json::Value {
    items
        .iter()
        .find(|item| item.entity.to_string() == id)
        .unwrap_or_else(|| panic!("{id} is synced"))
        .payload
        .clone()
}

fn payloads_of(items: &[SyncItem], kind: &str) -> Vec<serde_json::Value> {
    items
        .iter()
        .filter(|item| item.kind == kind)
        .map(|item| item.payload.clone())
        .collect()
}

/// The repository's branches and its commits are drawn from the records
/// under it, the same rows the source's read answers, so where nothing moved
/// since the sync the source's answer lands on the same view.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_repository_s_branches_and_commits_are_drawn_from_the_records_under_it() {
    let source = code_host();
    let items = synced(source.as_ref()).await;
    let record = payload(&items, REPO);
    for (section, kind) in [("branches", "branch"), ("commits", "commit")] {
        assert_eq!(
            source.mirror_listing_kind(REPO, Some(section)),
            Some(kind),
            "{section}"
        );
        let drawn = source
            .mirror_listing(REPO, Some(section), &record, &payloads_of(&items, kind))
            .unwrap_or_else(|| panic!("{section} is drawn"));
        let read = source.view(REPO, Some(section)).await.unwrap();
        assert_eq!(Some(drawn), read, "{section}: the same rows");
    }
    assert_eq!(source.mirror_listing_kind(REPO, Some("files")), None);
    assert_eq!(source.mirror_listing_kind(REPO, None), None);
    assert_eq!(
        source.mirror_listing(REPO, Some("branches"), &record, &[]),
        None,
        "no branch synced yet is nothing to draw, not an empty list"
    );
}

/// A drawing call gets no HTTP: a request it sends is refused before it
/// leaves, the call fails, and the page waits for the source.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_drawing_call_that_sends_a_request_is_refused() {
    let listener = crate::memory::Listener::start().await;
    let source = load_fixture()
        .build(instance(
            &listener.url,
            json!({ "code": true, "mirror_fetch": true }),
        ))
        .expect("the fixture builds");
    let items = synced(source.as_ref()).await;
    assert_eq!(source.mirror_view(PR, None, &payload(&items, PR)), None);
    assert_eq!(
        source.mirror_listing(
            REPO,
            Some("branches"),
            &payload(&items, REPO),
            &payloads_of(&items, "branch")
        ),
        None
    );
    assert!(
        listener.asked().iter().all(|path| !path.contains("mirror")),
        "nothing reached the instance: {:?}",
        listener.asked()
    );
}

/// A template whose `mirror_listings` break their rules still loads (#2658:
/// a rule a release tightens must not strand an installed adapter), and the
/// mirror listings rule names it, which install refuses and Settings lists:
/// here a listing of a blank section.
#[test]
fn a_template_whose_listings_break_their_rules_loads_and_breaks_the_rule() {
    // Every `branches` but the ones inside `page-branches` and
    // `page_branches`, an export's names (#2982), which the patch would
    // break. Told apart by the byte before: what stands after a literal
    // moves whenever the fixture gains a string.
    const NAME: &[u8] = b"branches";
    let mut blank = std::fs::read(knobas_wasm_host::fixture_component()).unwrap();
    let sections: Vec<usize> = blank
        .windows(NAME.len())
        .enumerate()
        .skip(1)
        .filter(|(at, name)| *name == NAME && !matches!(blank[at - 1], b'-' | b'_'))
        .map(|(at, _)| at)
        .collect();
    assert!(!sections.is_empty(), "the listings name the section");
    for at in sections {
        blank[at..at + NAME.len()].fill(b' ');
    }
    let adapter = WasmAdapter::from_bytes(&blank).expect("it loads");
    let broken = knobas_wasm_host::manifest::broken_rules(&adapter.template());
    assert_eq!(
        broken.iter().map(|b| b.rule).collect::<Vec<_>>(),
        [knobas_wasm_host::manifest::Rule::MirrorListings],
        "{broken:?}"
    );
    assert!(broken[0].reason.contains("blank section"), "{broken:?}");
}
