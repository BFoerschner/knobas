//! What knobas knows about this adapter before an instance of it exists.
//!
//! `list_adapters()` serves this template to the Add-source form, which is
//! *generated* from `config_schema` + `auth_methods` (spec §3a). Nothing
//! downstream carries a hardcoded Kuma table: the `monitor` kind's label,
//! plural and monogram live here, and the launcher, the room tiles and the
//! chips read them from here.
//!
//! **No projects, and therefore no project rooms.** Uptime Kuma has no
//! container above a monitor that knobas mirrors -- monitor *groups* are out of
//! scope (spec #427, *Not in scope*: "monitor groups as projects") -- so
//! [`payload_paths`] declares no `project_key`, the census finds none, and the
//! switcher offers this source its own room and nothing under it. That is spec
//! #427's *The Kuma room and tiles* in full: "No switcher exception: the Kuma
//! source has its room; it declares no projects."

use knobas_source::{AuthMethod, Capability, KindInfo, SourceDescriptor};

/// The ops a Kuma with an account offers, in the SPI's own spelling.
///
/// **Literals, and held to the SPI from `tests/`** rather than built from
/// `WriteOp::identifier` here. Reading them off the enum would be the better
/// spelling but for one thing: `knobas-sync`'s `write_choke_point` proves
/// there is exactly one outbound write path by finding every production file
/// that so much as *names* the SPI's write op, and this file is a descriptor
/// rather than a write path. So the strings are written out, and
/// `the_declared_ops_are_the_spis_own_identifiers` in `tests/it/contract.rs`
/// holds them to `WriteOp::identifier` from a file that scan does not read.
/// The failure that would otherwise be silent is spelling Kuma's event name
/// `"pauseMonitor"` here, which the contract battery refuses.
pub(crate) const PAUSE_OP: &str = "pause_monitor";
pub(crate) const RESUME_OP: &str = "resume_monitor";
/// The third (issue #453), and the one that needs no monitor to exist first:
/// its target is this source's own monitor roster.
pub(crate) const CREATE_OP: &str = "create_monitor";

#[must_use]
pub(crate) fn write_ops() -> Vec<String> {
    vec![
        PAUSE_OP.to_owned(),
        RESUME_OP.to_owned(),
        CREATE_OP.to_owned(),
    ]
}

/// The descriptor for one **configured instance**: the template under the
/// instance's own id and name, and -- this is the whole of issue #452's first
/// criterion -- carrying the write half only when there is an account behind
/// it.
///
/// **A descriptor that depends on a credential**, which no other adapter's
/// does. The SPI always allowed it (`Source::descriptor` is a method on a
/// *built* instance, not a `const`) and nothing had used it: for every other
/// source what an instance can do is a property of its adapter kind. Uptime
/// Kuma is not, and the reason is in the product: the API key opens
/// `/metrics`, the account opens socket.io, and a source with only the key can
/// read every monitor and pause none of them (spec #427, stories 50 and 69).
///
/// So a key-only Kuma declares **no** `Capability::Write` and an **empty**
/// `write_ops`, which is what makes the Monitors tab draw no buttons and
/// `submit_write` refuse a pause by name rather than queueing one that can
/// only ever be refused.
#[must_use]
pub(crate) fn for_instance(id: &str, name: &str, writes: bool) -> SourceDescriptor {
    let template = descriptor_template();
    SourceDescriptor {
        id: id.to_owned(),
        name: name.to_owned(),
        // The two signals the battery holds together: `Write` without ops is a
        // source that offers nothing, ops without `Write` is a source that
        // reads as read-only. Both grow here or neither does.
        capabilities: if writes {
            [vec![Capability::Write], template.capabilities.clone()].concat()
        } else {
            template.capabilities.clone()
        },
        source_actions: Vec::new(),
        clone_from: Vec::new(),
        url_forms: Vec::new(),
        // Its sign-in pages, by-hand default and passwords claim are the
        // template's (`..template`).
        code_pages: None,
        write_ops: if writes { write_ops() } else { Vec::new() },
        ..template
    }
}

