//! The fixture's code host (#2671, spec #2638): one repository, two
//! branches, a pull request between them and a commit on each, synced when
//! the config says `"code": true`, so every other test's corpus stays as it
//! was. Only the 1.8.0 build has this module, so only it claims the role.
//!
//! The role's reads are answered through `view`, over the functions that
//! cross today: the repository's (and a branch's) tree and files
//! (`repository_tree`, `file_contents`), the pull request's diff with one
//! line thread (`pull_request_diff`, `line_threads`), and a commit's diff
//! (`commit_diff`). `clone_urls` is the descriptor's `clone_from`: the base
//! URL.
//!
//! Keys are Gitea's grammar: `harbour/quay-ops`, `harbour/quay-ops#1`,
//! `harbour/quay-ops@<sha>`, `harbour/quay-ops@refs/heads/<name>`. Section
//! ids are too: `files` (the tree's top), `files:<dir>`, `file:<path>`.

use chrono::{TimeZone, Utc};
use knobas_adapter_sdk::SyncItem;
use knobas_adapter_sdk::spi::diff::{DiffFile, LineComment, LineThread};
use knobas_adapter_sdk::spi::role::RoleClaim;
use knobas_adapter_sdk::spi::tree::{
    MODE_TREE, StoredTree, TreeAsk, TreeItem, TreeLevel, TreePlace,
};
use knobas_adapter_sdk::spi::view::{
    Block, Crumb, EntryKind, Fact, SourceView, TreeEntry, ViewSection,
};
use knobas_adapter_sdk::spi::{
    EntityRef, KindInfo, KindPaths, ListPath, ParentPath, PayloadPath, ReviewSide, StatePath,
    StateValue, Tone,
};

/// The repository's key: `owner/name`.
pub const REPO: &str = "harbour/quay-ops";
/// Its bare name.
const NAME: &str = "quay-ops";
/// Its default branch.
pub const MAIN: &str = "main";
/// The second branch, the pull request's head.
pub const TOPIC: &str = "crane-telemetry";
/// The commit `main` stands at: the handbook, the image and the PDF.
pub const MAIN_SHA: &str = "4f1c2a9e0b7d3c5a8e6f1b2d4c7a9e0f3b5d8c1a";
/// The commit `crane-telemetry` stands at, one past `main`.
pub const TOPIC_SHA: &str = "9b3e7d1f5a2c8e4b6d0f3a7c1e5b9d2f4a8c6e0b";
/// The commit `crane-telemetry` moves to (#2678), which no sync emits: a
/// test moves the mirror's head there, as a run that saw a push would. It
/// adds `telemetry/hoist.toml`.
pub const MOVED_SHA: &str = "c7d2e4f6a8b0c1d3e5f7a9b2c4d6e8f0a1b3c5d7";
/// The tree at [`MOVED_SHA`], as [`files`] names it.
const MOVED: &str = "crane-telemetry@moved";
/// `telemetry/hoist.toml`, added at [`MOVED_SHA`].
const HOIST_TOML: &str = "[hoist-2]\ninterval_secs = 30\n";
/// The pull request's number.
pub const PR_NUMBER: u64 = 1;

/// The README on `main`: a heading, the crane's image by a relative path, and
/// a link to the PDF.
pub const README: &str = "# Quay operations\n\nHow the harbour runs its quay cranes.\n\n![Quay crane 4](docs/crane-4.png)\n\nThe berth manual is [docs/berth-manual.pdf](docs/berth-manual.pdf).\n";
/// The README on `crane-telemetry`: one line more.
const README_TOPIC: &str = "# Quay operations\n\nHow the harbour runs its quay cranes.\n\n![Quay crane 4](docs/crane-4.png)\n\nThe berth manual is [docs/berth-manual.pdf](docs/berth-manual.pdf).\nCrane telemetry is reported every minute.\n";
/// `telemetry/crane.toml`, added on `crane-telemetry`.
const CRANE_TOML: &str = "[crane-4]\ninterval_secs = 60\n";

/// The quay crane's picture the README shows (#2672): a real PNG, so the
/// app draws it.
pub const CRANE_PNG: &[u8] = include_bytes!("../assets/crane-4.png");

/// The berth manual the README links (#2672): a real one-page PDF.
pub const BERTH_PDF: &[u8] = include_bytes!("../assets/berth-manual.pdf");

