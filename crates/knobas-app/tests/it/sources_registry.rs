//! The registry is P6's landing site: "config + secret ⇒ `Box<dyn Source>`",
//! in one place, so the scheduler and `test_source` build adapters the same way
//! and `knobas-sync` never links an adapter crate.

use knobas_app::sources::Registry;
use knobas_source::AuthMethod;
use knobas_source::instance::SourceInstance;
use knobas_sync::scheduler::AdapterRegistry;

/// A configured instance with a credential.
///
/// The secret is present because a real adapter refuses to build without one --
/// Jira's `build` returns `Unauthorized` for `secret: None`, deliberately, so a
/// scheduled run never discovers a missing credential mid-sync. Nothing here
/// reaches a network: `build` only constructs.
///
/// `auth` is a parameter rather than one method for everybody, because an
/// adapter is entitled to refuse a method it does not declare: Uptime Kuma's
/// `/metrics` takes an API key and nothing else (#442), and `Pat` there is a
/// misconfiguration the adapter is right to name. The caller that builds every
/// compiled-in kind therefore hands each one a method from its own descriptor.
fn instance(instance_id: &str, kind: &str, auth: AuthMethod) -> SourceInstance {
    SourceInstance {
        id: instance_id.to_owned(),
        kind: kind.to_owned(),
        display_name: "X".to_owned(),
        base_url: "https://example.invalid".to_owned(),
        auth: Some(auth),
        secret: Some("not-a-real-token".to_owned()),
        account: None,
        config: serde_json::json!({}),
    }
}

/// `list_adapters` returns one **template** per compiled-in kind, with
/// `id == adapter_kind` -- the Add-source form is generated from
/// `config_schema` + `auth_methods`, and the launcher reads kind metadata, with
/// nothing instantiated and no keychain touched (interfaces §2.2).
#[test]
fn every_template_names_its_own_kind_and_declares_a_config_schema() {
    let templates = Registry::for_process().descriptors();
    assert!(!templates.is_empty());
    for t in &templates {
        assert_eq!(t.id, t.adapter_kind, "a template's id is its kind");
        assert!(!t.name.is_empty(), "{} has no product name", t.adapter_kind);
        assert_eq!(
            t.config_schema["type"], "object",
            "{} has no object schema",
            t.adapter_kind
        );
        assert!(
            !t.entity_kinds.is_empty(),
            "{} declares no kinds",
            t.adapter_kind
        );
        for kind in &t.entity_kinds {
            assert_eq!(
                kind.monogram.chars().count(),
                2,
                "{:?} monogram must be two characters",
                kind.id
            );
        }
    }
    let mut kinds: Vec<_> = templates.iter().map(|t| t.adapter_kind.as_str()).collect();
    kinds.sort_unstable();
    let before = kinds.len();
    kinds.dedup();
    assert_eq!(
        kinds.len(),
        before,
        "two adapters claim the same kind: {kinds:?}"
    );
}

#[test]
fn building_an_instance_of_a_known_kind_yields_an_adapter_under_that_instances_id() {
    let registry = Registry::for_process();
    for template in registry.descriptors() {
        let built = registry
            .build(instance(
                "my-instance",
                &template.adapter_kind,
                *template.auth_methods.first().unwrap_or(&AuthMethod::Pat),
            ))
            .unwrap_or_else(|e| panic!("{} should build: {e}", template.adapter_kind));
        assert_eq!(
            built.descriptor().id,
            "my-instance",
            "the instance id, not the adapter kind, is the entity namespace (P10)"
        );
        assert_eq!(built.descriptor().adapter_kind, template.adapter_kind);
    }
}

/// The routing key is `SourceInstance.kind`, not the instance id. Two Jiras are
/// `jira` and `jira-eu`, both of kind `jira` -- a registry keyed on the id
/// would build the first and fail on the second.
#[test]
fn the_registry_routes_on_the_kind_and_not_on_the_instance_id() {
    let registry = Registry::for_process();
    let built = registry
        .build(instance("jira-eu", "jira", AuthMethod::Pat))
        .expect("a second instance of a known kind builds");
    assert_eq!(built.descriptor().id, "jira-eu");
    assert_eq!(built.descriptor().adapter_kind, "jira");

    // ...and an instance id that happens to *be* a kind name is not what routes.
    assert!(
        registry
            .build(instance("jira", "not-a-compiled-in-kind", AuthMethod::Pat))
            .is_err(),
        "an unknown kind must be refused however the instance is named"
    );
}

/// A wiki claim's `doc_content` read is the registry's Docs projection
/// (#1193): an adapter claims it exactly when its row carries one, so the
/// read a claim names is one the app can make.
#[test]
fn an_adapter_claims_the_doc_content_read_exactly_when_it_has_a_docs_projection() {
    let registry = Registry::for_process();
    for t in registry.descriptors() {
        let claims = t
            .roles
            .iter()
            .any(|c| c.reads.iter().any(|r| r == "doc_content"));
        assert_eq!(
            claims,
            registry.doc_projection(&t.adapter_kind).is_some(),
            "{}: claims doc_content = {claims}, but its row's Docs projection disagrees",
            t.adapter_kind
        );
    }
}

/// Every compiled-in adapter's claims fill their roles (#1193), and the five
/// built-in roles are each claimed by one of them.
#[test]
fn every_built_in_role_is_claimed_and_filled_by_a_compiled_in_adapter() {
    let templates = Registry::for_process().descriptors();
    for t in &templates {
        assert_eq!(knobas_source::role::check(t), Ok(()), "{}", t.adapter_kind);
    }
    for min in knobas_source::role::MINIMUMS {
        assert!(
            templates
                .iter()
                .any(|t| t.roles.iter().any(|c| c.role == min.role)),
            "no compiled-in adapter claims {:?}",
            min.role
        );
    }
}
