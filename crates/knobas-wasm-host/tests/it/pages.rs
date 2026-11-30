//! A custom role's page across the WIT boundary (spec #2719, #2725): a
//! constant in the descriptor, read from a component built against 1.9.0 and
//! dropped from an older one, which has no page.

use knobas_source::role::RolePage;
use knobas_wasm_host::WasmAdapter;

/// The page each claim of `adapter`'s template carries, by role.
fn pages(adapter: &WasmAdapter) -> Vec<(String, RolePage)> {
    adapter
        .template()
        .roles
        .into_iter()
        .filter_map(|claim| Some((claim.role, claim.page?)))
        .collect()
}

#[test]
fn a_1_9_component_declares_its_custom_role_s_page() {
    let adapter = knobas_wasm_host::load_fixture();
    assert_eq!(
        pages(&adapter),
        [(
            "wasm-fixture:survey-desk".to_owned(),
            RolePage {
                name: "Survey desk".into()
            }
        )]
    );
}

/// Every build of the fixture declares the page; the host reads it from
/// 1.9.0 on, so a component built against 1.8.0 or earlier has none, and its
/// custom role is claimed as before.
#[test]
fn an_older_component_has_its_page_dropped() {
    for (path, version) in [
        (knobas_wasm_host::fixture_component_v1_8(), "1.8.0"),
        (knobas_wasm_host::fixture_component_v1_7(), "1.7.0"),
        (knobas_wasm_host::fixture_component_v1_0(), "1.0.0"),
    ] {
        let adapter = WasmAdapter::load(&path).unwrap_or_else(|e| panic!("{version} loads: {e}"));
        assert_eq!(pages(&adapter), [], "{version}: its JSON declares one");
        assert!(
            adapter
                .template()
                .roles
                .iter()
                .any(|claim| claim.role == "wasm-fixture:survey-desk"),
            "{version} still claims its custom role"
        );
    }
}