/// The static, instance-free descriptor: `id == adapter_kind` (contract §4.2).
/// A configured instance's descriptor is this with `id` and `name` replaced by
/// the instance's own -- and, since issue #452, with the write half added when
/// that instance has an account ([`for_instance`]).
#[must_use]
pub fn descriptor_template() -> SourceDescriptor {
    SourceDescriptor {
        id: crate::ADAPTER_KIND.to_owned(),
        adapter_kind: crate::ADAPTER_KIND.to_owned(),
        name: "Uptime Kuma".to_owned(),
        // **`Refresh` alone** (#2100, ADR-0031): one monitor is read back out
        // of `/metrics`, which the API key alone reads, so every instance
        // refreshes, with or without an account (`crate::refresh`). Nothing
        // else, and the template is the honest place for that: `Search` is
        // reserved for a server-side `Source::search` the SPI does not have,
        // `Webhooks` for a receiver knobas does not have, and `Write` must be
        // accompanied by the ops it offers. A *template* describes the adapter
        // kind before any instance exists, and this adapter kind cannot say
        // whether it will be able to write -- that depends on whether the
        // instance has an account (issue #452). So the template declares the
        // read-only shape, and [`for_instance`] is where the write half is
        // added for the instances that have earned it.
        capabilities: vec![Capability::Refresh],
        adapter_version: crate::ADAPTER_VERSION.to_owned(),
        // **One method, and the account is not a second one** (issue #452).
        // `/metrics` accepts one thing -- an API key, sent as HTTP Basic with
        // an empty username -- and that is what this source authenticates its
        // ordinary traffic with (spec #427, story 50). The account added for
        // the write half rides beside the key in the same keychain item
        // (`knobas_source::instance::Account`); offering it here as a rival
        // `AuthMethod` would let a reader choose it *instead of* the key,
        // which is a Kuma that cannot read.
        auth_methods: vec![AuthMethod::ApiToken],
        // **The one adapter that says yes** (issue #452). It is what makes the
        // Add-source and re-enter forms draw the optional account fields, and
        // it is a declaration for exactly the reason `config_schema` is one:
        // the alternative is a Svelte component that knows the string "kuma".
        accepts_account: true,
        // A monitor's state is what the dashboards watch, so it is polled
        // faster than the ticket trackers (#1187). 45 s, not lower: one
        // `/metrics` scrape per poll, and Kuma's own default heartbeat is 60 s.
        min_sync_interval_secs: 45,
        // Monitoring (#1193, ADR-0029), with or without the account the
        // writes need: they are optional, the read side is not.
        roles: vec![knobas_source::role::RoleClaim::new(
            knobas_source::role::MONITORING,
            [],
        )],
        source_actions: Vec::new(),
        clone_from: Vec::new(),
        url_forms: Vec::new(),
        // A single-page app: its sign-in dialog stands on whatever page loads (ADR-0050).
        web_links: None,
        tree_shape: None,
        tree_sections: None,
        held_shape: None,
        mirror_listings: Vec::new(),
        credential_spelling: None,
        undeclared_reasons: Default::default(),
        web_sign_in: Some(knobas_source::web_sign_in::WebSignInPages::any_page()),
        code_pages: None,
        by_hand_by_default: false,
        search_aliases: Vec::new(),
        passwords: None,
        write_ops: Vec::new(),
        entity_kinds: vec![KindInfo {
            id: crate::KIND_MONITOR.to_owned(),
            label: "Monitor".to_owned(),
            plural: "Monitors".to_owned(),
            // `MO`. `MN` reads as *minute* on a chip beside a duration, and
            // knobas' own vocabulary spells the word *monitor* (`CONTEXT.md`,
            // **Monitor**).
            monogram: "MO".to_owned(),
            // ADR-0003: a `cursor: None` run emits every monitor `/metrics`
            // publishes, which is every monitor Kuma is running -- there is no
            // paging, no window and no budget, because the document is the
            // whole roster in one response. So the engine's post-full-sync
            // sweep is safe: a row whose `synced_at` predates the run really
            // did stop being published.
            //
            // It is not the *only* thing that retires a monitor, and it is not
            // the one that usually does. A scheduled poll resumes from the
            // stored cursor and so never sweeps (`knobas_sync`, limitation 3),
            // which is why the adapter tombstones a vanished monitor itself --
            // see `crate::cursor`.
            full_sync_exhaustive: true,
            refreshes: true,
            title_stays_in_mirror: false,
        }],
        config_schema: config_schema(),
        payload_paths: payload_paths(),
    }
}

