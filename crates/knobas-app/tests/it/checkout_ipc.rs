//! The checkout surface as the interface sees it (#499).
//!
//! The *finding* is proven in `knobas-core`'s own battery
//! (`src/checkout.rs`'s normalisation cases and `tests/it/checkout_scan.rs`'s
//! walk over a temporary tree). What is asserted here is the join those two
//! cannot see: the clones root round-tripping through `knobas.setting`, the
//! override winning over the scan and giving it back when cleared, a branch
//! answering its repository's checkout, and a repo with no clone answering
//! *no checkout* with a clone command built from its own URL -- and, since
//! #501 and #844, that running an application starts a real process with the
//! checkout path, and a file inside it, and nothing else in its argument list.
//!
//! # Why every test gets a database of its own
//!
//! The clones root is **one `knobas.setting` row per database**, and every test
//! here either sets it or asserts what it is. Sharing this file's database --
//! the pattern `contexts_ipc.rs` uses, and the right one where every fixture is
//! namespaced by an id -- would put the tests in each other's setting: measured,
//! and three of them failed on it. A global setting cannot be namespaced, so
//! `scratch_database` is what keeps them apart. Fixture ids stay unique anyway,
//! so a test moved back onto a shared database would still be honest about
//! everything but the root.

use std::fs;
use std::path::{Path, PathBuf};

use knobas_app::IpcErrorCode;
use knobas_app::checkout::open::{open, open_folder, open_object, page};
use knobas_app::checkout::{
    CheckoutView, FoundBy, set_applications, set_clones_root, set_override, view,
};
use knobas_core::checkout::open::{Draft, Object};
use sqlx::PgPool;

const HOST: &str = "gitea.example.com";

async fn pool() -> PgPool {
    knobas_db::test_util::scratch_database("checkout-ipc")
        .await
        .pool(4)
        .await
        .expect("a pool onto the scratch db")
}

/// A token no other test in this file writes.
fn unique() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    format!("{nanos}-{}", NEXT.fetch_add(1, Ordering::Relaxed))
}

/// One live mirror item: an entity row (so the override's foreign key holds)
/// and a mirror row (so the resolution can read its kind and URL).
async fn item(pool: &PgPool, source: &str, kind: &str, key: &str, web_url: Option<&str>) -> String {
    let id = format!("{source}:{key}");
    sqlx::query("insert into knobas.entity (id, kind, title) values ($1,$2,$3)")
        .bind(&id)
        .bind(kind)
        .bind(key)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "insert into sync.item (entity_id, source_id, kind, title, body_text, payload, web_url)
         values ($1,$2,$3,$4,'','{}'::jsonb,$5)",
    )
    .bind(&id)
    .bind(source)
    .bind(kind)
    .bind(key)
    .bind(web_url)
    .execute(pool)
    .await
    .unwrap();
    id
}

/// A repo and a branch of it, spelled the way interfaces §4.2 fixes Gitea's
/// keys: `owner/repo` and `owner/repo@refs/heads/<name>`.
struct Repo {
    source: String,
    owner: String,
    name: String,
    id: String,
    url: String,
}

async fn repo(pool: &PgPool) -> Repo {
    let token = unique();
    let source = format!("gitea-{token}");
    let owner = "tidewater".to_owned();
    let name = format!("payout-service-{token}");
    let url = format!("https://{HOST}/{owner}/{name}");
    let id = item(
        pool,
        &source,
        "repo",
        &format!("{owner}/{name}"),
        Some(&url),
    )
    .await;
    Repo {
        source,
        owner,
        name,
        id,
        url,
    }
}

async fn branch_of(pool: &PgPool, repo: &Repo, branch: &str) -> String {
    item(
        pool,
        &repo.source,
        "branch",
        &format!("{}/{}@refs/heads/{branch}", repo.owner, repo.name),
        Some(&format!("{}/src/branch/{branch}", repo.url)),
    )
    .await
}

