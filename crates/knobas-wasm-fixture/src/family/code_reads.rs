//! Code reads, a family of `knobas:adapter@1.8.0` (spec #2638): a code host's and a CI server's reads and drawing calls: the stored tree, the blob, the view at a tip, the refresh under a parent, the mirror views, the tree ask and the tip branch.
//!
//! What the fixture does for this family. Its `Adapter` methods in
//! `lib.rs` call into here in one line, under a `cfg` for the current
//! world. The descriptor keys it declares go in [`describe`], in every
//! build, so the host's tests see an older build's dropped.

use knobas_adapter_sdk::spi::held::DeclaredHeldShape;
use knobas_adapter_sdk::spi::tree::{DeclaredPullShape, DeclaredTreeShape};
use knobas_adapter_sdk::spi::view::{
    DeclaredTreeSections, SourceView, Standing, TreeSections, WithStanding,
};
use knobas_adapter_sdk::{Adapter, SourceDescriptor, SourceError};

use crate::{Fixture, fetch};

/// Every view of the fixture's, and what it says it stands at (#2674): what
/// the config's **`"view_standing"`** says, `"live"`, `"fixed"`,
/// `"moving"`, or `"unsaid"` for no standing, which is also what a config
/// without it says. With a base URL and the key set, it first asks the
/// instance for the view (`GET <base_url>/views/<key>`): how a test counts
/// the reads.
///
/// # Errors
///
/// The view's own; [`SourceError::Unreachable`] when the instance does not
/// answer.
#[cfg_attr(
    any(
        feature = "v1_0",
        feature = "v1_3",
        feature = "v1_5",
        feature = "v1_6",
        feature = "v1_7"
    ),
    allow(dead_code)
)]
pub(crate) fn view_with_standing(
    fixture: &Fixture,
    entity: &str,
    section: Option<&str>,
) -> Result<WithStanding<Option<SourceView>>, SourceError> {
    let standing = match fixture.view_standing.as_str() {
        "live" => Some(Standing::Live),
        "fixed" => Some(Standing::Fixed),
        "moving" => Some(Standing::Moving),
        _ => None,
    };
    if !fixture.view_standing.is_empty() && !fixture.base_url.is_empty() {
        let key = fixture.key(entity).unwrap_or(entity);
        let url = format!("{}/views/{key}", fixture.base_url);
        fetch::send(knobas_adapter_sdk::http::Method::Get, &url, b"")?;
    }
    Ok(WithStanding {
        answer: fixture.view(entity, section)?,
        standing,
    })
}

