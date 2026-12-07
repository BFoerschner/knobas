//! Reading code (issue #711, spec #701 workflow 11): the *Files* tab of a
//! repository's view (at its default branch) and a branch's (at that branch).
//!
//! The tab is deferred and lists the top directory; a directory and a file are
//! each a section of their own, named by an id that carries the path
//! (`files:src/lib`, `file:src/lib.rs`), read with `view(entity, section)`
//! and drawn in the same tab. Listings come from `contents/{path}?ref=`, files
//! from `raw/{path}?ref=` (Gitea 1.27.3's routes; `tests/live_gitea.rs`
//! re-asserts them against the seeded repository).
//!
//! A branch's and a repository's tree are read at the commit their tip is
//! (#2241): an id without a sha reads the tip first, and every id the answer
//! hands out names it (`files@{sha}:src`, `file@{sha}:src/lib.rs`), so a
//! file opened from the tree reads nothing but itself.

use knobas_source::view::{Block, Crumb, EntryKind, FileBytes, SourceView, ViewSection};
use knobas_source::{Source, SourceError};
use serde_json::{Value, json};
use wiremock::matchers::{header, method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

use crate::support::{TOKEN, instance, write_probe};

const REPO: &str = "/api/v1/repos/tidewater/payout-service";
const ENTITY: &str = "gitea:tidewater/payout-service";
const BRANCH: &str = "gitea:tidewater/payout-service@refs/heads/feature/PAY-231-sepa-retry";
const WEB: &str = "https://gitea.example/tidewater/payout-service";

fn record(empty: bool) -> Value {
    json!({
        "full_name": "tidewater/payout-service", "default_branch": "main",
        "html_url": WEB, "private": true, "internal": false, "empty": empty,
        "mirror": false, "has_pull_requests": true,
        "stars_count": 0, "forks_count": 0, "size": 12
    })
}

fn entry(name: &str, path: &str, kind: &str, size: u64) -> Value {
    json!({ "name": name, "path": path, "type": kind, "size": size })
}

async fn gitea() -> MockServer {
    let server = MockServer::builder().start().await;
    Mock::given(method("GET"))
        .and(path(REPO))
        .and(header("Authorization", format!("token {TOKEN}").as_str()))
        .respond_with(ResponseTemplate::new(200).set_body_json(record(false)))
        .mount(&server)
        .await;
    for branch in ["main", "feature/PAY-231-sepa-retry"] {
        Mock::given(method("GET"))
            .and(path(format!(
                "{REPO}/branches/{}",
                branch.replace('/', "%2F")
            )))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "name": branch, "protected": false, "commit": { "id": tip(branch) }
            })))
            .mount(&server)
            .await;
    }
    server
}

/// The commit `branches/{at}` names as a branch's tip: 40 hex digits folded
/// from its name. A whole sha is its own.
fn tip(at: &str) -> String {
    if at.len() == 40 && at.chars().all(|c| c.is_ascii_hexdigit()) {
        return at.to_owned();
    }
    let fold = |seed: u64| {
        at.bytes().fold(seed, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
        })
    };
    format!("{:016x}{:016x}{:08x}", fold(7), fold(8), fold(9) as u32)
}

/// Gitea's page of `path` at `at`'s commit, as its entries name it.
fn page_at(at: &str, path: &str) -> String {
    format!("{WEB}/src/commit/{}/{path}", tip(at))
}

/// `raw/{file}?ref={at}` answers `body`, and the file's own
/// `contents-ext/{file}?ref={at}` entry its size and [`blob`]`(file, at)`.
async fn raw(server: &MockServer, file: &str, at: &str, body: Vec<u8>) {
    own_entry(server, file, at, body.len() as u64).await;
    raw_only(server, file, at, body).await;
}

/// `raw/{file}?ref={at}` answers `body`, and nothing else is mounted.
async fn raw_only(server: &MockServer, file: &str, at: &str, body: Vec<u8>) {
    Mock::given(method("GET"))
        .and(path(format!("{REPO}/raw/{file}")))
        .and(query_param("ref", tip(at).as_str()))
        .and(header("Authorization", format!("token {TOKEN}").as_str()))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(body))
        .mount(server)
        .await;
}