/// A clones root holding a clone of `repo`, spelled as an ssh remote so the
/// match is the normalisation doing its work and not a string comparison.
fn clones_root_with(repo: &Repo) -> tempfile::TempDir {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join(&repo.name);
    fs::create_dir_all(dir.join(".git")).unwrap();
    fs::write(
        dir.join(".git").join("config"),
        format!(
            "[core]\n\tbare = false\n[remote \"origin\"]\n\turl = git@{HOST}:{}/{}.git\n",
            repo.owner, repo.name
        ),
    )
    .unwrap();
    root
}

fn path_of(view: &CheckoutView) -> &Path {
    Path::new(view.path.as_deref().expect("a checkout path"))
}

/// The scan, through the seam: a clones root is set, a repo detail is opened,
/// and it reads the clone on the disk.
#[tokio::test]
async fn a_repo_reads_the_clone_the_scan_found() {
    let pool = pool().await;
    let repo = repo(&pool).await;
    let root = clones_root_with(&repo);
    set_clones_root(&pool, Some(&root.path().to_string_lossy()))
        .await
        .unwrap();

    let answer = view(&pool, &repo.id).await.unwrap();
    assert_eq!(answer.found_by, FoundBy::Scan);
    assert_eq!(path_of(&answer), root.path().join(&repo.name));
    assert_eq!(answer.repo_entity_id.as_deref(), Some(repo.id.as_str()));
    assert_eq!(answer.repo_url.as_deref(), Some(repo.url.as_str()));
    assert_eq!(
        answer.clone_command.as_deref(),
        Some(format!("git clone {}", repo.url).as_str())
    );
}

/// A branch resolves to the **longest** repo id its own id starts with.
///
/// One source may hold `tidewater/payout` and `tidewater/payout-service`, and
/// the first is a strict prefix of the second — so a branch of
/// `payout-service` starts with *both* repo ids, and the shorter one is a
/// different repository with a different clone. Nothing else in this file
/// can see it: every other test gives its source one repo, and the ordering
/// clause is invisible while that is true.
#[tokio::test]
async fn a_branch_resolves_to_the_longest_repo_id_it_starts_with() {
    let pool = pool().await;
    let token = unique();
    let source = format!("gitea-{token}");
    let owner = "tidewater";
    let short = format!("payout-{token}");
    let long = format!("{short}-service");

    let short_id = item(
        &pool,
        &source,
        "repo",
        &format!("{owner}/{short}"),
        Some(&format!("https://{HOST}/{owner}/{short}")),
    )
    .await;
    let long_id = item(
        &pool,
        &source,
        "repo",
        &format!("{owner}/{long}"),
        Some(&format!("https://{HOST}/{owner}/{long}")),
    )
    .await;
    let branch = item(
        &pool,
        &source,
        "branch",
        &format!("{owner}/{long}@refs/heads/main"),
        None,
    )
    .await;
    assert!(
        long_id.starts_with(&short_id),
        "the shorter repo id has to be a strict prefix or this test proves nothing: \
         {short_id} / {long_id}"
    );

    let answer = view(&pool, &branch).await.unwrap();
    assert_eq!(
        answer.repo_entity_id.as_deref(),
        Some(long_id.as_str()),
        "a branch of {long} belongs to {long} and not to {short}"
    );
    assert_eq!(
        answer.repo_url.as_deref(),
        Some(format!("https://{HOST}/{owner}/{long}").as_str())
    );
}

