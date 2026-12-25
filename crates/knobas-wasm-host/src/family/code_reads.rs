//! Code reads, a family of `knobas:adapter@1.8.0` (spec #2638): a code host's and a CI server's reads and drawing calls: the stored tree, the blob, the view at a tip, the refresh under a parent, the mirror views, the tree ask and the tip branch.
//!
//! The host's half of `wit/code-reads.wit`. A function of this family puts here:
//! the index of its optional export in [`Exports`], found by
//! [`Exports::lookup`] at load; the forwarding its `Source` method makes,
//! which `WasmSource`'s method calls in one line; the `Host` impl of an
//! import on `HostState`; and in [`trim`], the descriptor keys a component
//! built against 1.7.0 or earlier could not have declared. A function that
//! outgrows a few lines here gets a submodule, as [`mirror`] does: its
//! exports a field of [`Exports`], its trim called from [`trim`].

use std::sync::Arc;

use knobas_source::tree::{HeldTrees, REQUESTS_PER_RUN, StoredTree, TreeAsk, TreeRead};
use knobas_source::view::{SourceView, WithStanding};
use knobas_source::{Source, SourceDescriptor, SourceError};
use tokio::sync::{mpsc, oneshot};
use wasmtime::component::{Component, ComponentExportIndex, ComponentNamedList, Lower};

use crate::bindings::knobas::adapter::held_trees;
use crate::source::WasmSource;
use crate::{HostState, LoadError, Version, convert, net, wit};

/// The interface the view with its standing is in.
const VIEWS_EXPORT: &str = "knobas:adapter/views";

/// The interface the stored tree's read is in.
const TREES_EXPORT: &str = "knobas:adapter/trees";

/// The interface the drawing calls from a stored tree are in.
const TREE_VIEWS_EXPORT: &str = "knobas:adapter/tree-views";

/// The family's optional exports, as the component exports them.
#[derive(Debug, Default)]
pub(crate) struct Exports {
    /// `mirrors`' drawing calls (1.8.0, #2677).
    pub(crate) mirrors: mirror::Exports,
    /// `trees`' byte reads, the blob and the archive (1.8.0, #2680).
    pub(crate) archives: archive::Exports,
    /// `views.view-with-standing` (1.8.0, #2674).
    view_with_standing: Option<ComponentExportIndex>,
    /// `views.view-at-tip` (1.8.0, #2678).
    view_at_tip: Option<ComponentExportIndex>,
    /// `trees.read-tree` (1.8.0, #2675).
    read_tree: Option<ComponentExportIndex>,
    /// `tree-views.tree-ask` and `tree-views.tree-view` (1.8.0, #2676).
    tree_ask: Option<ComponentExportIndex>,
    tree_view: Option<ComponentExportIndex>,
    /// `walks.refresh-under` (1.8.0, #2681).
    pub(crate) walks: walks::Exports,
}

impl Exports {
    /// Find the family's exports in `component` (`crate::optional_export`).
    pub(crate) fn lookup(component: &Component) -> Result<Self, LoadError> {
        Ok(Self {
            mirrors: mirror::Exports::lookup(component)?,
            archives: archive::Exports::lookup(component)?,
            view_with_standing: crate::optional_export(
                component,
                VIEWS_EXPORT,
                "view-with-standing",
            )?,
            view_at_tip: crate::optional_export(component, VIEWS_EXPORT, "view-at-tip")?,
            read_tree: crate::optional_export(component, TREES_EXPORT, "read-tree")?,
            tree_ask: crate::optional_export(component, TREE_VIEWS_EXPORT, "tree-ask")?,
            tree_view: crate::optional_export(component, TREE_VIEWS_EXPORT, "tree-view")?,
            walks: walks::Exports::lookup(component)?,
        })
    }
}

/// What a tree read's `held-trees` asks the `HeldTrees` the tree pass
/// handed the read, each with where its answer goes.
enum HeldAsk {
    Held(String, oneshot::Sender<Option<u64>>),
    Estimate(oneshot::Sender<Option<u64>>),
}

/// Which trees knobas holds, as a call's store asks it (#2675): a way to
/// the `HeldTrees` of the tree read the call is, which the read's own task
/// answers, since the pass lends it only for the read; none for every
/// other call, which `held-trees` then answers none.
pub(crate) struct HeldSlot(Option<mpsc::UnboundedSender<HeldAsk>>);

impl HeldSlot {
    pub(crate) fn none() -> Self {
        Self(None)
    }

    /// Ask the read's `HeldTrees`: a wait on knobas, which the call's
    /// deadline does not count.
    async fn ask(&self, ask: impl FnOnce(oneshot::Sender<Option<u64>>) -> HeldAsk) -> Option<u64> {
        let to = self.0.as_ref()?;
        let (reply, answer) = oneshot::channel();
        to.send(ask(reply)).ok()?;
        let _waiting = crate::limits::waiting();
        answer.await.ok().flatten()
    }
}

impl held_trees::Host for HostState {
    async fn held(&mut self, sha: String) -> Option<u64> {
        self.trees.ask(|reply| HeldAsk::Held(sha, reply)).await
    }