/// The stored tree's read (#2675): the tree at `commit` of the fixture's
/// repository, only the levels `held` does not hold, a held folder's whole
/// subtree skipped. The config's **`"tree"`** object bends it:
/// `"wide_files": N` adds N files under `wide/` on every branch (past the
/// cap, the read says too large without building them); `"extra_gets": N`
/// sends N more `GET <base>/trees/extra` (how a test meets the host's
/// request cap); `"spin": true` never returns (how a test meets the tree
/// pass's time budget). With a base URL each level read is one
/// `GET <base>/trees/<sha>`, how a test counts the levels read.
///
/// # Errors
///
/// [`SourceError::Protocol`] for another repository or a commit the
/// repository does not have; [`SourceError::Unreachable`] when the instance
/// does not answer.
#[cfg(not(any(
    feature = "v1_0",
    feature = "v1_3",
    feature = "v1_5",
    feature = "v1_6",
    feature = "v1_7"
)))]
pub(crate) fn read_tree(
    fixture: &Fixture,
    repository: &str,
    commit: &str,
    held: &knobas_adapter_sdk::HeldTrees,
    cap: u64,
) -> Result<Option<knobas_adapter_sdk::spi::tree::TreeRead>, SourceError> {
    use crate::code;
    use knobas_adapter_sdk::spi::tree::{TreeLevel, TreeRead};
    let knob = |name: &str| fixture.tree.get(name).and_then(serde_json::Value::as_u64);
    if fixture
        .tree
        .get("spin")
        .and_then(serde_json::Value::as_bool)
        == Some(true)
    {
        crate::spin();
    }
    let get = |path: &str| {
        if fixture.base_url.is_empty() {
            return Ok(());
        }
        let url = format!("{}/trees/{path}", fixture.base_url);
        fetch::send(knobas_adapter_sdk::http::Method::Get, &url, b"").map(drop)
    };
    for _ in 0..knob("extra_gets").unwrap_or(0) {
        get("extra")?;
    }
    let key = fixture.key(repository).unwrap_or(repository);
    let branch = (key == code::REPO)
        .then(|| code::tree_ref(key, Some(commit)))
        .flatten()
        .map(|(_, branch)| branch)
        .ok_or_else(|| SourceError::Protocol {
            status: Some(404),
            message: format!("{repository} has no commit {commit}"),
        })?;
    let wide = knob("wide_files").unwrap_or(0);
    let entries = code::tree_entries(branch, wide);
    if entries > cap {
        return Ok(Some(TreeRead::TooLarge {
            entries,
            requests: 0,
        }));
    }
    let (root, all) = code::tree_levels(branch, wide);
    let by_sha: std::collections::HashMap<&str, &TreeLevel> = all
        .iter()
        .map(|level| (level.sha.as_str(), level))
        .collect();
    let mut levels: Vec<TreeLevel> = Vec::new();
    let mut owed = vec![root.as_str()];
    while let Some(sha) = owed.pop() {
        if held.held(sha).is_some() || levels.iter().any(|level| level.sha == sha) {
            continue;
        }
        get(sha)?;
        let level = by_sha[sha];
        owed.extend(
            level
                .entries
                .iter()
                .filter(|entry| entry.is_tree())
                .map(|entry| entry.sha.as_str()),
        );
        levels.push(level.clone());
    }
    Ok(Some(TreeRead::Read {
        root: root.clone(),
        levels,
        requests: 0,
    }))
}

/// What a section draws from a stored tree (#2676): [`crate::code::tree_ask`]
/// for the fixture's own source id, after [`try_send`]ing `/trees/ask`.
#[cfg(not(any(
    feature = "v1_0",
    feature = "v1_3",
    feature = "v1_5",
    feature = "v1_6",
    feature = "v1_7"
)))]
pub(crate) fn tree_ask(
    fixture: &Fixture,
    entity: &str,
    section: Option<&str>,
    payload: &serde_json::Value,
) -> Option<knobas_adapter_sdk::spi::tree::TreeAsk> {
    try_send(fixture, "/trees/ask");
    let key = fixture.key(entity)?;
    crate::code::tree_ask(&fixture.id, key, section, payload)
}

/// With `"tree": {"send": true}`, a drawing call first tries to send
/// `GET <base><path>`, which the host refuses: the call answers all the
/// same, and a test sees the request never arrive.
#[cfg(not(any(
    feature = "v1_0",
    feature = "v1_3",
    feature = "v1_5",
    feature = "v1_6",
    feature = "v1_7"
)))]
fn try_send(fixture: &Fixture, path: &str) {
    if fixture
        .tree
        .get("send")
        .and_then(serde_json::Value::as_bool)
        == Some(true)
        && !fixture.base_url.is_empty()
    {
        let url = format!("{}{path}", fixture.base_url);
        let sent = fetch::send(knobas_adapter_sdk::http::Method::Get, &url, b"");
        knobas_adapter_sdk::log::log(
            knobas_adapter_sdk::log::Level::Info,
            &format!("the drawing call's request to {path}: {:?}", sent.err()),
        );
    }
}

/// A section drawn from a stored tree (#2676): [`crate::code::stored_view`],
/// after [`try_send`]ing `/trees/view`.
#[cfg(not(any(
    feature = "v1_0",
    feature = "v1_3",
    feature = "v1_5",
    feature = "v1_6",
    feature = "v1_7"
)))]
pub(crate) fn tree_view(
    fixture: &Fixture,
    entity: &str,
    section: Option<&str>,
    tree: &knobas_adapter_sdk::spi::tree::StoredTree,
) -> Option<SourceView> {
    try_send(fixture, "/trees/view");
    crate::code::stored_view(fixture.key(entity)?, section, tree)
}

