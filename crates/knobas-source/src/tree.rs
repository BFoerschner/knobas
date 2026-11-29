//! Stored trees (the stored-trees pass of PR #2479, 2026-11-14; ADR-0041 and
//! ADR-0042 as amended that day): the file list of every branch of every
//! repository, kept in the mirror's `sync` schema so *Files* and *Go to
//! file* draw a branch's tree without asking the forge first.
//!
//! **Kept as git keeps it.** Each directory is one level, stored once by its
//! tree sha; a branch points at its root tree. Two branches that share a
//! directory share its level, so what is stored grows with what differs
//! between branches, not with how many there are.
//!
//! The adapter does three things, all optional and `None` by default:
//!
//! * says where its mirror records keep what the sync's tree pass plans from
//!   ([`TreeShape`], [`Source::tree_shape`](crate::Source::tree_shape));
//! * reads the levels of a commit's tree that the store does not hold
//!   ([`Source::read_tree`](crate::Source::read_tree));
//! * names the stored levels a section of its view draws, and draws it from
//!   them as its own read would ([`Source::tree_ask`](crate::Source::tree_ask),
//!   [`Source::tree_view`](crate::Source::tree_view)).
//!
//! Plain data, as every SPI type: nothing here holds a connection.

use std::collections::HashMap;

/// The most entries one branch's whole tree may hold to be stored, every
/// directory counted as an entry as Gitea's `total_count` counts it. Past
/// it nothing is stored for that tree, its reads stay the forge's, and the
/// tree says so.
pub const TREE_CAP: u64 = 100_000;

/// The most requests one run's tree pass sends: at Gitea's ten a second,
/// half a minute of the quota, which the priority lane gives up to a
/// person's reads whenever they come. An external adapter's one read is
/// held to it too (#2675): the host refuses the requests a tree read sends
/// past it.
pub const REQUESTS_PER_RUN: u32 = 300;

/// Where the mirror's records keep what the tree pass plans from, as paths
/// into each kind's stored payload (`payload #>> path`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeShape {
    /// The repository kind (`repo`), and where its record names its default
    /// branch.
    pub repository: &'static str,
    pub default_branch: &'static [&'static str],
    /// The branch kind (`branch`), and where its record names the branch and
    /// the commit at its head.
    pub branch: &'static str,
    pub branch_name: &'static [&'static str],
    pub branch_commit: &'static [&'static str],
    /// The pull request kind, where the adapter has one, and where its record
    /// names the branch it is opened from and its state, and the state that
    /// is open: what puts a branch ahead in the first fill.
    pub pull: Option<PullShape>,
}

/// Where a pull request's record names its head branch and its state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullShape {
    pub kind: &'static str,
    pub head: &'static [&'static str],
    pub state: &'static [&'static str],
    pub open: &'static str,
}

impl TreeShape {
    /// This shape as a descriptor declares it ([`DeclaredTreeShape`]).
    #[must_use]
    pub fn declared(&self) -> DeclaredTreeShape {
        let path = |p: &[&str]| p.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        DeclaredTreeShape {
            repository: self.repository.to_owned(),
            default_branch: path(self.default_branch),
            branch: self.branch.to_owned(),
            branch_name: path(self.branch_name),
            branch_commit: path(self.branch_commit),
            pull: self.pull.as_ref().map(|pull| DeclaredPullShape {
                kind: pull.kind.to_owned(),
                head: path(pull.head),
                state: path(pull.state),
                open: pull.open.to_owned(),
            }),
        }
    }
}

/// [`TreeShape`] as a descriptor declares it: the descriptor's `tree_shape`
/// (#2675, spec #2638), how an external adapter, which has no
/// `Source::tree_shape` of its own, says where its records keep what the
/// tree pass plans from. Each path is a list of keys into the kind's stored
/// payload (`["commit", "id"]`). [`check`] holds it to its rules (contract
/// battery clause 19).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DeclaredTreeShape {
    pub repository: String,
    pub default_branch: Vec<String>,
    pub branch: String,
    pub branch_name: Vec<String>,
    pub branch_commit: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pull: Option<DeclaredPullShape>,
}

/// [`PullShape`] as a descriptor declares it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DeclaredPullShape {
    pub kind: String,
    pub head: Vec<String>,
    pub state: Vec<String>,
    pub open: String,
}