/// Where a monitor keeps what knobas reads (#277, ADR-0007).
///
/// **The state.** A monitor's status in Uptime Kuma's own words
/// -- `up`, `down`, `pending`, `maintenance` -- is a status in exactly the
/// sense the mini board, the standup and the detail view mean, and
/// `crate::map` writes it at the top level of every monitor payload, tombstones
/// included. Declaring it is what lets a later reader ask for a monitor's state
/// without growing a `payload->>'state'` of its own, which is the coupling
/// ADR-0007 exists to prevent.
///
/// **The same word as a `state` chip (#1020)**, so a row draws the monitor's
/// dot: `up` ok, `down` err, `pending` info, and `maintenance` muted, since
/// somebody silenced it on purpose. A code `crate::map` has no word for is a
/// null `state`, which draws no dot rather than a guessed one.
///
/// **`monitor_type` is Kuma's `type`** (`http`, `ping`, `dns`), which
/// `crate::map` writes at the top level too: the line a set's monitor row
/// draws (#1020).
///
/// **`response_time` is the `response_time_ms` `crate::map` writes** (#1224):
/// the last check's duration in milliseconds, `null` where Kuma reported its
/// `-1` for a check that did not answer. The monitoring role requires it,
/// beside the state, because knobas takes its samples from the two.
///
/// **`address` is the one `crate::map` writes** (#2686): the URL, else the
/// hostname and port, which the asset proposals join to an asset's host and
/// the Monitors roster draws as the target.
///
/// **Everything else is a miss, and deliberately.** A monitor has no priority,
/// no assignee, no reviewers and no merged flag -- nothing watches a URL on
/// somebody's behalf -- and no project, because Kuma's only container is a
/// monitor group and groups are out of scope (spec #427). Declaring a path for
/// a fact the source does not have is the guess ADR-0007 forbids.
///
/// **`blocked_statuses` is empty, and that is a decision rather than an
/// omission.** It names the statuses that mean *stuck waiting for someone*, and
/// the standup's blockers list is what reads it. A monitor that is `down` is
/// not blocked; it is broken, and M4.1's alerts are how it reaches a reader
/// (spec #427, *The inbox's sixth category*). Putting `down` here would file
/// every outage in the standup digest as a blocked ticket.
///
/// **`done_statuses` is empty for the same reason** (#1501): a monitor is
/// never finished. `up` is healthy, not done, and a job context anchored on a
/// monitor stays as live as the monitor does.
fn payload_paths() -> Vec<knobas_source::KindPaths> {
    use knobas_source::{KindPaths, PayloadPath};
    vec![KindPaths {
        kind: crate::KIND_MONITOR.to_owned(),
        status_name: vec![PayloadPath::of(["state"])],
        state: monitor_state(),
        monitor_type: vec![PayloadPath::of(["type"])],
        response_time: vec![PayloadPath::of(["response_time_ms"])],
        address: vec![PayloadPath::of(["address"])],
        ..KindPaths::default()
    }]
}

/// A monitor's state chip (#1020): Kuma's four words, each in its tone.
fn monitor_state() -> Vec<knobas_source::StatePath> {
    use knobas_core::tone::Tone;
    use knobas_source::{PayloadPath, StatePath, StateValue};
    vec![StatePath {
        at: PayloadPath::of(["state"]),
        open: false,
        text_at: None,
        values: vec![
            StateValue::of("up", Tone::Ok),
            StateValue::of("down", Tone::Err),
            StateValue::of("pending", Tone::Info),
            StateValue::of("maintenance", Tone::Muted),
        ],
    }]
}