    async fn estimate(&mut self) -> Option<u64> {
        self.trees.ask(HeldAsk::Estimate).await
    }
}

/// `trees.read-tree` where the component exports it (#2675), on a fresh
/// instance within the adapter's deadline and memory cap and with its HTTP
/// allowance, `held-trees` answered from `held`; and `None`, "this adapter
/// reads no tree", where it does not: a component built against 1.7.0 or
/// earlier.
///
/// **The request cap** a built-in's read keeps to: the host counts the
/// requests the read sends, which is the answer's `requests` whatever the
/// component says, and refuses those past the tree pass's
/// [`REQUESTS_PER_RUN`] before they leave. A read that asked for more fails
/// as a protocol error with status 429 naming the cap, which ends the pass's
/// run as a forge's own 429 does: the run's requests are spent, and the next
/// branch's read must not get a fresh 300. **The time budget** is the pass's:
/// it drops a read past it, and the read's instance with it.
pub(crate) async fn read_tree(
    source: &WasmSource,
    repository: &str,
    commit: &str,
    held: &dyn HeldTrees,
    cap: u64,
) -> Result<Option<TreeRead>, SourceError> {
    let Some(index) = source.adapter().inner.families.code_reads.read_tree else {
        return Ok(None);
    };
    type Answer = (Result<String, wit::SourceError>,);
    let (to, mut asks) = mpsc::unbounded_channel();
    let counted = net::Counted::new(REQUESTS_PER_RUN);
    let (repository_id, commit_sha) = (repository.to_owned(), commit.to_owned());
    let call = source.optional_call_in::<(wit::Instance, String, String, u64), Answer, ()>(
        index,
        |instance| (instance, repository_id, commit_sha, cap),
        |state| {
            state.trees = HeldSlot(Some(to));
            state.hooks.count(Arc::clone(&counted));
        },
        |_| (),
    );
    // Answered on this task while the call runs; it ends once the call's
    // store, and with it the slot's sender, is gone.
    let answering = async {
        while let Some(ask) = asks.recv().await {
            match ask {
                HeldAsk::Held(sha, reply) => drop(reply.send(held.held(&sha))),
                HeldAsk::Estimate(reply) => drop(reply.send(held.estimate())),
            }
        }
    };
    let (answer, ()) = tokio::join!(call, answering);
    let (answer, ()) = answer?;
    if counted.past_cap() {
        return Err(SourceError::Protocol {
            status: Some(429),
            message: format!(
                "the external adapter {:?} asked to send more than the {} requests one tree \
                 read may, reading {commit} of {repository}",
                source.adapter().kind(),
                counted.cap()
            ),
        });
    }
    let read: Option<Option<TreeRead>> = source.decode_named(
        Some(answer.map_err(convert::error_from(source.needles()))?),
        "tree read",
    )?;
    Ok(read.flatten().map(|read| match read {
        TreeRead::Read { root, levels, .. } => TreeRead::Read {
            root,
            levels,
            requests: counted.sent(),
        },
        TreeRead::TooLarge { entries, .. } => TreeRead::TooLarge {
            entries,
            requests: counted.sent(),
        },
    }))
}

/// `views.view-with-standing` where the component exports it (#2674), on a
/// fresh instance within the adapter's deadline and memory cap and with its
/// HTTP allowance, as `source.view` is read; and `source.view`'s answer with
/// no standing where it does not: a component built against 1.7.0 or
/// earlier. An answer that does not decode fails the read, naming the
/// adapter.
pub(crate) async fn view_with_standing(
    source: &WasmSource,
    entity: &str,
    section: Option<&str>,
) -> Result<WithStanding<Option<SourceView>>, SourceError> {
    let Some(index) = source
        .adapter()
        .inner
        .families
        .code_reads
        .view_with_standing
    else {
        return Ok(WithStanding::unsaid(source.view(entity, section).await?));
    };
    type Answer = (Result<String, wit::SourceError>,);
    let (entity, section) = (entity.to_owned(), section.map(str::to_owned));
    let answer = source
        .optional_read::<(wit::Instance, String, Option<String>), Answer>(index, |instance| {
            (instance, entity, section)
        })
        .await?;
    source
        .decode_named(
            Some(answer.map_err(convert::error_from(source.needles()))?),
            "view",
        )
        .map(|answer| held(source, answer.unwrap_or_else(|| WithStanding::unsaid(None))))
}

/// `answer` with its view held to `source`'s version
/// ([`super::pages::trimmed`]).
pub(crate) fn held(
    source: &WasmSource,
    answer: WithStanding<Option<SourceView>>,
) -> WithStanding<Option<SourceView>> {
    WithStanding {
        answer: super::pages::trimmed(source, answer.answer),
        ..answer
    }
}