/// An entity id is a source's string, not a pattern.
///
/// A Gitea repository may be called `payout_svc`, and `_` is SQL's
/// single-character wildcard: written as `$2 like entity_id || '%'`, the
/// repository lookup would match a branch of `payoutXsvc` -- a *different*
/// repository, with a different clone on the disk -- and the panel would show
/// somebody the wrong working tree. `starts_with` has no pattern in it, and
/// this is the only test in the file that can tell the two apart, because
/// every other fixture's ids are wildcard-free.
#[tokio::test]
async fn an_underscore_in_a_repo_name_is_not_a_wildcard() {
    let pool = pool().await;
    let token = unique();
    let source = format!("gitea-{token}");
    let owner = "tidewater";
    let underscored = format!("payout_svc{token}");

    item(
        &pool,
        &source,
        "repo",
        &format!("{owner}/{underscored}"),
        Some(&format!("https://{HOST}/{owner}/{underscored}")),
    )
    .await;

    // A branch of a repository the mirror does not hold, whose key differs
    // from the one above in exactly the character `_` would match.
    let stranger = underscored.replacen('_', "X", 1);
    let branch = item(
        &pool,
        &source,
        "branch",
        &format!("{owner}/{stranger}@refs/heads/main"),
        None,
    )
    .await;

    let answer = view(&pool, &branch).await.unwrap();
    assert_eq!(
        answer.repo_entity_id, None,
        "{stranger} is not {underscored}, and matching them would point an editor at the wrong tree"
    );
    assert_eq!(answer.found_by, FoundBy::Nothing);
}

/// Deleting the repo takes its override with it, which is `0024`'s cascade.
///
/// The point is not the foreign key for its own sake: an override is an answer
/// *about* a repository, and a row that outlived one would be handed to the
/// next repository that happened to be given the same id.
#[tokio::test]
async fn purging_the_repo_takes_its_override_with_it() {
    let pool = pool().await;
    let repo = repo(&pool).await;
    set_override(&pool, &repo.id, Some("/Users/mara/work/payout-service"))
        .await
        .unwrap();

    sqlx::query("delete from knobas.entity where id = $1")
        .bind(&repo.id)
        .execute(&pool)
        .await
        .unwrap();

    let left: i64 =
        sqlx::query_scalar("select count(*) from knobas.checkout_override where entity_id = $1")
            .bind(&repo.id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(left, 0);
}

// -- the spawn half (#501) ---------------------------------------------------
//
// The template rule itself is `knobas_core::checkout`'s and is asserted there
// over every shape a person can type. What is asserted here is the join: that
// the value reaching a real process is the checkout this database resolved,
// and that each refusal names the thing a person has to go and change.

/// An executable that records the arguments it was given, and the file it
/// records them in.
///
/// A stub rather than a real editor for the reason ADR-0013 gives a fake in
/// general: the thing under test is *what knobas passed*, and only a program
/// that writes its `argv` down can answer that. What the editor then does with
/// a directory is the editor's business and no assertion of knobas'.
///
/// One argument per line: the whole point is the count as well as the values,
/// and a space-joined line could not tell one argument holding a space from
/// two arguments.
///
/// Written beside the record and renamed onto it, so the record appears whole
/// or not at all: `printf` may write each line separately, and a reader that
/// saw the first line alone once failed the gate (#583). A rename is atomic;
/// a trailing newline cannot tell a finished record from a half-written one,
/// because every line ends in one. The desktop witness's `stub_script` writes
/// its record the same way, and pins this one to it.
#[cfg(unix)]
fn recording_stub(dir: &Path) -> (PathBuf, PathBuf) {
    use std::os::unix::fs::PermissionsExt;

    let record = dir.join("record");
    let stub = dir.join("stub");
    fs::write(
        &stub,
        format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" > '{0}.tmp'\nmv '{0}.tmp' '{0}'\n",
            record.display()
        ),
    )
    .unwrap();
    fs::set_permissions(&stub, fs::Permissions::from_mode(0o755)).unwrap();
    (stub, record)
}