/// `(path, size, text)` of a tree's files, `None` text for a binary one.
type File = (&'static str, u64, Option<&'static str>);

/// The binary files and their bytes, the same on both branches.
const BINARIES: [(&str, &[u8]); 2] = [
    ("docs/berth-manual.pdf", BERTH_PDF),
    ("docs/crane-4.png", CRANE_PNG),
];

/// The files at a branch's tip, in path order.
fn files(branch: &str) -> Vec<File> {
    let mut files: Vec<File> = vec![
        ("README.md", README.len() as u64, Some(README)),
        ("docs/berth-manual.pdf", BERTH_PDF.len() as u64, None),
        ("docs/crane-4.png", CRANE_PNG.len() as u64, None),
    ];
    if branch == TOPIC || branch == MOVED {
        files[0] = ("README.md", README_TOPIC.len() as u64, Some(README_TOPIC));
        files.push((
            "telemetry/crane.toml",
            CRANE_TOML.len() as u64,
            Some(CRANE_TOML),
        ));
    }
    if branch == MOVED {
        files.push((
            "telemetry/hoist.toml",
            HOIST_TOML.len() as u64,
            Some(HOIST_TOML),
        ));
    }
    files
}

/// The commit the tree [`files`] names for `branch` stands at.
fn sha_of(branch: &str) -> &'static str {
    match branch {
        TOPIC => TOPIC_SHA,
        MOVED => MOVED_SHA,
        _ => MAIN_SHA,
    }
}

/// Where a byte read of `key` at `commit` reads (#2672): the reference it
/// reads at, a full sha or a branch name, and the branch whose files are
/// there. `commit` is a file block's, handed back: a commit's sha or a
/// branch's name; `None` reads at the entity's own reference (the
/// repository's default branch, a branch, a commit). `None` for a key with
/// no tree, or a reference the repository does not have.
pub fn tree_ref(key: &str, commit: Option<&str>) -> Option<(&'static str, &'static str)> {
    let named = match commit {
        Some(commit) => commit.to_owned(),
        None if key == REPO => MAIN.to_owned(),
        None => {
            let rest = key.strip_prefix(&format!("{REPO}@"))?;
            rest.strip_prefix("refs/heads/").unwrap_or(rest).to_owned()
        }
    };
    let ours = key == REPO || key.starts_with(&format!("{REPO}@"));
    if !ours {
        return None;
    }
    [
        (MAIN_SHA, MAIN),
        (TOPIC_SHA, TOPIC),
        (MOVED_SHA, MOVED),
        (MAIN, MAIN),
        (TOPIC, TOPIC),
    ]
    .into_iter()
    .find(|(name, _)| *name == named)
}

/// Whether `reference` is a full commit sha, which no push can move.
pub fn is_sha(reference: &str) -> bool {
    reference.len() == 40 && reference.bytes().all(|b| b.is_ascii_hexdigit())
}

/// The bytes of the file at `path` on `branch`: a text file's text, a
/// binary one's bytes; `None` for a path that is no file there.
pub fn file_bytes(branch: &str, path: &str) -> Option<&'static [u8]> {
    let (_, _, text) = files(branch).into_iter().find(|(p, ..)| *p == path)?;
    match text {
        Some(text) => Some(text.as_bytes()),
        None => BINARIES
            .iter()
            .find(|(p, _)| *p == path)
            .map(|(_, bytes)| *bytes),
    }
}

