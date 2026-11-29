//! Code reads, a family of `knobas:adapter@1.8.0` (spec #2638): a code host's and a CI server's reads and drawing calls: the stored tree, the blob, the view at a tip, the refresh under a parent, the mirror views, the tree ask and the tip branch.
//!
//! The SDK's glue for `wit/code-reads.wit`, compiled only against the current
//! world. A function of this family puts here: the generated `Guest` impl
//! of its export, which calls the [`Adapter`](crate::Adapter) method, as
//! `glue.rs` does for `tickets`; and the safe wrapper of an import, as
//! [`Sink`](crate::Sink) wraps `sink`. The `Adapter` method itself goes
//! under this family's line in the trait, with a default.

use crate::Adapter;
use crate::bindings::exports::knobas::adapter::tree_views::Guest as TreeViewsGuest;
use crate::bindings::exports::knobas::adapter::trees::Guest as TreesGuest;
use crate::bindings::exports::knobas::adapter::views::Guest;
use crate::bindings::exports::knobas::adapter::walks;
use crate::bindings::knobas::adapter::types as wit;
use crate::convert::{self, error_to_wit, to_json};
use knobas_source::view::WithStanding;

/// Which trees knobas already holds (1.8.0, #2675), asked during
/// [`Adapter::read_tree`] through the `held-trees` import: the
/// `knobas_source::tree::HeldTrees` a built-in's read is handed. Read only
/// the levels it does not hold.
pub struct HeldTrees {
    _private: (),
}

impl HeldTrees {
    /// The entries of the tree `sha` and every level below it, where knobas
    /// holds its level: a level it holds is not read again.
    #[must_use]
    pub fn held(&self, sha: &str) -> Option<u64> {
        crate::bindings::knobas::adapter::held_trees::held(sha)
    }

    /// How many entries a tree of this repository held last, where knobas
    /// holds any of its levels yet: what a level-by-level walk is weighed
    /// against reading the whole tree by.
    #[must_use]
    pub fn estimate(&self) -> Option<u64> {
        crate::bindings::knobas::adapter::held_trees::estimate()
    }
}

/// So a read written against the SPI's trait takes it as it is.
impl knobas_source::tree::HeldTrees for HeldTrees {
    fn held(&self, sha: &str) -> Option<u64> {
        HeldTrees::held(self, sha)
    }

    fn estimate(&self) -> Option<u64> {
        HeldTrees::estimate(self)
    }
}

/// `trees.read-tree` (#2675): the adapter's read, encoded as `TreeRead`'s
/// JSON, `null` for none.
impl<A: Adapter> TreesGuest for A {
    fn read_tree(
        instance: wit::Instance,
        repository: String,
        commit: String,
        cap: u64,
    ) -> Result<String, wit::SourceError> {
        Adapter::read_tree(
            &A::new(convert::instance(instance)),
            &repository,
            &commit,
            &HeldTrees { _private: () },
            cap,
        )
        .map(|answer| to_json(&answer))
        .map_err(error_to_wit)
    }

    fn read_blob(
        instance: wit::Instance,
        repository: String,
        commit: String,
        path: String,
        cap: u64,
    ) -> Result<String, wit::SourceError> {
        let mut sink = crate::family::byte_reads::sink(cap);
        Adapter::read_blob(
            &A::new(convert::instance(instance)),
            &repository,
            &commit,
            &path,
            &mut sink,
        )
        .map(|answer| to_json(&WithStanding::unsaid(answer)))
        .map_err(error_to_wit)
    }

    fn read_archive(
        instance: wit::Instance,
        repository: String,
        commit: String,
        cap: u64,
    ) -> Result<String, wit::SourceError> {
        let mut sink = crate::family::byte_reads::sink(cap);
        Adapter::read_archive(
            &A::new(convert::instance(instance)),
            &repository,
            &commit,
            &mut sink,
        )
        .map(|answer| to_json(&WithStanding::unsaid(answer)))
        .map_err(error_to_wit)
    }
}

/// `views.view-with-standing` (#2674): the adapter's view and its standing,
/// encoded as `WithStanding`'s JSON; `views.view-at-tip` (#2678): its view
/// at a given tip, a `SourceView` or `null`.
impl<A: Adapter> Guest for A {
    fn view_with_standing(
        instance: wit::Instance,
        entity: String,
        section: Option<String>,
    ) -> Result<String, wit::SourceError> {
        Adapter::view_with_standing(
            &A::new(convert::instance(instance)),
            &entity,
            section.as_deref(),
        )
        .map(|answer| to_json(&answer))
        .map_err(error_to_wit)
    }

    fn view_at_tip(
        instance: wit::Instance,
        entity: String,
        section: Option<String>,
        payload: String,
        tip: String,
    ) -> Result<String, wit::SourceError> {
        let payload: serde_json::Value = serde_json::from_str(&payload).unwrap_or_default();
        Adapter::view_at_tip(
            &A::new(convert::instance(instance)),
            &entity,
            section.as_deref(),
            &payload,
            &tip,
        )
        .map(|answer| to_json(&answer))
        .map_err(error_to_wit)
    }
}

/// `tree-views` (#2676): the adapter's drawing from a stored tree, its
/// answers as JSON. A payload or tree that does not decode answers none.
impl<A: Adapter> TreeViewsGuest for A {
    fn tree_ask(
        instance: wit::Instance,
        entity: String,
        section: Option<String>,
        payload: String,
    ) -> Option<String> {
        let payload = serde_json::from_str(&payload).ok()?;
        Adapter::tree_ask(
            &A::new(convert::instance(instance)),
            &entity,
            section.as_deref(),
            &payload,
        )
        .map(|ask| to_json(&ask))
    }

    fn tree_view(
        instance: wit::Instance,
        entity: String,
        section: Option<String>,
        payload: String,
        tree: String,
    ) -> Option<String> {
        let payload = serde_json::from_str(&payload).ok()?;
        let tree = serde_json::from_str(&tree).ok()?;
        Adapter::tree_view(
            &A::new(convert::instance(instance)),
            &entity,
            section.as_deref(),
            &payload,
            &tree,
        )
        .map(|view| to_json(&view))
    }
}

/// `walks.refresh-under` (#2681): the adapter's walk, each item crossed as
/// `sink.item` crosses it.
impl<A: Adapter> walks::Guest for A {
    fn refresh_under(
        instance: wit::Instance,
        entity: String,
        cursor: Option<String>,
    ) -> Result<walks::UnderAnswer, wit::SourceError> {
        use knobas_source::UnderAnswer;
        match Adapter::refresh_under(
            &A::new(convert::instance(instance)),
            &entity,
            cursor.as_deref(),
        )
        .map_err(error_to_wit)?
        {
            UnderAnswer::Walked { items, cursor } => {
                Ok(walks::UnderAnswer::Walked(walks::Walked {
                    items: items.into_iter().map(convert::item).collect(),
                    cursor,
                }))
            }
            UnderAnswer::NotOffered => Ok(walks::UnderAnswer::NotOffered),
        }
    }
}

mod mirror;