/// `contents-ext/{file}?ref={at}` answers the file's own entry, without
/// its bytes: `size`, and [`blob`]`(file, at)` as its sha.
async fn own_entry(server: &MockServer, file: &str, at: &str, size: u64) {
    Mock::given(method("GET"))
        .and(path(format!("{REPO}/contents-ext/{file}")))
        .and(query_param("ref", tip(at).as_str()))
        .and(header("Authorization", format!("token {TOKEN}").as_str()))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({ "file_contents": own(file, at, size) })),
        )
        .mount(server)
        .await;
}

/// The entry [`own_entry`] answers for `file` at `at`.
fn own(file: &str, at: &str, size: u64) -> Value {
    let name = file.rsplit('/').next().unwrap_or(file);
    let mut own = entry(name, file, "file", size);
    own["sha"] = json!(blob(file, at));
    own["html_url"] = json!(page_at(at, file));
    own
}

/// The blob sha [`own_entry`] gives `file` at `at`: 40 hex digits folded
/// from both names, so a sha read at the wrong ref shows.
fn blob(file: &str, at: &str) -> String {
    let fold = |seed: u64| {
        format!("{file}@{at}").bytes().fold(seed, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
        })
    };
    format!("{:016x}{:016x}{:08x}", fold(1), fold(2), fold(3) as u32)
}

fn source(server: &MockServer) -> Box<dyn Source> {
    knobas_source_gitea::build(instance(server.uri(), TOKEN, json!({}))).expect("builds")
}

async fn read(server: &MockServer, entity: &str, section: &str) -> ViewSection {
    let view: SourceView = source(server)
        .view(entity, Some(section))
        .await
        .unwrap_or_else(|e| panic!("reading {section:?} failed: {e}"))
        .expect("drawn");
    assert_eq!(
        view.sections.len(),
        1,
        "a section read answers that section"
    );
    let only = view.sections.into_iter().next().unwrap();
    assert_eq!(only.id, section, "the answer is the section asked for");
    assert_eq!(only.title, "Files", "it is drawn under the same tab");
    only
}

/// `id` as a tree read at `at` hands it out: naming `at`'s commit.
fn named(at: &str, id: &str) -> String {
    let sha = tip(at);
    match id.strip_prefix("files") {
        Some(rest) => format!("files@{sha}{rest}"),
        None => format!("file@{sha}{}", id.strip_prefix("file").unwrap_or(id)),
    }
}

/// [`crumbs`], each section as a tree read at `at` hands it out.
fn crumbs_at(at: &str, pairs: &[(&str, &str)]) -> Vec<Crumb> {
    pairs
        .iter()
        .map(|(name, section)| Crumb {
            name: (*name).into(),
            section: named(at, section),
        })
        .collect()
}

struct Drawn {
    trail: Vec<Crumb>,
    path: String,
    text: String,
    language: Option<String>,
    size: u64,
    truncated: bool,
    binary: bool,
    url: Option<String>,
    sha: Option<String>,
}

fn file(section: ViewSection) -> Drawn {
    match section.blocks.into_iter().next() {
        Some(Block::File {
            trail,
            path,
            text,
            language,
            size,
            truncated,
            binary,
            url,
            sha,
            commit: _,
        }) => Drawn {
            trail,
            path,
            text,
            language,
            size,
            truncated,
            binary,
            url,
            sha,
        },
        other => panic!("one file block, not {other:#?}"),
    }
}