/// Every file of the tree at `branch` with its bytes (#2680), in path
/// order, with `wide` more under `wide/` as [`tree_levels`] lists them: what
/// the archive of its commit holds, and what a blob read finds.
pub fn tree_files(branch: &str, wide: u64) -> Vec<(String, &'static [u8])> {
    let mut all: Vec<(String, &'static [u8])> = files(branch)
        .into_iter()
        .map(|(path, ..)| {
            (
                path.to_owned(),
                file_bytes(branch, path).unwrap_or_default(),
            )
        })
        .collect();
    all.extend((0..wide).map(|n| (format!("wide/f{n:06}.txt"), WIDE_LINE)));
    all
}

/// The one line every `wide/` file holds.
const WIDE_LINE: &[u8] = b"wide\n";

/// `wanted` of `key`'s tree read at `tip` (#2678): the tree that commit
/// holds, as [`view`] draws a branch's at its head. `None` for a key with no
/// tree or a tip that is no commit of the repository; an error naming a
/// section the tree does not have.
pub fn view_at(key: &str, wanted: Option<&str>, tip: &str) -> Option<Result<SourceView, String>> {
    if !is_sha(tip) {
        return None;
    }
    let (_, revision) = tree_ref(key, Some(tip))?;
    Some(tree_view(revision, wanted).ok_or_else(|| format!("{key} has no section {wanted:?}")))
}

/// `(sha, branch, title, unified diff)` per commit.
const COMMITS: [(&str, &str, &str, &str); 2] = [
    (
        MAIN_SHA,
        MAIN,
        "Add the quay operations handbook",
        "diff --git a/README.md b/README.md\nnew file mode 100644\nindex 0000000..1a2b3c4\n--- /dev/null\n+++ b/README.md\n@@ -0,0 +1,7 @@\n+# Quay operations\n+\n+How the harbour runs its quay cranes.\n+\n+![Quay crane 4](docs/crane-4.png)\n+\n+The berth manual is [docs/berth-manual.pdf](docs/berth-manual.pdf).\ndiff --git a/docs/berth-manual.pdf b/docs/berth-manual.pdf\nnew file mode 100644\nindex 0000000..2b3c4d5\nBinary files /dev/null and b/docs/berth-manual.pdf differ\ndiff --git a/docs/crane-4.png b/docs/crane-4.png\nnew file mode 100644\nindex 0000000..3c4d5e6\nBinary files /dev/null and b/docs/crane-4.png differ\n",
    ),
    (
        TOPIC_SHA,
        TOPIC,
        "Report crane telemetry every minute",
        TOPIC_DIFF,
    ),
];

/// What `crane-telemetry` changes over `main`: the pull request's two files.
const TOPIC_DIFF: &str = "diff --git a/README.md b/README.md\nindex 1a2b3c4..4d5e6f7 100644\n--- a/README.md\n+++ b/README.md\n@@ -5,3 +5,4 @@\n ![Quay crane 4](docs/crane-4.png)\n \n The berth manual is [docs/berth-manual.pdf](docs/berth-manual.pdf).\n+Crane telemetry is reported every minute.\ndiff --git a/telemetry/crane.toml b/telemetry/crane.toml\nnew file mode 100644\nindex 0000000..5e6f708\n--- /dev/null\n+++ b/telemetry/crane.toml\n@@ -0,0 +1,2 @@\n+[crane-4]\n+interval_secs = 60\n";

pub fn kinds() -> [KindInfo; 4] {
    let kind = |id: &str, label: &str, plural: &str, monogram: &str| KindInfo {
        id: id.into(),
        label: label.into(),
        plural: plural.into(),
        monogram: monogram.into(),
        full_sync_exhaustive: true,
        refreshes: true,
        title_stays_in_mirror: false,
        searchable: true,
    };
    [
        kind("repo", "Repository", "Repositories", "RP"),
        kind("branch", "Branch", "Branches", "BR"),
        kind("pr", "Pull request", "Pull requests", "PR"),
        kind("commit", "Commit", "Commits", "CM"),
    ]
}

/// Every path the code-host minimum requires, each landing on the payloads
/// [`items`] writes. A parent is the repository object, named by its
/// `full_name` and its bare `name`, as Gitea's are.
pub fn payload_paths() -> [KindPaths; 4] {
    let in_repo = || {
        vec![ParentPath {
            kind: "repo".into(),
            at: PayloadPath::of(["repository"]),
            names: vec![PayloadPath::of(["full_name"]), PayloadPath::of(["name"])],
            key: Vec::new(),
        }]
    };
    let at = |key: &str| vec![PayloadPath::of([key])];
    [
        KindPaths {
            kind: "repo".into(),
            default_branch: at("default_branch"),
            ..KindPaths::default()
        },
        KindPaths {
            kind: "branch".into(),
            parent: in_repo(),
            commit: at("head_sha"),
            default_branch: at("default_branch"),
            ..KindPaths::default()
        },
        KindPaths {
            kind: "pr".into(),
            parent: in_repo(),
            state: vec![StatePath {
                at: PayloadPath::of(["state"]),
                open: false,
                text_at: None,
                values: vec![
                    StateValue::of("open", Tone::Info),
                    StateValue::of("merged", Tone::Ok),
                    StateValue::of("closed", Tone::Muted),
                ],
            }],
            head: at("head"),
            base: at("base"),
            commit: at("head_sha"),
            reviewers: vec![ListPath {
                at: PayloadPath::of(["reviewers"]),
                entry: PayloadPath::of(["login"]),
            }],
            merged: at("merged"),
            ..KindPaths::default()
        },
        KindPaths {
            kind: "commit".into(),
            parent: in_repo(),
            commit: at("sha"),
            ..KindPaths::default()
        },
    ]
}

/// The code-host claim: every read of the minimum, spelled out as the other
/// role corpora spell theirs. Not read from `role::minimum`: that links the
/// whole minimum table into the component, whose wiki writes spell
/// `update_page` a second time, and the install and update tests that patch
/// the descriptor's one `update_page` (#2658) then find two. A read added to
/// the minimum fails
/// `code_host::the_fixture_claims_the_code_host_and_passes_install_s_role_check`.
pub fn role() -> RoleClaim {
    RoleClaim::new(
        knobas_adapter_sdk::spi::role::CODE_HOST,
        [
            "pull_request_diff",
            "commit_diff",
            "repository_tree",
            "file_contents",
            "line_threads",
            knobas_adapter_sdk::spi::role::CLONE_URLS,
        ],
    )
}

fn branch_key(name: &str) -> String {
    format!("{REPO}@refs/heads/{name}")
}

fn repository() -> serde_json::Value {
    serde_json::json!({ "full_name": REPO, "name": NAME })
}

/// The repository, its branches, its pull request and its commits, in that
/// order.
pub fn items(source: &str) -> Vec<SyncItem> {
    let item = |key: String, kind: &str, title: &str, payload: serde_json::Value| SyncItem {
        entity: EntityRef::new(source, &key),
        kind: kind.into(),
        title: title.into(),
        body_text: String::new(),
        author: Some("harbourmaster".into()),
        updated_at: Utc.with_ymd_and_hms(2026, 10, 18, 9, 8, 0).single(),
        payload,
        web_url: None,
        deleted: false,
    };
    let mut items = vec![item(
        REPO.into(),
        "repo",
        REPO,
        serde_json::json!({ "full_name": REPO, "name": NAME, "default_branch": MAIN }),
    )];
    for (name, sha) in [(MAIN, MAIN_SHA), (TOPIC, TOPIC_SHA)] {
        items.push(item(
            branch_key(name),
            "branch",
            name,
            serde_json::json!({
                "name": name,
                "repository": repository(),
                "head_sha": sha,
                "default_branch": MAIN,
            }),
        ));
    }
    items.push(pull(source, PR_NUMBER));
    for (sha, branch, title, _) in COMMITS {
        items.push(item(
            format!("{REPO}@{sha}"),
            "commit",
            title,
            serde_json::json!({ "sha": sha, "repository": repository(), "branch": branch, "message": title }),
        ));
    }
    items
}

/// Pull request `number` of the repository, open from `crane-telemetry`
/// into `main`: the merge base and the head are what the descriptor's
/// `held_shape` plans from (#2679), its `comments` the count.
pub fn pull(source: &str, number: u64) -> SyncItem {
    SyncItem {
        entity: EntityRef::new(source, &format!("{REPO}#{number}")),
        kind: "pr".into(),
        title: "Report crane telemetry every minute".into(),
        body_text: String::new(),
        author: Some("harbourmaster".into()),
        updated_at: Utc.with_ymd_and_hms(2026, 10, 18, 9, 8, 0).single(),
        payload: serde_json::json!({
            "number": number,
            "repository": repository(),
            "state": "open",
            "head": TOPIC,
            "base": MAIN,
            "head_sha": TOPIC_SHA,
            "base_sha": MAIN_SHA,
            "comments": 1,
            "reviewers": [{ "login": "pilot-ana" }],
            "merged": false,
        }),
        web_url: None,
        deleted: false,
    }
}

/// The number of a pull request's key, `harbour/quay-ops#<n>`.
pub fn pull_number(key: &str) -> Option<u64> {
    key.strip_prefix(&format!("{REPO}#"))?
        .parse()
        .ok()
        .filter(|n| *n >= 1)
}

fn section(id: &str, title: &str, blocks: Vec<Block>) -> ViewSection {
    ViewSection {
        id: id.into(),
        title: title.into(),
        count: None,
        deferred: false,
        blocks,
    }
}

/// The view of a key of this source: a repository's or a branch's tree, the
/// pull request's overview and diff, a commit's diff. `None` for any other
/// key; an error naming a section the entity does not have.
pub fn view(key: &str, wanted: Option<&str>) -> Option<Result<SourceView, String>> {
    let missing = || Err(format!("{key} has no section {wanted:?}"));
    if key == REPO {
        return Some(tree_view(MAIN, wanted).map_or_else(missing, Ok));
    }
    if let Some(name) = key.strip_prefix(&format!("{REPO}@refs/heads/")) {
        if name != MAIN && name != TOPIC {
            return None;
        }
        return Some(tree_view(name, wanted).map_or_else(missing, Ok));
    }
    if pull_number(key).is_some() {
        return Some(match wanted {
            None => Ok(SourceView::new(vec![
                section(
                    "overview",
                    "Overview",
                    vec![
                        Block::Facts {
                            facts: vec![fact("From", TOPIC), fact("Into", MAIN)],
                        },
                        Block::Text {
                            text: "Crane 4 reports its telemetry every minute.".into(),
                            markdown: true,
                        },
                    ],
                ),
                ViewSection {
                    count: Some(2),
                    deferred: true,
                    blocks: Vec::new(),
                    ..section("diff", "Files", Vec::new())
                },
            ])),
            Some("diff") => Ok(SourceView::new(vec![ViewSection {
                count: Some(2),
                ..section("diff", "Files", vec![pr_diff()])
            }])),
            Some(_) => missing(),
        });
    }
    let sha = key.strip_prefix(&format!("{REPO}@"))?;
    let (_, _, title, diff) = COMMITS.iter().find(|(s, ..)| *s == sha)?;
    Some(match wanted {
        None => Ok(SourceView::new(vec![section(
            "commit",
            title,
            vec![
                Block::Facts {
                    facts: vec![fact("Commit", sha)],
                },
                diff_block(knobas_adapter_sdk::spi::diff::parse(diff)),
            ],
        )])),
        Some(_) => missing(),
    })
}

fn fact(label: &str, value: &str) -> Fact {
    Fact {
        label: label.into(),
        value: value.into(),
        tone: None,
        account: None,
    }
}

fn diff_block(files: Vec<DiffFile>) -> Block {
    Block::Diff {
        files,
        truncated: false,
        commentable: None,
        gone: Vec::new(),
        range: None,
    }
}

/// The pull request's two files, with one thread on the README's new line.
fn pr_diff() -> Block {
    pr_diff_of(TOPIC_DIFF)
}

/// Each file the pull request changes and its part of the diff, in the
/// diff's order (#2677): what a follow-up fetches behind its page.
pub fn pr_file_diffs() -> Vec<(String, String)> {
    TOPIC_DIFF
        .split_inclusive('\n')
        .fold(Vec::<String>::new(), |mut parts, line| {
            match parts.last_mut() {
                Some(part) if !line.starts_with("diff --git ") => part.push_str(line),
                _ => parts.push(line.to_owned()),
            }
            parts
        })
        .into_iter()
        .map(|part| {
            let path = knobas_adapter_sdk::spi::diff::parse(&part)
                .first()
                .map(|file| file.path.clone())
                .unwrap_or_default();
            (path, part)
        })
        .collect()
}

/// The pull request's *Files* section drawn from `diff`, with its thread.
pub fn pr_files_section(diff: &str) -> SourceView {
    SourceView::new(vec![ViewSection {
        count: Some(2),
        ..section("diff", "Files", vec![pr_diff_of(diff)])
    }])
}

/// `diff`'s files, with one thread on the README's new line.
fn pr_diff_of(diff: &str) -> Block {
    let mut files = knobas_adapter_sdk::spi::diff::parse(diff);
    files[0].threads.push(LineThread {
        side: ReviewSide::New,
        line: 8,
        outdated: false,
        comments: vec![LineComment {
            author: "pilot-ana".into(),
            author_name: Some("Ana Pilot".into()),
            body: "Every minute is enough for crane 4.".into(),
            at: Some("2026-10-18T09:10:00Z".into()),
        }],
        id: Some("thread-1".into()),
        resolved_by: None,
        resolved_by_name: None,
        replies: false,
        commit: Some(TOPIC_SHA.into()),
        hunk: None,
    });
    diff_block(files)
}

/// The tree at `branch` as one section, `files`, under the section asked
/// for: the top (`None` or `files`), a folder (`files:<dir>`), a file
/// (`file:<path>`). `None` for a section the tree does not hold.
fn tree_view(branch: &str, wanted: Option<&str>) -> Option<SourceView> {
    let files = files(branch);
    let sha = sha_of(branch);
    let trail_to = |path: &str| -> Vec<Crumb> {
        let mut trail = vec![Crumb {
            name: NAME.into(),
            section: "files".into(),
        }];
        let parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
        for (n, part) in parts.iter().enumerate() {
            let so_far = parts[..=n].join("/");
            let is_file = n + 1 == parts.len() && files.iter().any(|(p, ..)| *p == so_far);
            trail.push(Crumb {
                name: (*part).into(),
                section: if is_file {
                    format!("file:{so_far}")
                } else {
                    format!("files:{so_far}")
                },
            });
        }
        trail
    };
    let block = match wanted {
        None | Some("files") => listing("", &files, trail_to(""), sha)?,
        Some(PATHS) => every(
            files
                .iter()
                .map(|(path, size, _)| ((*path).to_owned(), *size)),
            sha,
        ),
        Some(other) if other.starts_with("files:") => {
            let dir = &other["files:".len()..];
            listing(dir, &files, trail_to(dir), sha)?
        }
        Some(other) if other.starts_with("file:") => {
            let path = &other["file:".len()..];
            let (_, size, text) = files.iter().find(|(p, ..)| *p == path)?;
            Block::File {
                trail: trail_to(path),
                path: path.into(),
                text: text.unwrap_or_default().into(),
                language: path.ends_with(".md").then(|| "markdown".into()),
                size: *size,
                truncated: false,
                binary: text.is_none(),
                url: None,
                sha: None,
                commit: Some(sha.into()),
            }
        }
        Some(_) => return None,
    };
    Some(SourceView::new(vec![section(
        "files",
        "Files",
        vec![block],
    )]))
}

/// One folder's entries, folders first, each in name order; `None` for a
/// folder no file sits in.
fn listing(dir: &str, files: &[File], trail: Vec<Crumb>, sha: &str) -> Option<Block> {
    let prefix = if dir.is_empty() {
        String::new()
    } else {
        format!("{dir}/")
    };
    let mut dirs: Vec<String> = Vec::new();
    let mut entries: Vec<TreeEntry> = Vec::new();
    for (path, size, _) in files {
        let Some(rest) = path.strip_prefix(&prefix) else {
            continue;
        };
        match rest.split_once('/') {
            Some((folder, _)) => {
                if !dirs.iter().any(|d| d == folder) {
                    dirs.push(folder.to_owned());
                }
            }
            None => entries.push(TreeEntry {
                name: rest.into(),
                kind: EntryKind::File,
                size: Some(*size),
                section: Some(format!("file:{path}")),
            }),
        }
    }
    if dirs.is_empty() && entries.is_empty() {
        return None;
    }
    dirs.sort();
    entries.sort_by(|a, b| a.name.cmp(&b.name));
    let folders = dirs.into_iter().map(|d| TreeEntry {
        section: Some(format!("files:{prefix}{d}")),
        name: d,
        kind: EntryKind::Dir,
        size: None,
    });
    Some(Block::Tree {
        trail,
        entries: folders.chain(entries).collect(),
        truncated: false,
        url: None,
        paths: Some(PATHS.into()),
        commit: Some(sha.into()),
        read_alone: None,
    })
}

/// The section that lists every file of a tree (*Go to file*, #2676).
pub const PATHS: &str = "paths";

/// Every file of a tree by its whole path, in the order given: what
/// [`PATHS`] draws, from the source's files or from a stored tree.
fn every(files: impl Iterator<Item = (String, u64)>, sha: &str) -> Block {
    Block::Tree {
        trail: vec![Crumb {
            name: NAME.into(),
            section: "files".into(),
        }],
        entries: files
            .map(|(path, size)| TreeEntry {
                section: Some(format!("file:{path}")),
                name: path,
                kind: EntryKind::File,
                size: Some(size),
            })
            .collect(),
        truncated: false,
        url: None,
        paths: None,
        commit: Some(sha.into()),
        read_alone: None,
    }
}

/// The crumbs from the tree's top to `path`, its last a file's when
/// `is_file`.
fn trail(path: &str, is_file: bool) -> Vec<Crumb> {
    let mut trail = vec![Crumb {
        name: NAME.into(),
        section: "files".into(),
    }];
    let parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
    for (n, part) in parts.iter().enumerate() {
        let so_far = parts[..=n].join("/");
        trail.push(Crumb {
            name: (*part).into(),
            section: if is_file && n + 1 == parts.len() {
                format!("file:{so_far}")
            } else {
                format!("files:{so_far}")
            },
        });
    }
    trail
}

/// What `section` of `key`'s view draws from a stored tree (#2676): the
/// branch (a repository's default branch, by its record), no commit, since
/// the fixture's ids name none, and the place: the top or a folder
/// (`files`, `files:<dir>`), every file (`paths`) or a file (`file:<path>`).
/// `None` for another key or section, and for the whole view.
pub fn tree_ask(
    source: &str,
    key: &str,
    section: Option<&str>,
    payload: &serde_json::Value,
) -> Option<TreeAsk> {
    let branch = if key == REPO {
        payload.get("default_branch")?.as_str()?.to_owned()
    } else {
        key.strip_prefix(&format!("{REPO}@refs/heads/"))?.to_owned()
    };
    let place = match section? {
        "files" => TreePlace::Dir(String::new()),
        PATHS => TreePlace::Every,
        other => match (other.strip_prefix("files:"), other.strip_prefix("file:")) {
            (Some(dir), _) if !dir.is_empty() => TreePlace::Dir(dir.to_owned()),
            (_, Some(path)) if !path.is_empty() => TreePlace::File(path.to_owned()),
            _ => return None,
        },
    };
    Some(TreeAsk {
        branch: format!("{source}:{}", branch_key(&branch)),
        commit: None,
        place,
    })
}

/// `section` of `key`'s view drawn from `tree`, as [`view`] draws it at the
/// same commit: a folder's listing from its level, every file in git's
/// order, a file from its stored bytes. `None` where the levels do not hold
/// the place, or a file's bytes are not stored.
pub fn stored_view(key: &str, section: Option<&str>, tree: &StoredTree) -> Option<SourceView> {
    let ask = tree_ask(
        "",
        key,
        section,
        &serde_json::json!({ "default_branch": MAIN }),
    )?;
    let sha = tree.commit.as_str();
    let block = match &ask.place {
        TreePlace::Dir(dir) => {
            let prefix = if dir.is_empty() {
                String::new()
            } else {
                format!("{dir}/")
            };
            let level = tree.dir(dir)?;
            let mut folders: Vec<&TreeItem> = level.iter().filter(|i| i.is_tree()).collect();
            let mut files: Vec<&TreeItem> = level.iter().filter(|i| !i.is_tree()).collect();
            folders.sort_by(|a, b| a.name.cmp(&b.name));
            files.sort_by(|a, b| a.name.cmp(&b.name));
            let entries = folders
                .into_iter()
                .map(|item| TreeEntry {
                    section: Some(format!("files:{prefix}{}", item.name)),
                    name: item.name.clone(),
                    kind: EntryKind::Dir,
                    size: None,
                })
                .chain(files.into_iter().map(|item| TreeEntry {
                    section: Some(format!("file:{prefix}{}", item.name)),
                    name: item.name.clone(),
                    kind: EntryKind::File,
                    size: Some(item.size),
                }))
                .collect();
            Block::Tree {
                trail: trail(dir, false),
                entries,
                truncated: false,
                url: None,
                paths: Some(PATHS.into()),
                commit: Some(sha.into()),
                read_alone: None,
            }
        }
        TreePlace::Every => every(
            tree.walk()?
                .into_iter()
                .filter(|(_, item)| !item.is_tree())
                .map(|(path, item)| (path, item.size)),
            sha,
        ),
        TreePlace::File(path) => {
            let (dir, name) = path.rsplit_once('/').unwrap_or(("", path.as_str()));
            let item = tree.dir(dir)?.iter().find(|item| item.name == name)?;
            let bytes = tree.blobs.get(&item.sha)?;
            let text = std::str::from_utf8(bytes).ok();
            Block::File {
                trail: trail(path, true),
                path: path.clone(),
                text: text.unwrap_or_default().into(),
                language: path.ends_with(".md").then(|| "markdown".into()),
                size: item.size,
                truncated: false,
                binary: text.is_none(),
                url: None,
                sha: None,
                commit: Some(sha.into()),
            }
        }
    };
    Some(SourceView::new(vec![section_of(block)]))
}

fn section_of(block: Block) -> ViewSection {
    section("files", "Files", vec![block])
}

/// A file's mode, as git keeps a file that is no link and not executable.
pub const MODE_FILE: u32 = 0o100_644;

/// A stand-in for git's object id (#2675): 40 hex digits from `bytes`, the
/// same for the same bytes, so a folder both branches hold has one sha and
/// is stored once. Not git's SHA-1: the fixture has no hasher, and only
/// sameness matters here.
pub fn object_id(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(40);
    for seed in [
        0x811c_9dc5_u32,
        0x0100_0193,
        0x2675_0001,
        0x9e37_79b9,
        0x85eb_ca6b,
    ] {
        let mut hash = seed;
        for byte in bytes {
            hash ^= u32::from(*byte);
            hash = hash.wrapping_mul(0x0100_0193);
        }
        out.push_str(&format!("{hash:08x}"));
    }
    out
}

/// The tree at `branch` as git keeps it (#2675): its root's sha and every
/// level, each by its sha, entries in name order. `wide` adds a folder
/// `wide/` of that many one-line files (`f000000.txt`...), for a tree past
/// the stored cap or one *Go to file* walks at size.
pub fn tree_levels(branch: &str, wide: u64) -> (String, Vec<TreeLevel>) {
    let mut blobs: Vec<(String, u64, String)> = files(branch)
        .into_iter()
        .map(|(path, size, _)| {
            let bytes = file_bytes(branch, path).unwrap_or_default();
            (path.to_owned(), size, object_id(bytes))
        })
        .collect();
    let line = object_id(WIDE_LINE);
    blobs.extend((0..wide).map(|n| (format!("wide/f{n:06}.txt"), 5, line.clone())));
    let mut levels = Vec::new();
    let root = level("", &blobs, &mut levels);
    (root, levels)
}

/// The entries in all of the tree at `branch` with `wide` more files, each
/// folder counted as one, as `TREE_CAP` counts them.
pub fn tree_entries(branch: &str, wide: u64) -> u64 {
    let mut folders: Vec<String> = Vec::new();
    for (path, ..) in files(branch) {
        let mut at = 0;
        while let Some(slash) = path[at..].find('/') {
            let folder = &path[..at + slash];
            if !folders.iter().any(|f| f == folder) {
                folders.push(folder.to_owned());
            }
            at += slash + 1;
        }
    }
    let wide_folder = u64::from(wide > 0);
    files(branch).len() as u64 + folders.len() as u64 + wide + wide_folder
}

/// The level of the folder `dir` (`""` the top) of `blobs` and of every
/// folder under it, pushed onto `levels` below-first; its sha.
fn level(dir: &str, blobs: &[(String, u64, String)], levels: &mut Vec<TreeLevel>) -> String {
    let prefix = if dir.is_empty() {
        String::new()
    } else {
        format!("{dir}/")
    };
    let mut entries: Vec<TreeItem> = Vec::new();
    let mut folders: Vec<&str> = Vec::new();
    for (path, size, sha) in blobs {
        let Some(rest) = path.strip_prefix(&prefix) else {
            continue;
        };
        match rest.split_once('/') {
            Some((folder, _)) => {
                if !folders.contains(&folder) {
                    folders.push(folder);
                }
            }
            None => entries.push(TreeItem {
                name: rest.to_owned(),
                mode: MODE_FILE,
                size: *size,
                sha: sha.clone(),
            }),
        }
    }
    for folder in folders {
        let sha = level(&format!("{prefix}{folder}"), blobs, levels);
        entries.push(TreeItem {
            name: folder.to_owned(),
            mode: MODE_TREE,
            size: 0,
            sha,
        });
    }
    entries.sort_by(|a, b| a.name.cmp(&b.name));
    let mut said = String::new();
    for entry in &entries {
        said.push_str(&format!("{:o} {} {}\n", entry.mode, entry.name, entry.sha));
    }
    let sha = object_id(said.as_bytes());
    levels.push(TreeLevel {
        sha: sha.clone(),
        entries,
    });
    sha
}
