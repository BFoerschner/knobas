//! The permissions an adapter holds (#2659, ADR-0065 *The two permissions*),
//! asked through the `permissions` import of `wit/credentials.wit`: the
//! fixture's `test_connection` answers in `detail` what the host told it.

use knobas_source::AuthMethod;
use knobas_source::instance::SourceInstance;
use knobas_wasm_host::permission::Permission;
use knobas_wasm_host::{WasmAdapter, load_fixture};

fn instance() -> SourceInstance {
    SourceInstance {
        id: "surveys".to_owned(),
        kind: "wasm-fixture".to_owned(),
        display_name: "Harbour surveys".to_owned(),
        base_url: "https://surveys.example".to_owned(),
        auth: Some(AuthMethod::Pat),
        secret: Some("never-crosses".to_owned()),
        account: None,
        config: serde_json::json!({ "fault": "none" }),
    }
}

/// What the component was told it holds, as its `test_connection` reads it
/// back; `None` from a build that cannot ask.
async fn told(adapter: &WasmAdapter) -> Option<serde_json::Value> {
    let source = adapter.build(instance()).expect("the fixture builds");
    let info = source
        .test_connection()
        .await
        .expect("the fixture connects");
    info.detail.map(|detail| {
        serde_json::from_str::<serde_json::Value>(&detail).unwrap()["permissions"].clone()
    })
}

#[tokio::test]
async fn the_component_reads_the_permissions_its_adapter_holds() {
    let holds_both =
        load_fixture().with_permissions(vec![Permission::Credential, Permission::Passwords]);
    assert!(holds_both.holds(Permission::Credential));
    assert_eq!(
        told(&holds_both).await,
        Some(serde_json::json!(["credential", "passwords"]))
    );
    let holds_one = load_fixture().with_permissions(vec![Permission::Passwords]);
    assert!(!holds_one.holds(Permission::Credential));
    assert_eq!(
        told(&holds_one).await,
        Some(serde_json::json!(["passwords"]))
    );
}

#[tokio::test]
async fn an_adapter_given_no_permission_holds_none() {
    let adapter = load_fixture();
    assert!(adapter.permissions().is_empty());
    assert_eq!(told(&adapter).await, Some(serde_json::json!([])));
}

/// A component built against 1.7.0 has no `permissions` import: it still
/// loads and links beside the host that provides one, and asks nothing.
#[tokio::test]
async fn a_component_built_against_1_7_still_loads_and_asks_nothing() {
    let adapter = WasmAdapter::load(&knobas_wasm_host::fixture_component_v1_7())
        .unwrap()
        .with_permissions(vec![Permission::Credential]);
    assert_eq!(told(&adapter).await, None);
}
