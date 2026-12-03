//! The filters block's parts (spec #2719, #2734): pills with counts, a
//! search field and a choice of range, each bound to a key of the view
//! state ([`ViewState`](crate::page::ViewState)).
//!
//! **Frozen once landed**, as the rest of the block vocabulary is
//! ([`view`](crate::view)): a new field is a §10.8 entry, additive only.
//!
//! knobas owns the view state and the adapter names its keys
//! ([`RolePage::state_keys`](crate::role::RolePage::state_keys)). A filter
//! says which key it sets: a press changes the address with that key changed,
//! and the page reads the address again, so the adapter answers the narrowed
//! view. A key the page does not name never reaches the adapter, so a filter
//! bound to one changes the address and nothing the adapter sees.

use crate::Tone;

/// One pill of a [`Block::Filters`](crate::view::Block::Filters): one value
/// of key `key`, on while the address holds it. Several pills of one key may
/// be on at once: a press adds its value to the key's values, or takes it
/// away.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct FilterPill {
    /// What the pill says: `Failed`.
    pub label: String,
    pub key: String,
    pub value: String,
    /// How many of the scope's items the pill would show, drawn after the
    /// label; `None` draws no count. A count, never a string: the shell
    /// says it in its own words.
    #[serde(default)]
    pub count: Option<u64>,
    /// The count's colour; `None` draws it in the plain ink.
    #[serde(default)]
    pub tone: Option<Tone>,
}

/// The search field of a [`Block::Filters`](crate::view::Block::Filters):
/// what is typed is key `key`'s one value, set after a short pause or on
/// `Enter`; an empty field unsets it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct FilterSearch {
    pub key: String,
    /// The field's placeholder and its name for a screen reader: `Find a
    /// transfer by its key`.
    pub label: String,
}

/// The choice of range of a [`Block::Filters`](crate::view::Block::Filters):
/// one of `options`, key `key`'s one value.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct FilterRange {
    pub key: String,
    /// The word before the choice: `Started`.
    pub label: String,
    /// In the order drawn. The one whose `value` is `None` is the range
    /// the address has with the key unset.
    pub options: Vec<RangeOption>,
}

/// One option of a [`FilterRange`]: its words and the value it sets, `None`
/// for the key unset (the adapter's default range).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct RangeOption {
    /// `Last 30 minutes`.
    pub label: String,
    #[serde(default)]
    pub value: Option<String>,
}

#[cfg(test)]
mod tests {
    use crate::view::Block;

    /// A filters block as an adapter writes it, its optional parts left out,
    /// reads as one with none of them; written with all of them, it crosses
    /// as the JSON a component writes.
    #[test]
    fn a_filters_block_reads_from_the_wire_with_its_optional_parts_left_out() {
        let bare: Block = serde_json::from_value(serde_json::json!({ "type": "filters" })).unwrap();
        assert_eq!(
            bare,
            Block::Filters {
                pills: vec![],
                search: None,
                range: None,
                note: None
            }
        );
        let wire = serde_json::json!({
            "type": "filters",
            "pills": [{ "label": "Failed", "key": "state", "value": "failed" }],
            "search": { "key": "q", "label": "Find a transfer by its key" },
            "range": { "key": "range", "label": "Started", "options": [
                { "label": "Last 30 minutes" },
                { "label": "Last 10 minutes", "value": "10m" },
            ] },
            "note": "The search matches a part of a transfer's key.",
        });
        let Block::Filters {
            pills,
            search,
            range,
            note,
        } = serde_json::from_value(wire).unwrap()
        else {
            panic!("not a filters block");
        };
        assert_eq!(pills[0].count, None);
        assert_eq!(pills[0].tone, None);
        assert_eq!(search.unwrap().key, "q");
        let range = range.unwrap();
        assert_eq!(range.options[0].value, None);
        assert_eq!(range.options[1].value.as_deref(), Some("10m"));
        assert!(note.is_some());
    }
}