/// A file's text, with the trail to it, a language hint from its name, its
/// size and its page on Gitea.
#[tokio::test]
async fn a_file_is_read_raw_at_the_ref() {
    let server = gitea().await;
    let text = "fn main() {\n    println!(\"hi\");\n}\n";
    raw(&server, "src/main.rs", "main", text.as_bytes().to_vec()).await;
    let drawn = file(read(&server, ENTITY, "file:src/main.rs").await);
    assert_eq!(
        drawn.trail,
        crumbs_at(
            "main",
            &[
                ("main", "files"),
                ("src", "files:src"),
                ("main.rs", "file:src/main.rs")
            ]
        ),
        "a file read with no sha reads the tip first, and its trail names it"
    );
    assert_eq!(drawn.path, "src/main.rs");
    assert_eq!(drawn.text, text);
    assert_eq!(drawn.language.as_deref(), Some("rust"));
    assert_eq!(drawn.size, text.len() as u64);
    assert!(!drawn.truncated);
    assert!(!drawn.binary);
    assert_eq!(
        drawn.url.as_deref(),
        Some(page_at("main", "src/main.rs").as_str())
    );
    assert_eq!(
        drawn.sha,
        Some(blob("src/main.rs", "main")),
        "the blob an edit is made against, from the file's contents entry"
    );
}

/// A branch's file is drawn with the blob the branch holds, not the default
/// branch's (#883): the base an edit on that branch is made against.
#[tokio::test]
async fn a_branch_file_carries_the_blob_at_the_branch() {
    let server = gitea().await;
    let at = "feature/PAY-231-sepa-retry";
    raw(&server, "retry.rs", "main", b"old\n".to_vec()).await;
    raw(&server, "retry.rs", at, b"new\n".to_vec()).await;
    let drawn = file(read(&server, BRANCH, "file:retry.rs").await);
    assert_eq!(drawn.text, "new\n");
    assert_eq!(drawn.sha, Some(blob("retry.rs", at)));
    assert_ne!(blob("retry.rs", at), blob("retry.rs", "main"));
}

/// A cut file whose answer carried no length -- Gitea behind a proxy that
/// compresses, which `reqwest` undoes and so drops the header -- takes its
/// size from the file's own `contents` entry, never from the bytes read.
#[tokio::test]
async fn a_cut_file_without_a_length_asks_gitea_its_size() {
    use std::io::Write as _;
    let server = gitea().await;
    let line = format!("{}\n", "y".repeat(996));
    let text = line.repeat(3_000);
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    gz.write_all(text.as_bytes()).unwrap();
    let body = gz.finish().unwrap();
    Mock::given(method("GET"))
        .and(path(format!("{REPO}/raw/big.txt")))
        .and(query_param("ref", tip("main").as_str()))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("Content-Encoding", "gzip")
                .set_body_bytes(body),
        )
        .mount(&server)
        .await;
    own_entry(&server, "big.txt", "main", text.len() as u64).await;
    let drawn = file(read(&server, ENTITY, "file:big.txt").await);
    assert!(drawn.truncated);
    assert_eq!(drawn.text, line.repeat(1_003));
    assert_eq!(drawn.size, text.len() as u64, "the whole file's size");
    assert_eq!(drawn.sha, Some(blob("big.txt", "main")));
}

/// A file with a NUL byte is binary: no text, its size, its page.
#[tokio::test]
async fn a_binary_file_says_so_with_its_size() {
    let server = gitea().await;
    let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
    png.extend(std::iter::repeat_n(7u8, 2_000));
    raw(&server, "logo.png", "main", png.clone()).await;
    let drawn = file(read(&server, ENTITY, "file:logo.png").await);
    assert!(drawn.binary);
    assert!(drawn.text.is_empty());
    assert_eq!(drawn.size, png.len() as u64);
    assert!(drawn.url.is_some());
}

/// A path that would walk out of the route is refused before anything is
/// asked.
#[tokio::test]
async fn a_path_that_walks_out_is_refused() {
    let server = gitea().await;
    for section in ["file:../secrets", "files:src/../..", "file:", "files:a//b"] {
        let error = source(&server)
            .view(ENTITY, Some(section))
            .await
            .expect_err(section);
        assert!(
            matches!(error, SourceError::Protocol { .. }),
            "{section}: {error:?}"
        );
    }
    let asked: Vec<_> = server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .map(|r| r.url.path().to_owned())
        .filter(|p| p != REPO)
        .collect();
    assert!(asked.is_empty(), "{asked:?}");
}