/// What the stub recorded, waiting for it to have run.
///
/// A deadline rather than a sleep: `open_checkout` returns as soon as the
/// program has *started*, which is the only thing an IPC call can promise
/// about a process it does not wait for, so a fixed sleep would be either slow
/// or flaky depending on the machine. This is the same shape the desktop
/// driver polls in.
#[cfg(unix)]
async fn recorded(record: &Path) -> Vec<String> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while std::time::Instant::now() < deadline {
        // The stub renames a finished record into place, so a record that
        // exists is a whole one (#583). The newline is only what a whole
        // record looks like, the shell twin's `record_is_complete` (#531).
        if let Ok(text) = fs::read_to_string(record)
            && text.ends_with('\n')
        {
            return text.lines().map(str::to_owned).collect();
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    panic!("the stub at {} never recorded anything", record.display());
}

fn app(id: Option<&str>, name: &str, command: &str, file: Option<&str>) -> Draft {
    Draft {
        id: id.map(str::to_owned),
        name: name.to_owned(),
        command: command.to_owned(),
        file_command: file.map(str::to_owned),
        ..Draft::default()
    }
}

/// A repo with its clone found by the scan, and a stub to record what runs.
#[cfg(unix)]
async fn scanned(pool: &PgPool) -> (Repo, tempfile::TempDir, PathBuf, PathBuf, tempfile::TempDir) {
    let repo = repo(pool).await;
    let root = clones_root_with(&repo);
    set_clones_root(pool, Some(&root.path().to_string_lossy()))
        .await
        .unwrap();
    let workshop = tempfile::tempdir().unwrap();
    let (stub, record) = recording_stub(workshop.path());
    (repo, root, stub, record, workshop)
}

/// The whole feature, end to end: a clones root, a scan, an application, and
/// a real process that is handed the path the scan found -- and nothing else.
/// Named by its id, and as the default.
#[cfg(unix)]
#[tokio::test]
async fn opening_a_checkout_runs_the_application_with_the_scanned_path() {
    let pool = pool().await;
    let (repo, root, stub, record, _workshop) = scanned(&pool).await;
    set_applications(
        &pool,
        &[app(
            Some("vscode"),
            "VS Code",
            &format!("{} --wait {{path}}", stub.display()),
            None,
        )],
        None,
    )
    .await
    .unwrap();
    let checkout = root.path().join(&repo.name).to_string_lossy().into_owned();
    let expected = ["--wait".to_owned(), checkout.clone()];

    let argv = open(&pool, &repo.id, Some("vscode"), None, None)
        .await
        .unwrap();
    // Exactly two arguments: the flag the command carried, and the checkout.
    // The repo's URL, its key, its title and its source are all in scope at
    // the call site and **none of them** reaches the process (ADR-0016).
    assert_eq!(recorded(&record).await, expected);
    assert_eq!(argv[1..], expected, "the answer is the argv it started");

    // No application named is the default, which a list's first entry is.
    fs::remove_file(&record).unwrap();
    open(&pool, &repo.id, None, None, None).await.unwrap();
    assert_eq!(recorded(&record).await, expected);
}

/// The override is a path, and the path is what runs. It holds a space, and
/// there is no shell between here and `exec`: it arrives as **one** argument.
#[cfg(unix)]
#[tokio::test]
async fn an_override_with_a_space_is_one_argument() {
    let pool = pool().await;
    let repo = repo(&pool).await;
    let workshop = tempfile::tempdir().unwrap();
    let (stub, record) = recording_stub(workshop.path());
    let worktree = workshop.path().join("my work/pay; rm -rf ~");
    set_override(&pool, &repo.id, Some(&worktree.to_string_lossy()))
        .await
        .unwrap();
    set_applications(
        &pool,
        &[app(
            None,
            "Viewer",
            &format!("{} {{path}} {{name}}", stub.display()),
            None,
        )],
        None,
    )
    .await
    .unwrap();

    open(&pool, &repo.id, Some("viewer"), None, None)
        .await
        .unwrap();

    assert_eq!(
        recorded(&record).await,
        [
            worktree.to_string_lossy().into_owned(),
            // `{name}` is the checkout folder's own name, not the repo's.
            "pay; rm -rf ~".to_owned()
        ]
    );
}

/// A file is opened only when it is a file inside the checkout **on disk**:
/// by its words (`..`, a root) and by where it really is (a symlink out of
/// the checkout), and one that is not there. Nothing runs for any of them.
#[cfg(unix)]
#[tokio::test]
async fn a_file_outside_the_checkout_is_refused_and_nothing_runs() {
    let pool = pool().await;
    let (repo, root, stub, record, workshop) = scanned(&pool).await;
    let checkout = root.path().join(&repo.name);
    fs::write(workshop.path().join("secret"), "x").unwrap();
    std::os::unix::fs::symlink(workshop.path().join("secret"), checkout.join("link")).unwrap();
    set_applications(
        &pool,
        &[app(
            None,
            "Editor",
            &format!("{} {{path}}", stub.display()),
            Some(&format!("{} {{file}}", stub.display())),
        )],
        None,
    )
    .await
    .unwrap();

    for file in ["../secret", "/etc/hosts", "link", "missing.rs", ".git"] {
        let error = open(&pool, &repo.id, None, Some(file), None)
            .await
            .expect_err(file);
        assert_eq!(error.code, IpcErrorCode::Invalid, "{file}");
        assert!(
            error.message.contains("not a file inside"),
            "{}",
            error.message
        );
    }
    // `open` starts its program before it answers and does not wait for it,
    // so a program started for a refused file is running now or has
    // recorded and exited. Read in that order, the process table and then
    // the record leave it nowhere to hide however slowly it runs (#1927).
    // Before, a 200 ms look at the record stood for this.
    let started = running(&stub);
    assert!(started.is_empty(), "a refused file started {started:?}");
    assert!(!record.exists(), "nothing may have run");
}

/// A folder is opened only when it is a folder inside the checkout on disk:
/// not by `..`, a root, a symlink out of it, a file, one not there, the
/// checkout itself or git's own folder. Nothing runs for any of them.
#[cfg(unix)]
#[tokio::test]
async fn a_folder_outside_the_checkout_is_refused_and_nothing_runs() {
    let pool = pool().await;
    let (repo, root, stub, record, workshop) = scanned(&pool).await;
    let checkout = root.path().join(&repo.name);
    fs::create_dir_all(workshop.path().join("elsewhere")).unwrap();
    fs::create_dir_all(checkout.join(".git/hooks")).unwrap();
    std::os::unix::fs::symlink(workshop.path().join("elsewhere"), checkout.join("out")).unwrap();
    fs::write(checkout.join("README.md"), "# pay\n").unwrap();
    set_applications(
        &pool,
        &[app(
            None,
            "Terminal",
            &format!("{} {{path}}", stub.display()),
            None,
        )],
        None,
    )
    .await
    .unwrap();

    for path in [
        "../elsewhere",
        "/etc",
        "out",
        "README.md",
        "missing",
        ".",
        ".git",
        ".git/hooks",
    ] {
        let error = open_folder(&pool, None, &repo.id, None, path)
            .await
            .expect_err(path);
        assert_eq!(error.code, IpcErrorCode::Invalid, "{path}");
        assert!(
            error.message.contains("not a folder inside"),
            "{path}: {}",
            error.message
        );
    }
    let started = running(&stub);
    assert!(started.is_empty(), "a refused folder started {started:?}");
    assert!(!record.exists(), "nothing may have run");
}

/// The processes running `stub`, by `ps`'s command column. A program `open`
/// started is listed from the moment `open` returned, its `exec` done, until
/// it exits, and the stub has written its record before it exits.
#[cfg(unix)]
fn running(stub: &Path) -> Vec<String> {
    let listed = std::process::Command::new("ps")
        .args(["-axww", "-o", "command="])
        .output()
        .expect("ps lists the processes");
    assert!(listed.status.success(), "ps failed: {listed:?}");
    let stub = stub.to_string_lossy();
    String::from_utf8_lossy(&listed.stdout)
        .lines()
        .filter(|command| command.contains(stub.as_ref()))
        .map(str::to_owned)
        .collect()
}

// -- code objects (#2274) -----------------------------------------------------

/// The base URL a person typed for `repo`'s source, as a Gitea instance: the
/// one address `{url}` and *Browser* are built from. Its trailing `/` is the
/// typed one, and goes.
async fn gitea_source(pool: &PgPool, repo: &Repo) {
    sqlx::query(
        "insert into knobas.source_config (id, kind, display_name, base_url, auth_kind, config)
         values ($1, 'gitea', $1, $2, 'token', '{}'::jsonb)",
    )
    .bind(&repo.source)
    .bind(format!("https://{HOST}/"))
    .execute(pool)
    .await
    .unwrap();
}

/// One application with a command for every object, each recording its own
/// word first, so a test reads which command ran.
#[cfg(unix)]
fn every_object(stub: &Path) -> Draft {
    let s = stub.display();
    Draft {
        id: Some("all".to_owned()),
        name: "All".to_owned(),
        command: format!("{s} repository {{path}} {{url}}"),
        file_command: Some(format!("{s} file {{file}}:{{line}} {{url}}")),
        commit_command: Some(format!("{s} commit {{sha}} {{name}} {{url}}")),
        range_command: Some(format!("{s} range {{base}} {{head}} {{url}}")),
        pull_request_command: Some(format!(
            "{s} pull-request {{pr}} {{base}} {{head}} {{branch}} {{url}}"
        )),
        api_command: None,
    }
}

/// Each object fills its own placeholders, in its own command, and its
/// `{url}` is the page Gitea serves it at, built from the typed base URL
/// (ADR-0034). One assertion per object, spelled out.
#[cfg(unix)]
#[tokio::test]
async fn each_object_expands_its_placeholders_in_its_own_command() {
    let pool = pool().await;
    let (repo, root, stub, record, _workshop) = scanned(&pool).await;
    gitea_source(&pool, &repo).await;
    let checkout = root.path().join(&repo.name);
    fs::create_dir_all(checkout.join("src/sepa")).unwrap();
    fs::write(checkout.join("src/sepa/retry.rs"), "fn retry() {}\n").unwrap();
    set_applications(&pool, &[every_object(&stub)], None)
        .await
        .unwrap();
    let registry = knobas_app::sources::Registry::for_process();
    let web = format!("https://{HOST}/{}/{}", repo.owner, repo.name);
    let at = checkout.to_string_lossy().into_owned();
    // A pull request's command runs in its worktree, which needs a real
    // repository: `pull_request_worktree.rs`.
    let cases: [(Object, Vec<String>); 4] = [
        (
            Object::Repository,
            vec!["repository".into(), at.clone(), web.clone()],
        ),
        (
            Object::File {
                path: "src/sepa/retry.rs".into(),
                line: Some(42),
                at: Some("c90d11e4a7b2".into()),
            },
            vec![
                "file".into(),
                format!("{at}/src/sepa/retry.rs:42"),
                format!("{web}/src/c90d11e4a7b2/src/sepa/retry.rs#L42"),
            ],
        ),
        (
            Object::Commit {
                sha: "c90d11e4a7b2".into(),
            },
            vec![
                "commit".into(),
                "c90d11e4a7b2".into(),
                repo.name.clone(),
                format!("{web}/commit/c90d11e4a7b2"),
            ],
        ),
        (
            Object::Range {
                base: "7be0e4f15c60^".into(),
                head: "c90d11e4a7b2".into(),
            },
            vec![
                "range".into(),
                "7be0e4f15c60^".into(),
                "c90d11e4a7b2".into(),
                format!("{web}/compare/7be0e4f15c60%5E...c90d11e4a7b2"),
            ],
        ),
    ];
    for (object, expected) in cases {
        let _ = fs::remove_file(&record);
        let argv = open_object(&pool, Some(&registry), &repo.id, Some("all"), &object)
            .await
            .unwrap_or_else(|error| panic!("{object:?}: {error:?}"));
        assert_eq!(recorded(&record).await, expected, "{object:?}");
        assert_eq!(argv[1..], expected, "{object:?}: the answer is the argv");
    }
}

/// *Browser*'s page per object, from the same declaration: a pull request
/// opens its Gitea page, a diff file header its file at the line.
#[tokio::test]
async fn the_browser_page_of_each_object_is_built_from_the_typed_base_url() {
    let pool = pool().await;
    let repo = repo(&pool).await;
    gitea_source(&pool, &repo).await;
    let registry = knobas_app::sources::Registry::for_process();
    let web = format!("https://{HOST}/{}/{}", repo.owner, repo.name);
    let page_of = |object: Object| {
        let pool = pool.clone();
        let id = repo.id.clone();
        let registry = &registry;
        async move { page(&pool, registry, &id, &object).await }
    };
    assert_eq!(
        page_of(Object::PullRequest {
            number: 144,
            base: "main".into(),
            head: "owner/fork:x".into(),
            branch: "owner/fork:x".into(),
            item: None,
        })
        .await
        .unwrap(),
        Some(format!("{web}/pulls/144")),
        "a fork's head is in no Gitea pull request page, so it refuses nothing"
    );
    assert_eq!(
        page_of(Object::File {
            path: "docs/a b.md".into(),
            line: Some(7),
            at: Some("feature/x".into()),
        })
        .await
        .unwrap(),
        Some(format!("{web}/src/feature/x/docs/a%20b.md#L7"))
    );
    assert_eq!(
        page_of(Object::File {
            path: "README.md".into(),
            line: None,
            at: None,
        })
        .await
        .unwrap(),
        None,
        "a file read at no commit or branch has no page"
    );
    for refused in [
        Object::Commit {
            sha: "--upload-pack=x".into(),
        },
        Object::Range {
            base: "main".into(),
            head: "-x".into(),
        },
        Object::File {
            path: "../../etc/passwd".into(),
            line: None,
            at: Some("main".into()),
        },
    ] {
        let error = page_of(refused.clone()).await.unwrap_err();
        assert_eq!(error.code, IpcErrorCode::Invalid, "{refused:?}");
    }
    // A branch of the repository answers the repository's pages.
    let branch = branch_of(&pool, &repo, "main").await;
    assert_eq!(
        page(&pool, &registry, &branch, &Object::Repository)
            .await
            .unwrap(),
        Some(web)
    );
}

/// An application with no command for an object is not offered for it, and
/// named so if asked; a value that is not a plain git name runs nothing.
#[cfg(unix)]
#[tokio::test]
async fn an_object_the_application_does_not_accept_or_a_refused_value_runs_nothing() {
    let pool = pool().await;
    let (repo, _root, stub, record, _workshop) = scanned(&pool).await;
    gitea_source(&pool, &repo).await;
    set_applications(
        &pool,
        &[
            app(
                Some("plain"),
                "Plain",
                &format!("{} {{path}}", stub.display()),
                None,
            ),
            every_object(&stub),
        ],
        None,
    )
    .await
    .unwrap();
    let registry = knobas_app::sources::Registry::for_process();
    let commit = Object::Commit {
        sha: "c90d11e4a7b2".into(),
    };
    let error = open_object(&pool, Some(&registry), &repo.id, Some("plain"), &commit)
        .await
        .unwrap_err();
    assert_eq!(error.code, IpcErrorCode::Invalid);
    assert!(
        error.message.contains("Plain has no commit command"),
        "{error:?}"
    );
    let error = open_object(
        &pool,
        Some(&registry),
        &repo.id,
        Some("all"),
        &Object::Range {
            // Only the leading `-` makes it an option: no `=`, `/` or space to refuse it by.
            base: "--no-index".into(),
            head: "main".into(),
        },
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, IpcErrorCode::Invalid);
    assert!(error.message.contains("--no-index"), "{error:?}");
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    assert!(!record.exists(), "nothing ran");
}
