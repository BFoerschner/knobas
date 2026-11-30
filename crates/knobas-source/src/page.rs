//! An address on a custom role's page (spec #2719, ADR-0066): what
//! [`Source::page_view`](crate::Source::page_view) is asked for.
//!
//! An address is the page, the source, a path the adapter owns and the view
//! state. The source is the instance asked, so it is not in [`PageAddress`];
//! the page is the custom role whose claim declares it
//! ([`RolePage`](crate::role::RolePage)).
//!
//! **Frozen once landed**, as [`view`](crate::view) is: a field is added, never
//! changed (§10.8). Plain serde data, so it crosses the WIT as JSON:
//! `{"page": "wasm-fixture:survey-desk", "path": "", "state": {}}`.

use std::collections::BTreeMap;

/// The view state of an address (spec #2719, *The page is a custom role's
/// surface*): what knobas keeps in the address and hands to every read of
/// it, by key, each key holding one or more values
/// (`{"state": ["failed", "waiting"], "q": ["4711"]}`). One screen has one
/// address: knobas hands a key's values in one order for the same set of
/// values, whatever order the reader set them in, so a copied address and
/// the answer held for it (#2730) are the screen's and not the presses'
/// that made it. An adapter reads a key's values as a set. The pills,
/// the search, the range, the open tab and what is picked are each a key the
/// adapter names. knobas owns it: the adapter keeps nothing of the reader's
/// between two reads, so Back, a reload and a copied address restore the
/// screen. Empty is the address with nothing set.
pub type ViewState = BTreeMap<String, Vec<String>>;

/// One address on a page, less its source (spec #2719, ADR-0066).
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct PageAddress {
    /// The custom role whose page this is, as its claim names it
    /// (`wasm-fixture:survey-desk`).
    pub page: String,
    /// The path the adapter owns: its own words, which knobas never takes
    /// apart, keeps in the address as written, and hands back. Empty is the
    /// page's first address, which its nav entry opens.
    pub path: String,
    /// The view state, empty when nothing is set. Absent on the wire reads
    /// as empty.
    #[serde(default)]
    #[ts(type = "Record<string, string[]>")]
    pub state: ViewState,
}

impl PageAddress {
    /// The address at `path` on `page`, with nothing set.
    #[must_use]
    pub fn new(page: impl Into<String>, path: impl Into<String>) -> Self {
        Self {
            page: page.into(),
            path: path.into(),
            state: ViewState::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The JSON the WIT carries, written out: a component reads these keys.
    #[test]
    fn an_address_crosses_as_its_page_path_and_state() {
        let mut address = PageAddress::new("wasm-fixture:survey-desk", "lane/reefer");
        address.state.insert("state".into(), vec!["failed".into()]);
        assert_eq!(
            serde_json::to_value(&address).unwrap(),
            serde_json::json!({
                "page": "wasm-fixture:survey-desk",
                "path": "lane/reefer",
                "state": {"state": ["failed"]},
            })
        );
        let bare: PageAddress =
            serde_json::from_str(r#"{"page": "x:y", "path": ""}"#).expect("no state decodes");
        assert_eq!(bare, PageAddress::new("x:y", ""));
    }
}