/// A branch's or repository's tree read at `tip` (#2678): the tree that
/// commit holds ([`crate::code::view_at`]). With a base URL it first sends
/// `GET <base>/tips/<tip>`, how a test sees which tip was asked.
///
/// # Errors
///
/// [`SourceError::Protocol`] (404) for a tip that is no commit of the
/// repository, or a section its tree does not have;
/// [`SourceError::Unreachable`] when the instance does not answer.
#[cfg(not(any(
    feature = "v1_0",
    feature = "v1_3",
    feature = "v1_5",
    feature = "v1_6",
    feature = "v1_7"
)))]
pub(crate) fn view_at_tip(
    fixture: &Fixture,
    entity: &str,
    section: Option<&str>,
    tip: &str,
) -> Result<Option<SourceView>, SourceError> {
    if !fixture.base_url.is_empty() {
        let url = format!("{}/tips/{tip}", fixture.base_url);
        fetch::send(knobas_adapter_sdk::http::Method::Get, &url, b"")?;
    }
    let Some(key) = fixture.key(entity) else {
        return Ok(None);
    };
    match crate::code::view_at(key, section, tip) {
        None => Err(SourceError::Protocol {
            status: Some(404),
            message: format!("{entity} has no commit {tip}"),
        }),
        Some(answer) => answer.map(Some).map_err(|message| SourceError::Protocol {
            status: Some(404),
            message,
        }),
    }
}

/// A pull request's *Files* (`diff`) asked with a base URL: first the
/// config's **`"diff_gets"`** `GET <base_url>/pulls/<n>/diff`s, how a test
/// counts what the held-sections pass sends (#2679). None by default.
///
/// # Errors
///
/// [`SourceError::Unreachable`] when the instance does not answer.
#[cfg(not(any(
    feature = "v1_0",
    feature = "v1_3",
    feature = "v1_5",
    feature = "v1_6",
    feature = "v1_7"
)))]
pub(crate) fn diff_gets(
    fixture: &Fixture,
    key: &str,
    section: Option<&str>,
) -> Result<(), SourceError> {
    let Some(number) = crate::code::pull_number(key) else {
        return Ok(());
    };
    if section != Some("diff") || fixture.base_url.is_empty() {
        return Ok(());
    }
    let url = format!("{}/pulls/{number}/diff", fixture.base_url);
    for _ in 0..fixture.diff_gets {
        fetch::send(knobas_adapter_sdk::http::Method::Get, &url, b"")?;
    }
    Ok(())
}

/// This family's keys in the fixture's descriptor: its tree shape (#2675),
/// its trees' sections (#2676) and its held shape (#2679: each open pull
/// request's *Files*), which the host drops from a build older than 1.8.0.
pub(crate) fn describe(descriptor: &mut SourceDescriptor) {
    descriptor.held_shape = Some(DeclaredHeldShape {
        kind: "pr".into(),
        section: "diff".into(),
        state: vec!["state".into()],
        open: "open".into(),
        base: vec!["base_sha".into()],
        head: vec!["head_sha".into()],
        count: Some(vec!["comments".into()]),
    });
    descriptor.tree_sections = Some(DeclaredTreeSections {
        kinds: vec!["repo".into(), "branch".into()],
        sections: TreeSections {
            dir: "files:".into(),
            file: "file:".into(),
        },
    });
    let path = |key: &str| vec![key.to_owned()];
    descriptor.tree_shape = Some(DeclaredTreeShape {
        repository: "repo".into(),
        default_branch: path("default_branch"),
        branch: "branch".into(),
        branch_name: path("name"),
        branch_commit: path("head_sha"),
        pull: Some(DeclaredPullShape {
            kind: "pr".into(),
            head: path("head"),
            state: path("state"),
            open: "open".into(),
        }),
    });
}

pub(crate) mod mirror;
#[cfg(not(any(
    feature = "v1_0",
    feature = "v1_3",
    feature = "v1_5",
    feature = "v1_6",
    feature = "v1_7"
)))]
pub(crate) mod walks;