/// Hold a declared tree shape to its rules: every kind it names is one of
/// `kinds` (the descriptor's `entity_kinds`), every path has at least one
/// key and no blank one, and the open state is not blank.
///
/// # Errors
///
/// The first rule it breaks, in words.
pub fn check(shape: &DeclaredTreeShape, kinds: &[&str]) -> Result<(), String> {
    let kind = |what: &str, kind: &str| {
        if kinds.contains(&kind) {
            Ok(())
        } else {
            Err(format!(
                "{what} {kind:?} is not one of the descriptor's entity_kinds"
            ))
        }
    };
    let path = |what: &str, path: &[String]| {
        if path.is_empty() || path.iter().any(|key| key.trim().is_empty()) {
            Err(format!(
                "{what} {path:?} must name at least one key, none of them blank"
            ))
        } else {
            Ok(())
        }
    };
    kind("repository", &shape.repository)?;
    path("default_branch", &shape.default_branch)?;
    kind("branch", &shape.branch)?;
    path("branch_name", &shape.branch_name)?;
    path("branch_commit", &shape.branch_commit)?;
    if let Some(pull) = &shape.pull {
        kind("pull.kind", &pull.kind)?;
        path("pull.head", &pull.head)?;
        path("pull.state", &pull.state)?;
        if pull.open.trim().is_empty() {
            return Err("pull.open must not be blank".to_owned());
        }
    }
    Ok(())
}

/// One entry of a tree level as git holds it: its name in its directory,
/// its mode (`0o040000` a directory, `0o160000` a submodule, `0o120000` a
/// symlink, any other a file), its size in bytes (a file's; `0` otherwise),
/// and its object's sha.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TreeItem {
    pub name: String,
    pub mode: u32,
    pub size: u64,
    pub sha: String,
}

/// A directory's mode.
pub const MODE_TREE: u32 = 0o040_000;
/// A submodule's mode.
pub const MODE_COMMIT: u32 = 0o160_000;
/// A symlink's mode.
pub const MODE_SYMLINK: u32 = 0o120_000;

impl TreeItem {
    /// Whether this entry is a directory, whose level is stored by its sha.
    #[must_use]
    pub fn is_tree(&self) -> bool {
        self.mode == MODE_TREE
    }
}

/// One level of a tree: its sha and its entries, in git's order.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TreeLevel {
    pub sha: String,
    pub entries: Vec<TreeItem>,
}

/// What [`Source::read_tree`](crate::Source::read_tree) answers for a commit.
///
/// On an external adapter's wire (#2675) it is `{"read": {"root", "levels"}}`
/// or `{"too_large": {"entries"}}`; `requests` may be left out there, since
/// the host counts the requests the read sent itself.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TreeRead {
    /// The commit's root tree, and every level under it the store did not
    /// hold: with the held ones, the whole tree.
    Read {
        root: String,
        levels: Vec<TreeLevel>,
        /// The requests the read sent.
        #[serde(default)]
        requests: u32,
    },
    /// The tree holds more than the cap allowed: `entries` at least.
    TooLarge {
        entries: u64,
        #[serde(default)]
        requests: u32,
    },
}

/// What the store holds that a read can build on: whether it holds the
/// level of a tree sha, and how many entries that tree holds in all (itself
/// and every level below). Handed to [`Source::read_tree`](crate::Source::read_tree)
/// by the tree pass.
pub trait HeldTrees: Send + Sync {
    /// The entries of the tree `sha` and every level below it, where the
    /// store holds it.
    fn held(&self, sha: &str) -> Option<u64>;
    /// Whether the store holds any level of this repository yet, and how
    /// many entries a tree of it held last (the estimate a read weighs a
    /// level-by-level walk against reading the whole tree by).
    fn estimate(&self) -> Option<u64>;
}

/// Where in a tree a section stands.
///
/// On an external adapter's wire (#2676): `{"dir": "src"}`, `"every"`,
/// `{"file": "src/lib.rs"}`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TreePlace {
    /// A directory by its path from the top, `""` the top.
    Dir(String),
    /// Every file of the tree (*Go to file*).
    Every,
    /// A file by its path from the top (the forge-rounds pass, 2026-11-15):
    /// drawn only where its bytes are stored too ([`StoredTree::blobs`]).
    File(String),
}

