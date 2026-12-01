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

    /// The address as knobas hands it to the adapter (#2729): only the keys
    /// its page names ([`RolePage::state_keys`](crate::role::RolePage::state_keys)), each
    /// value text of at most [`STATE_VALUE_MAX`] characters and not empty, a
    /// key's values once each in one order (sorted), and a key left with none
    /// dropped. So an address pasted with a key the adapter never named, or a
    /// value past the bound, reads as the screen it names, and one screen has
    /// one held answer (#2730).
    #[must_use]
    pub fn kept(&self, keys: &[String]) -> Self {
        let state = self
            .state
            .iter()
            .filter(|(key, _)| keys.contains(key))
            .filter_map(|(key, values)| {
                let mut kept: Vec<String> = values
                    .iter()
                    .filter(|v| !v.is_empty() && v.chars().count() <= STATE_VALUE_MAX)
                    .cloned()
                    .collect();
                kept.sort();
                kept.dedup();
                (!kept.is_empty()).then(|| (key.clone(), kept))
            })
            .collect();
        Self {
            page: self.page.clone(),
            path: self.path.clone(),
            state,
        }
    }
}

/// The most characters one value of the view state has (#2729): a search's
/// words, a picked row's key. A longer value is dropped before the read.
pub const STATE_VALUE_MAX: usize = 256;

/// How often a shown page is read again by itself (spec #2719, #2742,
/// ADR-0067): the watch's pace. One of the five the reader picks from in the
/// *Live* control, so an adapter, a view and a reader all name a pace the
/// menu offers. On the wire as `"2s"`, `"5s"`, `"15s"`, `"1m"` and
/// `"press"`.
///
/// A source's default is its page's ([`RolePage::pace`](crate::role::RolePage::pace)),
/// [`Pace::FALLBACK`] where the descriptor names none; a page head may name
/// one of its own ([`Block::PageHead`](crate::view::Block::PageHead)'s
/// `pace`), which wins while that view is shown.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize, ts_rs::TS,
)]
#[ts(export_to = "entity.ts")]
pub enum Pace {
    /// Every 2 seconds: a running thing followed closely.
    #[serde(rename = "2s")]
    TwoSeconds,
    /// Every 5 seconds.
    #[serde(rename = "5s")]
    FiveSeconds,
    /// Every 15 seconds.
    #[serde(rename = "15s")]
    FifteenSeconds,
    /// Every minute.
    #[serde(rename = "1m")]
    Minute,
    /// Never by itself: only when the reader presses `R`.
    #[serde(rename = "press")]
    OnPress,
}

impl Pace {
    /// A source's default where its page names none: every 15 seconds, the
    /// gentlest pace that still reads by itself, since knobas does not know
    /// what the server can bear (ADR-0067: the right default is the
    /// adapter's to settle).
    pub const FALLBACK: Self = Self::FifteenSeconds;

    /// The seconds between two reads; `None` for [`Pace::OnPress`].
    #[must_use]
    pub fn seconds(self) -> Option<u32> {
        match self {
            Self::TwoSeconds => Some(2),
            Self::FiveSeconds => Some(5),
            Self::FifteenSeconds => Some(15),
            Self::Minute => Some(60),
            Self::OnPress => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The paces cross as the menu's own words, and nothing else decodes.
    #[test]
    fn a_pace_crosses_as_its_short_word() {
        let all = [
            (Pace::TwoSeconds, "2s", Some(2)),
            (Pace::FiveSeconds, "5s", Some(5)),
            (Pace::FifteenSeconds, "15s", Some(15)),
            (Pace::Minute, "1m", Some(60)),
            (Pace::OnPress, "press", None),
        ];
        for (pace, word, seconds) in all {
            assert_eq!(serde_json::to_value(pace).unwrap(), serde_json::json!(word));
            assert_eq!(
                serde_json::from_value::<Pace>(serde_json::json!(word)).unwrap(),
                pace
            );
            assert_eq!(pace.seconds(), seconds);
        }
        assert!(serde_json::from_value::<Pace>(serde_json::json!("3s")).is_err());
        assert_eq!(Pace::FALLBACK, Pace::FifteenSeconds);
    }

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

    /// What knobas hands the adapter (#2729): only the keys its page names,
    /// each value text of at most [`STATE_VALUE_MAX`] characters, a key's
    /// values once each and in one order, and no key left with none.
    #[test]
    fn an_address_keeps_the_keys_its_page_names_and_bounded_values() {
        let keys = ["tab".to_owned(), "state".to_owned()];
        let mut asked = PageAddress::new("x:y", "lane");
        asked.state.insert(
            "state".into(),
            vec!["waiting".into(), "failed".into(), "waiting".into()],
        );
        asked.state.insert("unnamed".into(), vec!["1".into()]);
        asked.state.insert(
            "tab".into(),
            vec!["x".repeat(STATE_VALUE_MAX + 1), String::new()],
        );
        let kept = asked.kept(&keys);
        let mut want = PageAddress::new("x:y", "lane");
        want.state
            .insert("state".into(), vec!["failed".into(), "waiting".into()]);
        assert_eq!(kept, want);
        let mut longest = PageAddress::new("x:y", "");
        longest
            .state
            .insert("tab".into(), vec!["é".repeat(STATE_VALUE_MAX)]);
        assert_eq!(
            longest.kept(&keys),
            longest,
            "a bound in characters, not bytes"
        );
        assert_eq!(asked.kept(&[]).state, ViewState::new());
    }
}
