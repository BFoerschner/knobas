//! The rate a source's requests to its instance are paced at (#2655,
//! ADR-0065 *The deadline and the other limits*).
//!
//! A built-in reads its rate from its own config, which its `config_schema`
//! offers on the source's page: Jira's and Confluence's as `rate_per_sec`
//! and `rate_burst`. An external adapter's source is paced the same way, by
//! the host, under the same two keys:
//!
//! * **The descriptor gives the default**: the `default` of `rate_per_sec`
//!   and `rate_burst` in its `config_schema`. A component that declares
//!   neither runs at the http crate's defaults, five a second with a burst
//!   of ten.
//! * **The reader's setting overrides it**: the source's config holds what
//!   the page saved under the same keys.
//! * **Settings offers it as for a built-in**: the host adds each key the
//!   component does not declare to the descriptor's `config_schema`
//!   ([`offer`]), so the page draws it beside the component's own fields.
//! * **The component sees only the keys it declares**: one it does not
//!   declare is the host's, and is left out of the config the component is
//!   handed ([`for_component`]), since a component may refuse a key it does
//!   not know.
//!
//! The limiter is the http crate's, per origin, shared with every built-in
//! client and every other source for the same origin, the stricter quota
//! governing ([`knobas_http::InstanceLimiter`]); its lanes are unchanged.

use knobas_http::HttpConfig;
use serde_json::{Map, Value};

/// The key of the requests a second.
pub const PER_SECOND: &str = "rate_per_sec";

/// The key of the burst.
pub const BURST: &str = "rate_burst";

/// Each key, its title on the source's page, and the http crate's default.
fn keys() -> [(&'static str, &'static str, u32); 2] {
    let defaults = HttpConfig::default();
    [
        (
            PER_SECOND,
            "Requests per second",
            defaults.requests_per_second,
        ),
        (BURST, "Request burst", defaults.burst),
    ]
}

/// Which of the two keys `schema` declares itself.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Declared {
    per_second: bool,
    burst: bool,
}

impl Declared {
    /// The keys among the two that `schema`'s properties name.
    pub(crate) fn of(schema: &Value) -> Self {
        let has = |key: &str| schema.get("properties").and_then(|p| p.get(key)).is_some();
        Self {
            per_second: has(PER_SECOND),
            burst: has(BURST),
        }
    }

    fn has(self, key: &str) -> bool {
        match key {
            PER_SECOND => self.per_second,
            _ => self.burst,
        }
    }
}

/// Add to `schema` each of the two keys it does not declare, at the http
/// crate's default, so the source's page offers it. A schema that is not
/// an object's (`{}`, say) becomes one.
pub(crate) fn offer(schema: &mut Value) {
    if !schema.is_object() || schema.get("type").is_some_and(|t| t != "object") {
        return;
    }
    let object = schema.as_object_mut().expect("checked");
    object
        .entry("type")
        .or_insert_with(|| Value::String("object".to_owned()));
    let properties = object
        .entry("properties")
        .or_insert_with(|| Value::Object(Map::new()));
    let Some(properties) = properties.as_object_mut() else {
        return;
    };
    for (key, title, default) in keys() {
        properties.entry(key).or_insert_with(|| {
            serde_json::json!({
                "type": "integer",
                "minimum": 1,
                "default": default,
                "title": title,
                "description": "How fast knobas sends this source's requests to its server.",
            })
        });
    }
}

/// The requests a second and the burst a source is paced at: each the
/// source's `config` setting, or else the `default` in `schema` (the
/// descriptor's, [`offer`]ed), or else the http crate's. A value that is
/// not a whole number of at least one is no setting.
pub(crate) fn of(schema: &Value, config: &Value) -> (u32, u32) {
    let [per_second, burst] = keys().map(|(key, _, fallback)| {
        let positive = |value: Option<&Value>| {
            value
                .and_then(Value::as_u64)
                .filter(|n| *n >= 1)
                .map(|n| u32::try_from(n).unwrap_or(u32::MAX))
        };
        positive(config.get(key))
            .or_else(|| positive(schema.get("properties")?.get(key)?.get("default")))
            .unwrap_or(fallback)
    });
    (per_second, burst)
}

/// `config` as the component is handed it: without the keys of the two it
/// does not `declare`, which are the host's.
pub(crate) fn for_component(config: &Value, declared: Declared) -> Value {
    let mut config = config.clone();
    if let Some(object) = config.as_object_mut() {
        for (key, ..) in keys() {
            if !declared.has(key) {
                object.remove(key);
            }
        }
    }
    config
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_setting_beats_the_descriptor_s_default_which_beats_the_http_crate_s() {
        let mut declared = json!({
            "type": "object",
            "properties": { "rate_per_sec": { "type": "integer", "default": 8 } },
        });
        offer(&mut declared);
        assert_eq!(of(&declared, &json!({})), (8, 10));
        assert_eq!(of(&declared, &json!({ "rate_burst": 3 })), (8, 3));
        assert_eq!(of(&declared, &json!({ "rate_per_sec": 20 })), (20, 10));
        assert_eq!(of(&declared, &json!({ "rate_per_sec": 0 })), (8, 10));
        let mut none = json!({});
        offer(&mut none);
        assert_eq!(of(&none, &json!({})), (5, 10));
        assert_eq!(none["type"], "object");
    }

    #[test]
    fn the_component_is_handed_only_the_keys_it_declares() {
        let config = json!({ "rate_per_sec": 20, "rate_burst": 5, "space": "HARB" });
        let declared = Declared::of(&json!({ "properties": { "rate_burst": {} } }));
        assert_eq!(
            for_component(&config, declared),
            json!({ "rate_burst": 5, "space": "HARB" })
        );
    }
}