/// What a section of a view draws from the store, as the adapter names it
/// ([`Source::tree_ask`](crate::Source::tree_ask)): the branch whose stored
/// tree it reads, the commit the section names where it names one (else the
/// branch's head as the mirror holds it), and where in the tree.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TreeAsk {
    /// The branch's entity id.
    pub branch: String,
    #[serde(default)]
    pub commit: Option<String>,
    pub place: TreePlace,
}

/// The stored levels a section draws: the commit and its root tree, every
/// level the section's place needs (a directory's way down from the top, or
/// all of them for [`TreePlace::Every`]) by sha, and the repository's page
/// as the mirror holds it.
///
/// Handed to an external adapter's `tree-view` as its JSON (#2676), the
/// blobs' bytes as arrays of numbers.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct StoredTree {
    pub commit: String,
    pub root: String,
    pub levels: HashMap<String, Vec<TreeItem>>,
    pub repository_url: Option<String>,
    /// The bytes of the files the store holds among those the place needs,
    /// by blob sha (a default branch's README, the forge-rounds pass,
    /// 2026-11-15): whole, never cut.
    pub blobs: HashMap<String, Vec<u8>>,
}

impl StoredTree {
    /// The entries of the directory at `dir` (`""` the top), walked down
    /// from the root by the levels held; `None` where a step is not a
    /// directory of the tree or its level is not here.
    #[must_use]
    pub fn dir(&self, dir: &str) -> Option<&[TreeItem]> {
        let mut level = self.levels.get(&self.root)?;
        for part in dir.split('/').filter(|part| !part.is_empty()) {
            let next = level
                .iter()
                .find(|item| item.name == part && item.is_tree())?;
            level = self.levels.get(&next.sha)?;
        }
        Some(level)
    }