/// `branches/main` answers whether it is protected and whether this account
/// may push to it anyway, over [`gitea`]'s own answer.
async fn branch_main(server: &MockServer, protected: bool, user_can_push: bool) {
    Mock::given(method("GET"))
        .and(path(format!("{REPO}/branches/main")))
        .and(header("Authorization", format!("token {TOKEN}").as_str()))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "name": "main", "protected": protected, "user_can_push": user_can_push,
            "commit": { "id": tip("main") }
        })))
        .with_priority(1)
        .mount(server)
        .await;
}

/// #985 (R-8.6, story 94), now asked through `refused_writes` (#2241): a
/// commit onto a protected branch this account may not push to is refused
/// with the reason the flush refuses it with (#822's rule and sentence), so
/// the dialog can say it before the reader writes the message; one it may
/// push to, or an unprotected one, is not.
#[tokio::test]
async fn a_commit_onto_a_protected_branch_is_refused_with_the_flushs_reason() {
    for (protected, user_can_push, refused) in [
        (true, false, true),
        (true, true, false),
        (false, true, false),
    ] {
        let server = gitea().await;
        branch_main(&server, protected, user_can_push).await;
        may_write(&server).await;
        let ask = knobas_source::grants::WriteAsk {
            entity: ENTITY.to_owned(),
            op: "commit_file".to_owned(),
            field: None,
        };
        let answer = source(&server)
            .refused_writes(std::slice::from_ref(&ask))
            .await
            .unwrap();
        let reasons: Vec<_> = answer.iter().map(|r| r.reason.as_str()).collect();
        if refused {
            assert_eq!(
                reasons,
                [
                    "main is a protected branch that this account may not push to: commit to a \
                     new branch and open a pull request instead"
                ]
            );
        } else {
            assert!(reasons.is_empty(), "protected {protected}: {reasons:?}");
        }
    }
}

/// *New branch…* asked through `refused_writes` (#2243, as the repository's
/// toolbar draws it): refused in a mirror and in an empty repository, with
/// the toolbar's own sentences; offered in a plain one.
#[tokio::test]
async fn a_new_branch_is_refused_in_a_mirror_and_an_empty_repository() {
    for (mirror, empty, reason) in [
        (
            true,
            false,
            Some("A mirror: its branches come from upstream"),
        ),
        (false, true, Some("The repository is empty")),
        (false, false, None),
    ] {
        let server = gitea().await;
        may_write(&server).await;
        let mut held = record(empty);
        held["mirror"] = json!(mirror);
        Mock::given(method("GET"))
            .and(path(REPO))
            .respond_with(ResponseTemplate::new(200).set_body_json(held))
            .with_priority(1)
            .mount(&server)
            .await;
        let ask = knobas_source::grants::WriteAsk {
            entity: ENTITY.to_owned(),
            op: "create_branch".to_owned(),
            field: None,
        };
        let answer = source(&server)
            .refused_writes(std::slice::from_ref(&ask))
            .await
            .unwrap();
        let reasons: Vec<_> = answer.iter().map(|r| r.reason.as_str()).collect();
        assert_eq!(
            reasons,
            reason.into_iter().collect::<Vec<_>>(),
            "mirror {mirror}, empty {empty}"
        );
    }
}

/// The token may write, as `refused_writes` asks beside the record.
async fn may_write(server: &MockServer) {
    write_probe(
        server,
        format!("{REPO}/branches"),
        422,
        "[BranchName]: Required",
    )
    .await;
}