/// One drawing call (#2676, #2677), as the docs projection is made: the
/// export at `index` of a fresh instance in a store that allows no host, so
/// a request it sends is refused before a socket opens, within the
/// adapter's deadline held to [`crate::limits::PROJECTION_DEADLINE`] of
/// wall time and its memory cap, on a thread of its own, since the trait's
/// method is synchronous. Its JSON answer decoded as `T`; `None` where the
/// component exports no such call, answers none, or fails, which is logged
/// as `what` failing, `so` saying what the page does instead. The tree
/// views and the mirror views both draw through it.
pub(crate) fn pure<P, T>(
    source: &WasmSource,
    index: Option<ComponentExportIndex>,
    name: &'static str,
    params: P,
    what: &str,
    so: &'static str,
) -> Option<T>
where
    P: ComponentNamedList + Lower + Send + Sync + 'static,
    T: serde::de::DeserializeOwned,
{
    let index = index?;
    let adapter = source.adapter().clone();
    let what_owned = what.to_owned();
    let text: Option<String> = crate::block_on(async move {
        crate::source::docs_call::<_, Option<String>>(
            &adapter,
            Some(&index),
            name,
            params,
            &what_owned,
            so,
        )
        .await
    })?;
    serde_json::from_str(&text?)
        .inspect_err(|error| {
            tracing::warn!(
                adapter = source.adapter().kind(),
                "{what} answered what knobas cannot read, so {so}: {error}"
            );
        })
        .ok()
}

/// What a page does when a drawing call from a stored tree answers nothing.
const TREE_SO: &str = "the page waits on the source's view";

/// `tree-views.tree-ask` where the component exports it (#2676), and the
/// trait's default, none, where it does not.
pub(crate) fn tree_ask(
    source: &WasmSource,
    entity: &str,
    section: Option<&str>,
    payload: &serde_json::Value,
) -> Option<TreeAsk> {
    pure(
        source,
        source.adapter().inner.families.code_reads.tree_ask,
        "tree-ask",
        (
            source.instance().clone(),
            entity.to_owned(),
            section.map(str::to_owned),
            convert::to_json(payload),
        ),
        &format!("the tree ask of {entity}"),
        TREE_SO,
    )
}

/// `tree-views.tree-view` where the component exports it (#2676), and the
/// trait's default, none, where it does not.
pub(crate) fn tree_view(
    source: &WasmSource,
    entity: &str,
    section: Option<&str>,
    payload: &serde_json::Value,
    tree: &StoredTree,
) -> Option<SourceView> {
    let tree = serde_json::to_string(tree).ok()?;
    let view = pure(
        source,
        source.adapter().inner.families.code_reads.tree_view,
        "tree-view",
        (
            source.instance().clone(),
            entity.to_owned(),
            section.map(str::to_owned),
            convert::to_json(payload),
            tree,
        ),
        &format!("the tree view of {entity}"),
        TREE_SO,
    );
    super::pages::trimmed(source, view)
}

/// The branch whose head `section` of `entity`'s view reads (#2678): the
/// branch `tree-views.tree-ask` names where the section names no commit, so
/// one export answers both (spec #2638); none where it names a commit, draws
/// nothing from a tree, or the component exports no ask.
pub(crate) fn tip_branch(
    source: &WasmSource,
    entity: &str,
    section: Option<&str>,
    payload: &serde_json::Value,
) -> Option<String> {
    tree_ask(source, entity, section, payload)
        .filter(|ask| ask.commit.is_none())
        .map(|ask| ask.branch)
}

/// `views.view-at-tip` where the component exports it (#2678), on a fresh
/// instance within the adapter's deadline and memory cap and with its HTTP
/// allowance, as `source.view` is read; and the trait's default, none,
/// where it does not: a component built against 1.7.0 or earlier.
pub(crate) async fn view_at_tip(
    source: &WasmSource,
    entity: &str,
    section: Option<&str>,
    payload: &serde_json::Value,
    tip: &str,
) -> Result<Option<SourceView>, SourceError> {
    let Some(index) = source.adapter().inner.families.code_reads.view_at_tip else {
        return Ok(None);
    };
    type Answer = (Result<String, wit::SourceError>,);
    let (entity, section, payload, tip) = (
        entity.to_owned(),
        section.map(str::to_owned),
        convert::to_json(payload),
        tip.to_owned(),
    );
    let answer = source
        .optional_read::<(wit::Instance, String, Option<String>, String, String), Answer>(
            index,
            |instance| (instance, entity, section, payload, tip),
        )
        .await?;
    source
        .decode_named::<Option<SourceView>>(
            Some(answer.map_err(convert::error_from(source.needles()))?),
            "view",
        )
        .map(|view| super::pages::trimmed(source, view.flatten()))
}

/// Drop from `descriptor` what a component built against `version` could
/// not have declared, as `source::descriptor` drops `web_sign_in`.
pub(crate) fn trim(version: Version, descriptor: &mut SourceDescriptor) {
    if version.before(crate::FAMILIES_FROM) {
        descriptor.tree_shape = None;
        descriptor.tree_sections = None;
        descriptor.held_shape = None;
    }
    mirror::trim(version, descriptor);
}

pub(crate) mod archive;
pub(crate) mod mirror;
pub(crate) mod walks;