    /// Every entry below the top by its whole path, in git's recursive
    /// order (`git ls-tree -r -t`: a directory before what it holds, each
    /// level in its own order), as Gitea's recursive tree answers it;
    /// `None` where a level under the root is not here.
    #[must_use]
    pub fn walk(&self) -> Option<Vec<(String, &TreeItem)>> {
        let mut out = Vec::new();
        let mut stack: Vec<(String, &[TreeItem], usize)> =
            vec![(String::new(), self.levels.get(&self.root)?.as_slice(), 0)];
        while let Some((dir, level, at)) = stack.pop() {
            let Some(item) = level.get(at) else {
                continue;
            };
            stack.push((dir.clone(), level, at + 1));
            let path = if dir.is_empty() {
                item.name.clone()
            } else {
                format!("{dir}/{}", item.name)
            };
            if item.is_tree() {
                let below = self.levels.get(&item.sha)?;
                out.push((path.clone(), item));
                stack.push((path, below.as_slice(), 0));
            } else {
                out.push((path, item));
            }
        }
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(name: &str, mode: u32, sha: &str) -> TreeItem {
        TreeItem {
            name: name.to_owned(),
            mode,
            size: 1,
            sha: sha.to_owned(),
        }
    }

    fn tree() -> StoredTree {
        StoredTree {
            commit: "c".into(),
            root: "r".into(),
            levels: HashMap::from([
                (
                    "r".to_owned(),
                    vec![
                        item("a", MODE_TREE, "ta"),
                        item("b.txt", 0o100_644, "b1"),
                        item("z", MODE_TREE, "tz"),
                    ],
                ),
                (
                    "ta".to_owned(),
                    vec![item("deep", MODE_TREE, "td"), item("x", 0o100_644, "x1")],
                ),
                ("td".to_owned(), vec![item("y", MODE_SYMLINK, "y1")]),
                ("tz".to_owned(), vec![item("ta-again", MODE_TREE, "ta")]),
            ]),
            repository_url: None,
            blobs: std::collections::HashMap::new(),
        }
    }

    #[test]
    fn a_walk_lists_a_directory_before_what_it_holds_in_each_levels_order() {
        let tree = tree();
        let paths: Vec<String> = tree.walk().unwrap().into_iter().map(|(p, _)| p).collect();
        assert_eq!(
            paths,
            [
                "a",
                "a/deep",
                "a/deep/y",
                "a/x",
                "b.txt",
                "z",
                "z/ta-again",
                "z/ta-again/deep",
                "z/ta-again/deep/y",
                "z/ta-again/x"
            ]
        );
    }

    fn shape() -> DeclaredTreeShape {
        TreeShape {
            repository: "repo",
            default_branch: &["default_branch"],
            branch: "branch",
            branch_name: &["name"],
            branch_commit: &["commit", "id"],
            pull: Some(PullShape {
                kind: "pr",
                head: &["head", "ref"],
                state: &["state"],
                open: "open",
            }),
        }
        .declared()
    }

    #[test]
    fn a_declared_tree_shape_names_declared_kinds_and_paths_of_keys() {
        let kinds = ["repo", "branch", "pr"];
        assert_eq!(check(&shape(), &kinds), Ok(()));
        assert_eq!(shape().branch_commit, ["commit", "id"]);
        let broken = |edit: fn(&mut DeclaredTreeShape)| {
            let mut shape = shape();
            edit(&mut shape);
            check(&shape, &kinds).unwrap_err()
        };
        assert!(broken(|s| s.repository = "repository".into()).contains("repository"));
        assert!(broken(|s| s.branch = "ref".into()).contains("branch \"ref\""));
        assert!(broken(|s| s.pull.as_mut().unwrap().kind = "mr".into()).contains("pull.kind"));
        assert!(broken(|s| s.default_branch.clear()).contains("default_branch"));
        assert!(broken(|s| s.branch_name = vec![" ".into()]).contains("branch_name"));
        assert!(broken(|s| s.branch_commit.clear()).contains("branch_commit"));
        assert!(broken(|s| s.pull.as_mut().unwrap().head.clear()).contains("pull.head"));
        assert!(broken(|s| s.pull.as_mut().unwrap().state.clear()).contains("pull.state"));
        assert!(broken(|s| s.pull.as_mut().unwrap().open = String::new()).contains("pull.open"));
        let mut no_pull = shape();
        no_pull.pull = None;
        assert_eq!(check(&no_pull, &["repo", "branch"]), Ok(()));
    }

    /// The descriptor's key, as an external adapter writes it.
    #[test]
    fn a_declared_tree_shape_reads_from_its_json_without_a_pull() {
        let shape: DeclaredTreeShape = serde_json::from_value(serde_json::json!({
            "repository": "repo", "default_branch": ["default_branch"],
            "branch": "branch", "branch_name": ["name"], "branch_commit": ["head_sha"],
        }))
        .unwrap();
        assert_eq!(shape.pull, None);
        assert_eq!(shape.branch_commit, ["head_sha"]);
        assert!(serde_json::to_value(&shape).unwrap().get("pull").is_none());
    }

    /// A read on an external adapter's wire: the requests may be left out.
    #[test]
    fn a_tree_read_crosses_as_read_or_too_large() {
        let read: TreeRead = serde_json::from_value(serde_json::json!({
            "read": {"root": "r", "levels": [{"sha": "r", "entries": [
                {"name": "a", "mode": 0o100_644, "size": 3, "sha": "b"}
            ]}]}
        }))
        .unwrap();
        assert_eq!(
            read,
            TreeRead::Read {
                root: "r".into(),
                levels: vec![TreeLevel {
                    sha: "r".into(),
                    entries: vec![TreeItem {
                        name: "a".into(),
                        mode: 0o100_644,
                        size: 3,
                        sha: "b".into()
                    }]
                }],
                requests: 0
            }
        );
        let large: TreeRead =
            serde_json::from_value(serde_json::json!({"too_large": {"entries": 7}})).unwrap();
        assert_eq!(
            large,
            TreeRead::TooLarge {
                entries: 7,
                requests: 0
            }
        );
    }

    #[test]
    fn a_directory_is_found_by_its_way_down_and_a_missing_step_is_none() {
        let tree = tree();
        assert_eq!(tree.dir("").unwrap().len(), 3);
        assert_eq!(tree.dir("z/ta-again/deep").unwrap()[0].name, "y");
        assert!(tree.dir("b.txt").is_none(), "a file is no directory");
        assert!(tree.dir("nope").is_none());
        let mut cut = tree.clone();
        cut.levels.remove("td");
        assert!(cut.dir("a/deep").is_none());
        assert!(cut.walk().is_none(), "a level missing is no whole walk");
    }
}
