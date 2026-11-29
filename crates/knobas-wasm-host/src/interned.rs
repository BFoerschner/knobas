//! Strings an external adapter's descriptor declares, made `'static` once
//! (#2675): the SPI's shapes the sync's passes plan from
//! (`knobas_source::tree::TreeShape`, `knobas_source::held::HeldShape`) and the kind a mirror listing holds
//! (#2677) are `&'static str`s, as a built-in's constants are, and a
//! component's are read at run time.
//!
//! Each distinct string and path is leaked once for the life of the
//! process and handed out again after, so building a source again (every
//! read layer and the scheduler build their own) costs nothing more. What
//! is kept is bounded by what the installed adapters declare.

use std::collections::HashSet;
use std::sync::{Mutex, OnceLock, PoisonError};

use knobas_source::held::{DeclaredHeldShape, HeldShape};
use knobas_source::tree::{DeclaredTreeShape, PullShape, TreeShape};

fn strings() -> &'static Mutex<HashSet<&'static str>> {
    static STRINGS: OnceLock<Mutex<HashSet<&'static str>>> = OnceLock::new();
    STRINGS.get_or_init(Default::default)
}

fn paths() -> &'static Mutex<HashSet<&'static [&'static str]>> {
    static PATHS: OnceLock<Mutex<HashSet<&'static [&'static str]>>> = OnceLock::new();
    PATHS.get_or_init(Default::default)
}

/// `text`, `'static`: the one copy kept of it.
pub(crate) fn str(text: &str) -> &'static str {
    let mut strings = strings().lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(kept) = strings.get(text) {
        return kept;
    }
    let kept: &'static str = Box::leak(text.to_owned().into_boxed_str());
    strings.insert(kept);
    kept
}

/// `keys`, `'static`: the one copy kept of the path.
pub(crate) fn path(keys: &[String]) -> &'static [&'static str] {
    let keys: Vec<&'static str> = keys.iter().map(|key| str(key)).collect();
    let mut paths = paths().lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(kept) = paths.get(keys.as_slice()) {
        return kept;
    }
    let kept: &'static [&'static str] = Box::leak(keys.into_boxed_slice());
    paths.insert(kept);
    kept
}

/// The tree shape a descriptor declares, as the tree pass reads one.
pub(crate) fn tree_shape(declared: &DeclaredTreeShape) -> TreeShape {
    TreeShape {
        repository: str(&declared.repository),
        default_branch: path(&declared.default_branch),
        branch: str(&declared.branch),
        branch_name: path(&declared.branch_name),
        branch_commit: path(&declared.branch_commit),
        pull: declared.pull.as_ref().map(|pull| PullShape {
            kind: str(&pull.kind),
            head: path(&pull.head),
            state: path(&pull.state),
            open: str(&pull.open),
        }),
    }
}

/// The held shape a descriptor declares, as the held-sections pass reads
/// one (#2679).
pub(crate) fn held_shape(declared: &DeclaredHeldShape) -> HeldShape {
    HeldShape {
        kind: str(&declared.kind),
        section: str(&declared.section),
        state: path(&declared.state),
        open: str(&declared.open),
        base: path(&declared.base),
        head: path(&declared.head),
        count: declared.count.as_deref().map(path),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_string_or_path_asked_again_is_the_copy_kept_the_first_time() {
        let first = str("default_branch-2675");
        let again = str(&String::from("default_branch-2675"));
        assert!(std::ptr::eq(first, again));
        let keys = vec!["commit".to_owned(), "id-2675".to_owned()];
        let first = path(&keys);
        assert_eq!(first, ["commit", "id-2675"]);
        assert!(std::ptr::eq(first, path(&keys.clone())));
    }

    #[test]
    fn a_declared_shape_reads_back_as_it_was_declared() {
        let declared = DeclaredTreeShape {
            repository: "repo".into(),
            default_branch: vec!["default_branch".into()],
            branch: "branch".into(),
            branch_name: vec!["name".into()],
            branch_commit: vec!["head_sha".into()],
            pull: Some(knobas_source::tree::DeclaredPullShape {
                kind: "pr".into(),
                head: vec!["head".into()],
                state: vec!["state".into()],
                open: "open".into(),
            }),
        };
        assert_eq!(tree_shape(&declared).declared(), declared);
    }
}