/// **A record or branch read that fails is no verdict, and no verdict is
/// an error** (#2306), never "nothing refused": the app keeps the answer
/// and reads it again behind, so a failure read as taken would stand, or
/// replace a kept refusal.
#[tokio::test]
async fn a_failed_record_or_branch_read_fails_the_ask() {
    for (op, failing) in [
        ("create_branch", REPO.to_owned()),
        ("commit_file", REPO.to_owned()),
        ("commit_file", format!("{REPO}/branches/main")),
    ] {
        let server = gitea().await;
        may_write(&server).await;
        Mock::given(method("GET"))
            .and(path(failing.as_str()))
            .respond_with(ResponseTemplate::new(500).set_body_json(json!({"message": "boom"})))
            .with_priority(1)
            .mount(&server)
            .await;
        let ask = knobas_source::grants::WriteAsk {
            entity: ENTITY.to_owned(),
            op: op.to_owned(),
            field: None,
        };
        let answer = source(&server)
            .refused_writes(std::slice::from_ref(&ask))
            .await;
        assert!(answer.is_err(), "{op} with {failing} failing: {answer:?}");
    }
}

// -- the tree at a commit (#2239) ---------------------------------------------

const SHA: &str = "c90d11a3f5e2b7c4d9018e6a2b3c4d5e6f708192";

fn at_commit(sha: &str) -> String {
    format!("{ENTITY}@{sha}")
}

// ---------------------------------------------------------------------------
// The byte read (#2256): a file whole at the commit a file block names, or
// refused with its size over the cap, never cut.

/// Over the cap the file is refused with its whole size, and nothing of it
/// is answered; at the cap exactly it is read.
#[tokio::test]
async fn a_file_over_the_cap_is_refused_with_its_size_never_cut() {
    let server = gitea().await;
    let sha = tip("main");
    raw_only(&server, "big.pdf", &sha, vec![1u8; 2_001]).await;
    let source = source(&server);
    let over = source
        .file_bytes(ENTITY, "big.pdf", Some(&sha), 2_000)
        .await
        .expect("read")
        .expect("Gitea reads bytes");
    assert_eq!(over, FileBytes::TooLarge { size: 2_001 });
    let at = source
        .file_bytes(ENTITY, "big.pdf", Some(&sha), 2_001)
        .await
        .expect("read")
        .expect("Gitea reads bytes");
    assert_eq!(at, FileBytes::Read(vec![1u8; 2_001]));
}

/// With no commit handed back a branch's file is read at the branch, and a
/// repository's at its default branch.
#[tokio::test]
async fn without_a_commit_the_byte_read_is_at_the_entitys_reference() {
    let server = gitea().await;
    Mock::given(method("GET"))
        .and(path(format!("{REPO}/raw/a.txt")))
        .and(query_param("ref", "feature/PAY-231-sepa-retry"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(b"branch".to_vec()))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path(format!("{REPO}/raw/a.txt")))
        .and(query_param("ref", "main"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(b"main".to_vec()))
        .mount(&server)
        .await;
    let source = source(&server);
    let read = |entity: &'static str| {
        let source = &source;
        async move {
            source
                .file_bytes(entity, "a.txt", None, 100)
                .await
                .unwrap()
                .unwrap()
        }
    };
    assert_eq!(read(BRANCH).await, FileBytes::Read(b"branch".to_vec()));
    assert_eq!(read(ENTITY).await, FileBytes::Read(b"main".to_vec()));
}

// ---------------------------------------------------------------------------
// The whole tree (#2311): every file at a commit, for *Go to file*, from
// Gitea's recursive tree (`git/trees/{sha}?recursive=true`), paged by a
// thousand and counted by its `total_count`.

/// One entry of a recursive tree as `git/trees` answers it.
fn git_entry(path: &str, kind: &str, mode: &str) -> Value {
    json!({ "path": path, "type": kind, "mode": mode, "size": 3, "sha": "0".repeat(40), "url": "" })
}