/// The JSON Schema the Add-source form is generated from.
///
/// **The base URL and the API key are not in it, and must not be.** The base
/// URL is `SourceInstance::base_url`, which every source has and the form asks
/// for on its own; the key is the keychain secret the chosen `AuthMethod`
/// carries, and a schema property for it would put a credential in Postgres
/// (spec §14). What is left is the transport tuning -- which is why a form
/// generated from this asks for a URL, a key, and four numbers with defaults.
fn config_schema() -> serde_json::Value {
    serde_json::json!({
        "type": "object",
        "additionalProperties": false,
        "properties": {
            "rate_per_sec": {
                "type": "integer", "minimum": 1, "default": 5, "title": "Requests per second"
            },
            "rate_burst": {
                "type": "integer", "minimum": 1, "default": 10, "title": "Request burst"
            },
            "connect_timeout_secs": {
                "type": "integer", "minimum": 1, "default": 10, "title": "Connect timeout (s)"
            },
            "request_timeout_secs": {
                "type": "integer", "minimum": 1, "default": 30, "title": "Request timeout (s)"
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One kind, no writes, one way in. A `write_ops` entry here is an action
    /// the UI renders and `write` refuses, and a capability without ops is a
    /// source that advertises actions it has none of -- the battery holds both
    /// directions, and this is the declaration it holds.
    #[test]
    fn the_template_declares_one_kind_and_no_writes() {
        let d = descriptor_template();
        assert_eq!(d.id, crate::ADAPTER_KIND);
        assert_eq!(d.adapter_kind, crate::ADAPTER_KIND);
        assert_eq!(d.name, "Uptime Kuma");
        assert_eq!(d.capabilities, vec![Capability::Refresh]);
        assert!(d.write_ops.is_empty(), "{:?}", d.write_ops);
        assert_eq!(d.adapter_version, crate::ADAPTER_VERSION);
        assert_eq!(d.auth_methods, vec![AuthMethod::ApiToken]);
        let kinds: Vec<&str> = d.entity_kinds.iter().map(|k| k.id.as_str()).collect();
        assert_eq!(kinds, vec![crate::KIND_MONITOR]);
        assert_eq!(d.entity_kinds[0].label, "Monitor");
        assert_eq!(d.entity_kinds[0].plural, "Monitors");
        assert_eq!(d.entity_kinds[0].monogram, "MO");
    }

    /// ADR-0003: `/metrics` is the whole roster in one response, so a
    /// cursor-less run really does emit everything and the engine's sweep is
    /// safe. `false` here would leave a Kuma whose cursor was cleared holding
    /// monitors that no longer exist.
    #[test]
    fn a_full_sync_is_every_monitor_kuma_publishes() {
        assert!(
            descriptor_template()
                .entity_kinds
                .iter()
                .all(|k| k.full_sync_exhaustive)
        );
    }

    /// *The Kuma source has its room; it declares no projects* (spec #427).
    /// The switcher has no exception for it: a source with no `project_key`
    /// declaration contributes nothing to the census, and the census is what
    /// the project rooms are drawn from.
    #[test]
    fn a_monitor_belongs_to_no_project_and_the_declaration_says_so() {
        let d = descriptor_template();
        assert_eq!(d.payload_paths.len(), 1, "{:?}", d.payload_paths);
        let paths = &d.payload_paths[0];
        assert_eq!(paths.kind, crate::KIND_MONITOR);
        assert!(paths.project_key.is_empty(), "{:?}", paths.project_key);
        assert!(paths.project_name.is_empty(), "{:?}", paths.project_name);
    }

    /// The declared facts (the state, as a status and as a chip, and the
    /// type), and the four a monitor does not have. A path declared for a
    /// fact the source lacks is the guess ADR-0007 forbids, and it is exactly
    /// the kind of thing a later edit adds "for symmetry" with the Jira
    /// declaration next door.
    #[test]
    fn the_state_is_declared_and_everything_else_is_a_miss() {
        let paths = &descriptor_template().payload_paths[0];
        assert_eq!(
            paths.status_name,
            vec![knobas_source::PayloadPath::of(["state"])]
        );
        assert_eq!(
            paths.monitor_type,
            vec![knobas_source::PayloadPath::of(["type"])]
        );
        assert_eq!(
            paths.response_time,
            vec![knobas_source::PayloadPath::of(["response_time_ms"])],
            "the reading the samples are taken from (#1224)"
        );
        let chip = |state: &str| {
            let payload = serde_json::json!({ "state": state });
            knobas_core::payload::resolve_state(&payload, &paths.state)
                .and_then(|chip| Some((chip.text, chip.tone?)))
        };
        use knobas_core::tone::Tone;
        assert_eq!(chip("up"), Some(("up".to_owned(), Tone::Ok)));
        assert_eq!(chip("down"), Some(("down".to_owned(), Tone::Err)));
        assert_eq!(chip("pending"), Some(("pending".to_owned(), Tone::Info)));
        assert_eq!(
            chip("maintenance"),
            Some(("maintenance".to_owned(), Tone::Muted))
        );
        assert_eq!(chip("paused"), None, "a word Kuma does not send");
        assert!(paths.priority.is_empty(), "{:?}", paths.priority);
        assert!(paths.assignee.is_empty(), "{:?}", paths.assignee);
        assert!(paths.reviewers.is_empty(), "{:?}", paths.reviewers);
        assert!(paths.merged.is_empty(), "{:?}", paths.merged);
        assert!(
            paths.blocked_statuses.is_empty(),
            "a down monitor is broken, not blocked: {:?}",
            paths.blocked_statuses
        );
        assert!(
            paths.done_statuses.is_empty(),
            "an up monitor is healthy, not done: {:?}",
            paths.done_statuses
        );
    }

    /// The Add-source form is generated from `config_schema` (spec §3a), so the
    /// schema and the struct the adapter parses must describe the same keys.
    /// Drift is a form field that is silently discarded, or a config key with
    /// no way to set it.
    #[test]
    fn the_schema_and_the_config_struct_agree() {
        let schema_keys: std::collections::BTreeSet<String> =
            descriptor_template().config_schema["properties"]
                .as_object()
                .expect("config_schema.properties is an object")
                .keys()
                .cloned()
                .collect();
        let struct_keys: std::collections::BTreeSet<String> =
            serde_json::to_value(crate::KumaConfig::default())
                .unwrap()
                .as_object()
                .unwrap()
                .keys()
                .cloned()
                .collect();
        assert_eq!(schema_keys, struct_keys);
    }

    /// Every default the form would submit has to parse back.
    #[test]
    fn the_schema_defaults_are_a_valid_configuration() {
        let d = descriptor_template();
        let mut object = serde_json::Map::new();
        for (key, prop) in d.config_schema["properties"].as_object().unwrap() {
            object.insert(
                key.clone(),
                prop.get("default")
                    .unwrap_or_else(|| panic!("{key} has no default for the form to submit"))
                    .clone(),
            );
        }
        crate::KumaConfig::from_json(&serde_json::Value::Object(object)).unwrap();
    }

    /// A schema property naming the API key would put the credential in
    /// Postgres. Property *names* and *titles*, not the whole serialized
    /// schema: a description may legitimately mention the key.
    #[test]
    fn the_schema_asks_for_no_secret() {
        let d = descriptor_template();
        for (key, prop) in d.config_schema["properties"].as_object().unwrap() {
            let title = prop["title"].as_str().unwrap_or_default().to_lowercase();
            for forbidden in ["password", "token", "secret", "key", "pat"] {
                assert!(!key.to_lowercase().contains(forbidden), "property {key}");
                assert!(
                    !title.contains(forbidden),
                    "property {key} is titled {title:?}"
                );
            }
        }
    }

    /// Issue #452's first criterion, in the adapter's own terms: **the same
    /// adapter kind, two instances, two descriptors.** A key-only Kuma
    /// advertises nothing to write, and adding the account flips both signals
    /// -- the capability and the op list -- together.
    #[test]
    fn only_an_instance_with_an_account_advertises_the_write_ops() {
        let read_only = for_instance("kuma", "Uptime Kuma", false);
        assert!(read_only.write_ops.is_empty(), "{:?}", read_only.write_ops);
        assert!(
            !read_only.capabilities.contains(&Capability::Write),
            "{:?}",
            read_only.capabilities
        );

        let writable = for_instance("kuma", "Uptime Kuma", true);
        assert_eq!(
            writable.write_ops,
            ["pause_monitor", "resume_monitor", "create_monitor"]
        );
        assert!(writable.capabilities.contains(&Capability::Write));

        // Everything else is the template's, under the instance's own name:
        // the account changes what a source may *do*, never what it emits.
        // Compared as JSON because that is the shape both cross the bridge in,
        // and `KindInfo` has no `PartialEq` to compare them by.
        let without_writes = |mut d: SourceDescriptor| {
            d.capabilities.retain(|c| *c != Capability::Write);
            d.write_ops = Vec::new();
            serde_json::to_value(d).expect("a descriptor serializes")
        };
        assert_eq!(without_writes(writable), without_writes(read_only));
    }

    /// The descriptor crosses the IPC bridge as plain data (spec §3a): the
    /// launcher chips a monitor from the kind metadata on the other side, and
    /// a reader resolves the declaration there too.
    #[test]
    fn the_template_survives_a_json_round_trip() {
        let json = serde_json::to_string(&descriptor_template()).unwrap();
        let back: SourceDescriptor = serde_json::from_str(&json).unwrap();
        assert_eq!(back.adapter_kind, crate::ADAPTER_KIND);
        assert_eq!(back.entity_kinds[0].monogram, "MO");
        assert!(back.entity_kinds[0].full_sync_exhaustive);
        assert!(back.write_ops.is_empty());
        assert_eq!(
            back.payload_paths[0].status_name,
            vec![knobas_source::PayloadPath::of(["state"])]
        );
    }

    /// The role this adapter fills (#1193, ADR-0029), held to its minimum
    /// on the descriptor alone: the install-time check, which the battery
    /// repeats as its clause 10.
    #[test]
    fn the_template_claims_the_monitoring_role_and_fills_it() {
        let d = descriptor_template();
        let roles: Vec<&str> = d.roles.iter().map(|c| c.role.as_str()).collect();
        assert_eq!(roles, [knobas_source::role::MONITORING]);
        assert_eq!(knobas_source::role::check(&d), Ok(()));
    }
}