/// `git/trees/{sha}?recursive=true&page={page}` answers `entries` of `total`.
async fn git_tree(server: &MockServer, sha: &str, page: u32, entries: Vec<Value>, total: usize) {
    Mock::given(method("GET"))
        .and(path(format!("{REPO}/git/trees/{sha}")))
        .and(query_param("recursive", "true"))
        .and(query_param("page", page.to_string().as_str()))
        .and(query_param("per_page", "1000"))
        .and(header("Authorization", format!("token {TOKEN}").as_str()))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "sha": sha, "url": "", "tree": entries,
            "truncated": total > 1000, "page": page, "total_count": total
        })))
        .mount(server)
        .await;
}

fn every(section: &ViewSection) -> (Vec<(String, EntryKind, Option<String>)>, bool) {
    match section.blocks.as_slice() {
        [
            Block::Tree {
                entries,
                truncated,
                paths,
                ..
            },
        ] => {
            assert_eq!(*paths, None, "the whole tree names no further read");
            (
                entries
                    .iter()
                    .map(|e| (e.name.clone(), e.kind, e.section.clone()))
                    .collect(),
                *truncated,
            )
        }
        other => panic!("one tree block, not {other:#?}"),
    }
}

/// The whole tree is its files, each by its whole path and opened by the
/// section the tree would name it by; directories and submodules are not
/// files, a symlink is drawn as one.
#[tokio::test]
async fn the_whole_tree_lists_every_file_by_its_path() {
    let server = gitea().await;
    let sha = tip("main");
    git_tree(
        &server,
        &sha,
        1,
        vec![
            git_entry("README.md", "blob", "100644"),
            git_entry("src", "tree", "040000"),
            git_entry("src/lib.rs", "blob", "100644"),
            git_entry("src/run", "blob", "100755"),
            git_entry("current", "blob", "120000"),
            git_entry("vendor", "commit", "160000"),
        ],
        6,
    )
    .await;
    let section = read(&server, ENTITY, &format!("paths@{sha}")).await;
    let (files, truncated) = every(&section);
    let at = |p: &str| Some(format!("file@{sha}:{p}"));
    assert_eq!(
        files,
        [
            ("README.md".to_owned(), EntryKind::File, at("README.md")),
            ("src/lib.rs".to_owned(), EntryKind::File, at("src/lib.rs")),
            ("src/run".to_owned(), EntryKind::File, at("src/run")),
            ("current".to_owned(), EntryKind::Symlink, at("current")),
        ]
    );
    assert!(!truncated);
    let mut asked: Vec<_> = server
        .received_requests()
        .await
        .unwrap()
        .into_iter()
        .map(|r| r.url.path().to_owned())
        .collect();
    asked.sort();
    assert_eq!(
        asked,
        [REPO.to_owned(), format!("{REPO}/git/trees/{sha}")],
        "one read of the tree, and the repository's record for a directory's page; no tip"
    );

    // A commit's own tree, by its plain id.
    git_tree(
        &server,
        SHA,
        1,
        vec![git_entry("x.rs", "blob", "100644")],
        1,
    )
    .await;
    let section = read(&server, &at_commit(SHA), "paths").await;
    assert_eq!(
        every(&section).0,
        [(
            "x.rs".to_owned(),
            EntryKind::File,
            Some("file:x.rs".to_owned())
        )]
    );
}

/// Gitea pages the recursive tree by a thousand: every page its count names
/// is read.
#[tokio::test]
async fn the_whole_tree_reads_every_page() {
    let server = gitea().await;
    let sha = tip("main");
    let page = |from: usize, to: usize| -> Vec<Value> {
        (from..to)
            .map(|n| git_entry(&format!("f{n:05}"), "blob", "100644"))
            .collect()
    };
    git_tree(&server, &sha, 1, page(0, 1000), 2_500).await;
    git_tree(&server, &sha, 2, page(1000, 2000), 2_500).await;
    git_tree(&server, &sha, 3, page(2000, 2500), 2_500).await;
    let section = read(&server, ENTITY, &format!("paths@{sha}")).await;
    let (files, truncated) = every(&section);
    assert_eq!(files.len(), 2_500);
    assert_eq!(files[1_999].0, "f01999");
    assert_eq!(files[2_499].0, "f02499");
    assert!(!truncated, "every page was read");
}
