//! **External adapters from a release** (ADR-0028): install from a GitHub
//! repository URL or a manifest URL, the update check and update (#1209),
//! uninstall, and the backup's restore (#1210), at the app's seam
//! (`sources::install` and `sources::installed`, the commands' bodies).
//!
//! The releases are served by [`Forge`], a local server that answers both
//! release APIs knobas reads: GitHub's `/repos/<o>/<r>/releases/…` and
//! Gitea's and Forgejo's `/api/v1/repos/<o>/<r>/releases/…`, with each
//! release's assets under `/<o>/<r>/releases/download/<tag>/<file>`, the
//! path every forge's downloads have. So the gate needs no network. The
//! real public repository is [`a_public_github_repository_installs_its_latest_release`],
//! `#[ignore]`d, which reads `KNOBAS_ADAPTER_LIVE_REPO`.
//!
//! The newer release is the fixture with one literal changed, the same
//! length, so it still loads and passes every check: another artifact, so
//! another hash.

use std::path::Path;
use std::sync::{Arc, Mutex};

use knobas_app::sources::Registry;
use knobas_app::sources::install::{self, InstallError};
use knobas_app::sources::installed::{self, Removal, UpdateCheck};
use knobas_app::sources::remote::Endpoints;
use knobas_sync::scheduler::AdapterRegistry as _;
use knobas_wasm_host::permission::Permission;
use sqlx::PgPool;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::external_adapter_install::{
    add_and_sync, fixture_bytes, kinds, manifest_for, patched, scratch,
};

const OWNER: &str = "harbour";
const REPO: &str = "surveys";

/// The fixture as a newer release: another artifact that passes every check.
fn newer_bytes() -> Vec<u8> {
    patched(&fixture_bytes(), "Reefer plug audit", "Reefer plug check")
}

/// One release: its tag, manifest and artifact.
#[derive(Clone)]
struct Published {
    tag: String,
    manifest: serde_json::Value,
    artifact: Vec<u8>,
}

/// A local forge with one repository, [`OWNER`]/[`REPO`].
struct Forge {
    server: MockServer,
    /// Oldest first; the last is the latest.
    releases: Mutex<Vec<Published>>,
}

impl Forge {
    async fn start() -> Self {
        Self {
            server: MockServer::builder().start().await,
            releases: Mutex::new(Vec::new()),
        }
    }

    /// GitHub, as far as knobas reads it, is this server.
    fn endpoints(&self) -> Endpoints {
        Endpoints {
            github_host: "github.test".to_owned(),
            github_api: self.server.uri(),
        }
    }

    fn repo_url(&self) -> String {
        format!("https://github.test/{OWNER}/{REPO}")
    }

    /// The manifest's download URL in release `tag`.
    fn download(&self, tag: &str, file: &str) -> String {
        format!(
            "{}/{OWNER}/{REPO}/releases/download/{tag}/{file}",
            self.server.uri()
        )
    }

    /// Publish `artifact` as release `tag` under its truthful manifest,
    /// edited by `edit`, as the latest. A tag published again is replaced.
    async fn publish(
        &self,
        tag: &str,
        artifact: &[u8],
        edit: impl FnOnce(&mut serde_json::Value),
    ) -> Published {
        let mut manifest = manifest_for(artifact);
        edit(&mut manifest);
        let release = Published {
            tag: tag.to_owned(),
            manifest,
            artifact: artifact.to_vec(),
        };
        let releases = {
            let mut releases = self.releases.lock().unwrap();
            releases.retain(|r| r.tag != tag);
            releases.push(release.clone());
            releases.clone()
        };
        self.server.reset().await;
        for (i, r) in releases.iter().enumerate() {
            self.mount(r, i + 1 == releases.len()).await;
        }
        release
    }

    async fn mount(&self, r: &Published, latest: bool) {
        let answer = serde_json::json!({
            "tag_name": r.tag,
            "assets": [
                { "name": "knobas-adapter.json", "browser_download_url": self.download(&r.tag, "knobas-adapter.json") },
                // Behind a redirect to another path, as GitHub serves an asset.
                { "name": "fixture.wasm", "browser_download_url": format!("{}/objects/{}/fixture.wasm", self.server.uri(), r.tag) },
            ],
        });
        let mut apis = vec![
            format!("/repos/{OWNER}/{REPO}/releases/tags/{}", r.tag),
            format!("/api/v1/repos/{OWNER}/{REPO}/releases/tags/{}", r.tag),
        ];
        if latest {
            apis.push(format!("/repos/{OWNER}/{REPO}/releases/latest"));
            apis.push(format!("/api/v1/repos/{OWNER}/{REPO}/releases/latest"));
        }
        for api in apis {
            Mock::given(method("GET"))
                .and(path(api))
                .respond_with(ResponseTemplate::new(200).set_body_json(&answer))
                .mount(&self.server)
                .await;
        }
        Mock::given(method("GET"))
            .and(path(format!("/objects/{}/fixture.wasm", r.tag)))
            .respond_with(
                ResponseTemplate::new(302)
                    .insert_header("location", self.download(&r.tag, "fixture.wasm")),
            )
            .mount(&self.server)
            .await;
        let base = format!("/{OWNER}/{REPO}/releases/download/{}", r.tag);
        Mock::given(method("GET"))
            .and(path(format!("{base}/knobas-adapter.json")))
            .respond_with(ResponseTemplate::new(200).set_body_string(r.manifest.to_string()))
            .mount(&self.server)
            .await;
        Mock::given(method("GET"))
            .and(path(format!("{base}/fixture.wasm")))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(r.artifact.clone()))
            .mount(&self.server)
            .await;
    }
}

async fn install_from(
    pool: &PgPool,
    registry: &Registry,
    store: &Path,
    forge: &Forge,
    input: &str,
) -> install::InstalledAdapter {
    install::install_from(pool, registry, store, &forge.endpoints(), input, None, &[])
        .await
        .unwrap_or_else(|error| panic!("{input} must install: {error}"))
}

async fn only(pool: &PgPool, registry: &Registry) -> installed::AdapterStatus {
    let mut list = installed::list(pool, registry).await.unwrap();
    assert_eq!(list.len(), 1, "one adapter is installed");
    list.remove(0)
}

#[tokio::test]
async fn a_repository_url_installs_its_latest_release_pinned_to_tag_and_hash() {
    let forge = Forge::start().await;
    forge.publish("v0.0.9", &newer_bytes(), |_| {}).await;
    let latest = forge.publish("v0.1.0", &fixture_bytes(), |_| {}).await;
    let (pool, _connector) = scratch("release-repo").await;
    let store = tempfile::tempdir().unwrap();
    let registry = Registry::default();

    let installed = install_from(&pool, &registry, store.path(), &forge, &forge.repo_url()).await;

    assert_eq!(installed.tag.as_deref(), Some("v0.1.0"));
    assert_eq!(installed.source_url, forge.repo_url());
    let sha = latest.manifest["artifact"]["sha256"].as_str().unwrap();
    assert_eq!(installed.artifact_sha256, sha);
    assert!(install::artifact_path(store.path(), sha).is_file());
    assert!(kinds(&registry).contains(&"wasm-fixture".to_owned()));
    let status = only(&pool, &registry).await;
    assert_eq!(
        (status.tag.as_deref(), status.artifact_sha256.as_str()),
        (Some("v0.1.0"), sha)
    );
}

#[tokio::test]
async fn a_release_download_url_installs_with_the_tag_its_path_names() {
    let forge = Forge::start().await;
    forge.publish("v0.1.0", &fixture_bytes(), |_| {}).await;
    let (pool, _connector) = scratch("release-url").await;
    let store = tempfile::tempdir().unwrap();
    let registry = Registry::default();
    let url = forge.download("v0.1.0", "knobas-adapter.json");

    let installed = install_from(&pool, &registry, store.path(), &forge, &url).await;

    assert_eq!(installed.tag.as_deref(), Some("v0.1.0"));
    assert_eq!(installed.source_url, url);
}

#[tokio::test]
async fn a_manifest_url_that_is_no_release_installs_pinned_by_its_hash() {
    let forge = Forge::start().await;
    let artifact = fixture_bytes();
    for (file, body) in [
        (
            "/adapters/knobas-adapter.json",
            manifest_for(&artifact).to_string().into_bytes(),
        ),
        ("/adapters/fixture.wasm", artifact.clone()),
    ] {
        Mock::given(method("GET"))
            .and(path(file))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(body))
            .mount(&forge.server)
            .await;
    }
    let (pool, _connector) = scratch("release-plain").await;
    let store = tempfile::tempdir().unwrap();
    let registry = Registry::default();
    let url = format!("{}/adapters/knobas-adapter.json", forge.server.uri());

    let installed = install_from(&pool, &registry, store.path(), &forge, &url).await;

    assert_eq!(installed.tag, None);
    assert_eq!(
        installed.artifact_sha256,
        knobas_wasm_host::manifest::sha256(&artifact)
    );
}

#[tokio::test]
async fn a_release_with_no_manifest_is_refused_naming_it() {
    let forge = Forge::start().await;
    Mock::given(method("GET"))
        .and(path(format!("/repos/{OWNER}/{REPO}/releases/latest")))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "tag_name": "v1", "assets": [],
        })))
        .mount(&forge.server)
        .await;
    let (pool, _connector) = scratch("release-none").await;
    let store = tempfile::tempdir().unwrap();
    let Err(error) = install::install_from(
        &pool,
        &Registry::default(),
        store.path(),
        &forge.endpoints(),
        &forge.repo_url(),
        None,
        &[],
    )
    .await
    else {
        panic!("a release with no manifest must not install");
    };
    assert_eq!(
        error.to_ipc().message,
        "the release v1 has no knobas-adapter.json"
    );
}

// -- the update check and update (#1209) ---------------------------------------

fn sha_of(release: &Published) -> String {
    release.manifest["artifact"]["sha256"]
        .as_str()
        .unwrap()
        .to_owned()
}

/// A source of the fixture builds: the adapter is loaded and running.
fn builds(registry: &Registry) -> bool {
    registry
        .build(knobas_source::instance::SourceInstance {
            id: "surveys".to_owned(),
            kind: "wasm-fixture".to_owned(),
            display_name: "Harbour surveys".to_owned(),
            base_url: String::new(),
            auth: None,
            secret: None,
            account: None,
            config: serde_json::json!({}),
        })
        .is_ok()
}

#[tokio::test]
async fn a_newer_tag_shows_update_available_and_nothing_changes_until_the_reader_updates() {
    let forge = Forge::start().await;
    let first = forge.publish("v0.1.0", &fixture_bytes(), |_| {}).await;
    let (pool, _connector) = scratch("update-available").await;
    let store = tempfile::tempdir().unwrap();
    let registry = Registry::default();
    install_from(&pool, &registry, store.path(), &forge, &forge.repo_url()).await;

    let list = installed::check_updates(&pool, &registry, &forge.endpoints())
        .await
        .unwrap();
    assert_eq!(list[0].update, Some(UpdateCheck::Current));

    let newer = forge.publish("v0.2.0", &newer_bytes(), |_| {}).await;
    let list = installed::check_updates(&pool, &registry, &forge.endpoints())
        .await
        .unwrap();
    assert_eq!(
        list[0].update,
        Some(UpdateCheck::Available {
            tag: Some("v0.2.0".to_owned()),
            adapter_version: "0.1.0".to_owned(),
        })
    );
    // Told, not changed.
    assert_eq!(list[0].tag.as_deref(), Some("v0.1.0"));
    assert_eq!(list[0].artifact_sha256, sha_of(&first));
    assert!(!install::artifact_path(store.path(), &sha_of(&newer)).exists());

    let installed_at = || {
        sqlx::query_scalar::<_, chrono::DateTime<chrono::Utc>>(
            "select installed_at from knobas.external_adapter where adapter_kind = 'wasm-fixture'",
        )
        .fetch_one(&pool)
    };
    let first_installed = installed_at().await.unwrap();

    let updated = installed::update(
        &pool,
        &registry,
        &knobas_app::sources::live::LiveSources::default(),
        store.path(),
        &forge.endpoints(),
        "wasm-fixture",
        None,
        &[],
    )
    .await
    .expect("the newer release passes every check");
    assert_eq!(updated.tag.as_deref(), Some("v0.2.0"));
    assert_eq!(updated.artifact_sha256, sha_of(&newer));
    assert_eq!(updated.update, None, "the check is answered by the update");
    assert!(install::artifact_path(store.path(), &sha_of(&newer)).is_file());
    assert!(
        !install::artifact_path(store.path(), &sha_of(&first)).exists(),
        "the old artifact goes once nothing pins it"
    );
    assert!(builds(&registry));
    assert_eq!(
        installed_at().await.unwrap(),
        first_installed,
        "an update keeps the adapter's place in the install order, its page's nav entry with it (#2727)"
    );

    // And a restart loads the updated pin.
    let restarted = Registry::default();
    let loaded = install::load_installed(&pool, &restarted, store.path())
        .await
        .unwrap();
    assert_eq!(loaded, vec![("wasm-fixture".to_owned(), Ok(()))]);
}

#[tokio::test]
async fn a_forge_release_url_sees_its_forge_s_newer_release() {
    let forge = Forge::start().await;
    forge.publish("v0.1.0", &fixture_bytes(), |_| {}).await;
    let (pool, _connector) = scratch("update-forge").await;
    let store = tempfile::tempdir().unwrap();
    let registry = Registry::default();
    let url = forge.download("v0.1.0", "knobas-adapter.json");
    install_from(&pool, &registry, store.path(), &forge, &url).await;

    forge.publish("v0.2.0", &newer_bytes(), |_| {}).await;
    let list = installed::check_updates(&pool, &registry, &forge.endpoints())
        .await
        .unwrap();
    assert!(
        matches!(&list[0].update, Some(UpdateCheck::Available { tag: Some(t), .. }) if t == "v0.2.0"),
        "{:?}",
        list[0].update
    );
}

#[tokio::test]
async fn an_update_whose_static_checks_fail_stays_on_the_old_version_with_the_reason() {
    let forge = Forge::start().await;
    let first = forge.publish("v0.1.0", &fixture_bytes(), |_| {}).await;
    let (pool, _connector) = scratch("update-refused").await;
    let store = tempfile::tempdir().unwrap();
    let registry = Registry::default();
    install_from(&pool, &registry, store.path(), &forge, &forge.repo_url()).await;
    forge
        .publish("v0.2.0", &newer_bytes(), |m| {
            m["interface_version"] = "2.0.0".into()
        })
        .await;
    installed::check_updates(&pool, &registry, &forge.endpoints())
        .await
        .unwrap();

    let Err(error) = installed::update(
        &pool,
        &registry,
        &knobas_app::sources::live::LiveSources::default(),
        store.path(),
        &forge.endpoints(),
        "wasm-fixture",
        None,
        &[],
    )
    .await
    else {
        panic!("an update the checks refuse must not happen");
    };
    let reason = error.to_ipc().message;
    assert!(
        reason.contains("install refused: the manifest asks for knobas:adapter@2.0.0"),
        "{reason}"
    );

    let status = only(&pool, &registry).await;
    assert_eq!(status.tag.as_deref(), Some("v0.1.0"));
    assert_eq!(status.artifact_sha256, sha_of(&first));
    assert_eq!(
        status.update,
        Some(UpdateCheck::Refused {
            tag: Some("v0.2.0".to_owned()),
            reason,
        })
    );
    assert!(install::artifact_path(store.path(), &sha_of(&first)).is_file());
    assert!(builds(&registry), "the old version still runs");
}

/// An update to a release whose descriptor breaks a static rule is refused
/// as install refuses it, naming the rule and the declaration (#2658), and
/// the installed release stays.
#[tokio::test]
async fn an_update_whose_write_ops_break_the_rule_is_refused_naming_it() {
    let forge = Forge::start().await;
    let first = forge.publish("v0.1.0", &fixture_bytes(), |_| {}).await;
    let (pool, _connector) = scratch("update-breaks-rule").await;
    let store = tempfile::tempdir().unwrap();
    let registry = Registry::default();
    install_from(&pool, &registry, store.path(), &forge, &forge.repo_url()).await;
    let breaking = patched(&newer_bytes(), "update_page", "update_pagz");
    forge.publish("v0.2.0", &breaking, |_| {}).await;

    let Err(error) = installed::update(
        &pool,
        &registry,
        &knobas_app::sources::live::LiveSources::default(),
        store.path(),
        &forge.endpoints(),
        "wasm-fixture",
        None,
        &[],
    )
    .await
    else {
        panic!("an update that breaks a rule must not happen");
    };
    let reason = error.to_ipc().message;
    assert!(
        reason.contains(
            "install refused: the adapter's descriptor breaks the write ops rule (write_ops): \
             descriptor.write_ops declares \"update_pagz\""
        ),
        "{reason}"
    );
    let status = only(&pool, &registry).await;
    assert_eq!(status.artifact_sha256, sha_of(&first));
    assert!(status.fails.is_empty(), "{:?}", status.fails);
    assert!(builds(&registry), "the old version still runs");
}

// -- the update's preview and confirm (#2031) --------------------------------------

/// The preview answers what is installed beside the latest release, with
/// the hosts, roles and limits of each, and switches nothing.
#[tokio::test]
async fn an_update_preview_shows_the_release_beside_what_is_installed_and_switches_nothing() {
    let forge = Forge::start().await;
    let first = forge.publish("v0.1.0", &fixture_bytes(), |_| {}).await;
    let (pool, _connector) = scratch("update-preview").await;
    let store = tempfile::tempdir().unwrap();
    let registry = Registry::default();
    install_from(&pool, &registry, store.path(), &forge, &forge.repo_url()).await;
    let newer = forge
        .publish("v0.2.0", &newer_bytes(), |m| {
            m["hosts"] = serde_json::json!(["{base_url}", "api.example.com"]);
            m["limits"] = serde_json::json!({ "memory_mib": 512 });
        })
        .await;

    let preview = installed::preview_update(&pool, &registry, &forge.endpoints(), "wasm-fixture")
        .await
        .expect("the newer release passes every check");
    assert_eq!(preview.installed.tag.as_deref(), Some("v0.1.0"));
    assert_eq!(preview.installed.artifact_sha256, sha_of(&first));
    assert_eq!(preview.installed.hosts, ["{base_url}"]);
    assert_eq!(preview.installed.name, "wasm-fixture");
    assert_eq!(
        preview
            .installed
            .roles
            .iter()
            .map(|r| r.role.as_str())
            .collect::<Vec<_>>(),
        [
            "wasm-fixture:survey-desk",
            "ci",
            "wiki",
            "ticket-system",
            "code-host"
        ],
        "the fixture's custom role, CI, the wiki, the ticket system and the code host"
    );
    assert_eq!(
        preview.installed.limits,
        install::AdapterLimits {
            deadline_secs: 30,
            deadline_asked: true,
            memory_mib: 256,
            memory_asked: false,
            kept_kib: 1024,
            kept_asked: false,
        }
    );
    assert_eq!(preview.release.tag.as_deref(), Some("v0.2.0"));
    assert_eq!(preview.release.artifact_sha256, sha_of(&newer));
    assert_eq!(preview.release.hosts, ["{base_url}", "api.example.com"]);
    assert_eq!(preview.release.roles, preview.installed.roles);
    assert_eq!(
        preview.release.limits,
        install::AdapterLimits {
            deadline_secs: 600,
            deadline_asked: false,
            memory_mib: 512,
            memory_asked: true,
            kept_kib: 1024,
            kept_asked: false,
        }
    );

    let status = only(&pool, &registry).await;
    assert_eq!(status.tag.as_deref(), Some("v0.1.0"), "nothing switched");
    assert_eq!(status.hosts, ["{base_url}"]);
    assert!(!install::artifact_path(store.path(), &sha_of(&newer)).exists());
}

/// A release the checks refuse is refused at the preview, with the reason
/// recorded beside the check as an update records it.
#[tokio::test]
async fn an_update_preview_the_checks_refuse_records_the_reason() {
    let forge = Forge::start().await;
    forge.publish("v0.1.0", &fixture_bytes(), |_| {}).await;
    let (pool, _connector) = scratch("update-preview-refused").await;
    let store = tempfile::tempdir().unwrap();
    let registry = Registry::default();
    install_from(&pool, &registry, store.path(), &forge, &forge.repo_url()).await;
    forge
        .publish("v0.2.0", &newer_bytes(), |m| {
            m["interface_version"] = "2.0.0".into()
        })
        .await;
    installed::check_updates(&pool, &registry, &forge.endpoints())
        .await
        .unwrap();

    let Err(error) =
        installed::preview_update(&pool, &registry, &forge.endpoints(), "wasm-fixture").await
    else {
        panic!("a release the checks refuse has no preview");
    };
    let reason = error.to_ipc().message;
    assert_eq!(
        only(&pool, &registry).await.update,
        Some(UpdateCheck::Refused {
            tag: Some("v0.2.0".to_owned()),
            reason,
        })
    );
}

/// The confirm switches to the release the reader was shown and no other:
/// one published after the preview is refused, and the old version stays.
#[tokio::test]
async fn an_update_to_another_artifact_than_the_one_confirmed_is_refused() {
    let forge = Forge::start().await;
    let first = forge.publish("v0.1.0", &fixture_bytes(), |_| {}).await;
    let (pool, _connector) = scratch("update-pinned").await;
    let store = tempfile::tempdir().unwrap();
    let registry = Registry::default();
    install_from(&pool, &registry, store.path(), &forge, &forge.repo_url()).await;
    forge.publish("v0.2.0", &newer_bytes(), |_| {}).await;
    let shown = installed::preview_update(&pool, &registry, &forge.endpoints(), "wasm-fixture")
        .await
        .unwrap()
        .release
        .confirm_sha256;
    let later = patched(&fixture_bytes(), "Reefer plug audit", "Reefer plug probe");
    forge.publish("v0.3.0", &later, |_| {}).await;

    let Err(error) = installed::update(
        &pool,
        &registry,
        &knobas_app::sources::live::LiveSources::default(),
        store.path(),
        &forge.endpoints(),
        "wasm-fixture",
        Some(&shown),
        &[],
    )
    .await
    else {
        panic!("a release other than the confirmed one must not switch");
    };
    let ipc = error.to_ipc();
    assert_eq!(ipc.code, knobas_app::IpcErrorCode::Invalid);
    assert!(
        ipc.message
            .contains("the release changed after it was checked"),
        "{}",
        ipc.message
    );
    let status = only(&pool, &registry).await;
    assert_eq!(status.tag.as_deref(), Some("v0.1.0"));
    assert_eq!(status.artifact_sha256, sha_of(&first));
    assert!(builds(&registry), "the old version still runs");
}

/// The release swapped under its tag after the preview, around the same
/// artifact, for a manifest with a host the reader was not shown, is refused at the confirm: the artifact's
/// hash alone does not cover the manifest's hosts.
#[tokio::test]
async fn an_update_whose_hosts_widened_after_the_preview_is_refused() {
    let forge = Forge::start().await;
    let first = forge.publish("v0.1.0", &fixture_bytes(), |_| {}).await;
    let (pool, _connector) = scratch("update-pinned-hosts").await;
    let store = tempfile::tempdir().unwrap();
    let registry = Registry::default();
    install_from(&pool, &registry, store.path(), &forge, &forge.repo_url()).await;
    forge.publish("v0.2.0", &newer_bytes(), |_| {}).await;
    let shown = installed::preview_update(&pool, &registry, &forge.endpoints(), "wasm-fixture")
        .await
        .unwrap()
        .release;
    forge
        .publish("v0.2.0", &newer_bytes(), |m| {
            m["hosts"] = serde_json::json!(["{base_url}", "collect.example"]);
        })
        .await;

    let Err(error) = installed::update(
        &pool,
        &registry,
        &knobas_app::sources::live::LiveSources::default(),
        store.path(),
        &forge.endpoints(),
        "wasm-fixture",
        Some(&shown.confirm_sha256),
        &[],
    )
    .await
    else {
        panic!("a host the reader was not shown must not switch in");
    };
    assert!(
        error
            .to_string()
            .contains("the release changed after it was checked"),
        "{error}"
    );
    let status = only(&pool, &registry).await;
    assert_eq!(status.artifact_sha256, sha_of(&first));
    assert_eq!(status.hosts, ["{base_url}"]);
}

// -- uninstall (#1210) -----------------------------------------------------------

async fn items_of(pool: &PgPool, source: &str) -> i64 {
    sqlx::query_scalar("select count(*) from sync.item where source_id = $1")
        .bind(source)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn source_ids(pool: &PgPool) -> Vec<String> {
    sqlx::query_scalar("select id from knobas.source_config order by id")
        .fetch_all(pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn uninstall_with_two_sources_asks_once_per_source_and_does_what_each_says() {
    let forge = Forge::start().await;
    let release = forge.publish("v0.1.0", &fixture_bytes(), |_| {}).await;
    let (pool, connector) = scratch("uninstall-two").await;
    let store = tempfile::tempdir().unwrap();
    let registry = Registry::default();
    install_from(&pool, &registry, store.path(), &forge, &forge.repo_url()).await;
    assert_eq!(
        add_and_sync(&pool, &connector, &registry, "quay-a").await,
        7
    );
    assert_eq!(
        add_and_sync(&pool, &connector, &registry, "quay-b").await,
        7
    );
    let secrets: Arc<dyn knobas_secrets::SecretStore> =
        Arc::new(knobas_secrets::MemoryStore::new());

    let asked: Vec<String> = only(&pool, &registry)
        .await
        .sources
        .into_iter()
        .map(|s| s.id)
        .collect();
    assert_eq!(
        asked,
        ["quay-a", "quay-b"],
        "the question names each source"
    );

    // One answer of two: refused, and nothing removed.
    let purge_a = Removal {
        source_id: "quay-a".to_owned(),
        purge_items: true,
    };
    let keep_b = Removal {
        source_id: "quay-b".to_owned(),
        purge_items: false,
    };
    let Err(error) = installed::uninstall(
        &pool,
        &secrets,
        &knobas_app::sources::live::LiveSources::default(),
        &registry,
        store.path(),
        "wasm-fixture",
        std::slice::from_ref(&purge_a),
    )
    .await
    else {
        panic!("an uninstall missing an answer must not happen");
    };
    assert!(matches!(error, InstallError::Unanswered { .. }), "{error}");
    assert!(
        error.to_string().contains("no answer for quay-b"),
        "{error}"
    );
    assert_eq!(source_ids(&pool).await, ["quay-a", "quay-b"]);
    assert!(builds(&registry));

    let removed = installed::uninstall(
        &pool,
        &secrets,
        &knobas_app::sources::live::LiveSources::default(),
        &registry,
        store.path(),
        "wasm-fixture",
        &[purge_a.clone(), keep_b.clone()],
    )
    .await
    .expect("every source answered");
    assert_eq!(removed, [purge_a, keep_b]);

    assert!(
        source_ids(&pool).await.is_empty(),
        "both sources are removed"
    );
    assert_eq!(
        items_of(&pool, "quay-a").await,
        0,
        "purge took quay-a's items"
    );
    assert_eq!(
        items_of(&pool, "quay-b").await,
        7,
        "keep left quay-b's items"
    );
    assert!(installed::list(&pool, &registry).await.unwrap().is_empty());
    assert!(!kinds(&registry).contains(&"wasm-fixture".to_owned()));
    assert!(!builds(&registry));
    assert!(!install::artifact_path(store.path(), &sha_of(&release)).exists());
}

// -- backup and restore (#1210) --------------------------------------------------

/// A backup service over a scratch database, reinstalling restored adapters
/// into `registry` and a store of its own.
async fn backup_service(
    label: &str,
    registry: &Registry,
    forge: &Forge,
) -> (
    Arc<knobas_app::backup::BackupState>,
    tempfile::TempDir,
    tempfile::TempDir,
) {
    let connector = knobas_db::test_util::scratch_database(label).await;
    let pool = connector.pool(2).await.unwrap();
    let archives = tempfile::tempdir().unwrap();
    let store = tempfile::tempdir().unwrap();
    let state = knobas_app::backup::BackupState::new(
        pool,
        connector,
        archives.path().to_path_buf(),
        Arc::new(knobas_secrets::MemoryStore::new()),
    )
    .with_adapters(knobas_app::backup::RestoreAdapters {
        registry: registry.clone(),
        store: store.path().to_path_buf(),
        endpoints: forge.endpoints(),
    });
    (Arc::new(state), archives, store)
}

/// The old machine: the fixture installed from the forge and a source of
/// it; answers its backup's file name and the old machine's archives.
async fn old_machine(label: &str, forge: &Forge) -> (String, tempfile::TempDir) {
    let registry = Registry::default();
    let (old, archives, store) = backup_service(label, &registry, forge).await;
    install_from(&old.pool, &registry, store.path(), forge, &forge.repo_url()).await;
    let secrets: Arc<dyn knobas_secrets::SecretStore> =
        Arc::new(knobas_secrets::MemoryStore::new());
    let input: knobas_app::sources::NewSource = serde_json::from_value(serde_json::json!({
        "id": "quay", "adapter_kind": "wasm-fixture", "display_name": "Harbour surveys",
        "base_url": "https://surveys.example", "auth_kind": "Pat", "config": { "fault": "none" },
        "secret": { "value": "t" }, "sync_interval_secs": 900, "enabled": true,
    }))
    .unwrap();
    knobas_app::sources::crud::add(&old.pool, &secrets, &registry, input)
        .await
        .unwrap();
    let archive = knobas_app::backup::export_now(&old).await.unwrap();
    (archive.file, archives)
}

#[tokio::test]
async fn a_backup_restored_on_a_fresh_profile_reinstalls_the_adapter_at_its_tag_and_hash() {
    let forge = Forge::start().await;
    let release = forge.publish("v0.1.0", &fixture_bytes(), |_| {}).await;
    let (file, old_archives) = old_machine("restore-old", &forge).await;
    // A newer release since: the restore must bring back the pinned one.
    forge.publish("v0.2.0", &newer_bytes(), |_| {}).await;

    let registry = Registry::default();
    let (fresh, archives, store) = backup_service("restore-fresh", &registry, &forge).await;
    std::fs::copy(old_archives.path().join(&file), archives.path().join(&file)).unwrap();
    knobas_app::backup::restore(&fresh, &file)
        .await
        .expect("the restore");

    let status = only(&fresh.pool, &registry).await;
    assert_eq!(status.tag.as_deref(), Some("v0.1.0"));
    assert_eq!(status.artifact_sha256, sha_of(&release));
    assert_eq!(status.refused, None);
    assert!(install::artifact_path(store.path(), &sha_of(&release)).is_file());
    assert!(builds(&registry));
    assert_eq!(source_ids(&fresh.pool).await, ["quay"]);
}

/// #2774: the adapters a restore reinstalls change the registry while the
/// app runs, as an install does, so the restore stores their declarations
/// itself and fills what that change dropped. Left to the next command's
/// store, a sync of the restored sources that wrote first had its tickets'
/// cards dropped by it, and nothing filled them before the next start.
#[tokio::test]
async fn a_restore_stores_the_reinstalled_adapters_declarations() {
    let forge = Forge::start().await;
    forge.publish("v0.1.0", &fixture_bytes(), |_| {}).await;
    let (file, old_archives) = old_machine("restore-declares-old", &forge).await;

    let registry = Registry::default();
    let (fresh, archives, _store) =
        backup_service("restore-declares-fresh", &registry, &forge).await;
    std::fs::copy(old_archives.path().join(&file), archives.path().join(&file)).unwrap();
    knobas_app::backup::restore(&fresh, &file)
        .await
        .expect("the restore");

    let declared = || {
        sqlx::query_scalar::<_, bool>(
            "select exists (select from sync.parent_declaration where adapter_kind = 'wasm-fixture')",
        )
        .fetch_one(&fresh.pool)
    };
    let waited = tokio::time::timeout(std::time::Duration::from_secs(60), async {
        while !declared().await.unwrap() {
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
    })
    .await;
    assert!(
        waited.is_ok(),
        "the restore stores the reinstalled fixture's declaration"
    );
}

#[tokio::test]
async fn a_restore_whose_release_artifact_changed_hash_is_refused_and_the_rest_proceeds() {
    let forge = Forge::start().await;
    let release = forge.publish("v0.1.0", &fixture_bytes(), |_| {}).await;
    let (file, old_archives) = old_machine("rehash-old", &forge).await;
    // The same tag, re-published with another artifact.
    let changed = forge.publish("v0.1.0", &newer_bytes(), |_| {}).await;

    let registry = Registry::default();
    let (fresh, archives, store) = backup_service("rehash-fresh", &registry, &forge).await;
    std::fs::copy(old_archives.path().join(&file), archives.path().join(&file)).unwrap();
    knobas_app::backup::restore(&fresh, &file)
        .await
        .expect("the restore itself stands");

    let status = only(&fresh.pool, &registry).await;
    assert_eq!(
        status.refused.as_deref(),
        Some(
            format!(
                "the release's artifact SHA-256 is now {}, and the backup pinned {}",
                sha_of(&changed),
                sha_of(&release)
            )
            .as_str()
        )
    );
    assert!(std::fs::read_dir(store.path()).map_or(true, |mut d| d.next().is_none()));
    assert!(!builds(&registry));
    assert_eq!(
        source_ids(&fresh.pool).await,
        ["quay"],
        "the rest of the restore proceeds"
    );
}

/// A manifest that still names the pinned hash over an artifact that is not
/// it: the bytes are what is held to the pin.
#[tokio::test]
async fn a_restore_whose_artifact_bytes_changed_under_the_same_manifest_is_refused() {
    let forge = Forge::start().await;
    let release = forge.publish("v0.1.0", &fixture_bytes(), |_| {}).await;
    let (file, old_archives) = old_machine("rebytes-old", &forge).await;
    let pinned = sha_of(&release);
    forge
        .publish("v0.1.0", &newer_bytes(), |m| {
            m["artifact"]["sha256"] = pinned.clone().into()
        })
        .await;

    let registry = Registry::default();
    let (fresh, archives, _store) = backup_service("rebytes-fresh", &registry, &forge).await;
    std::fs::copy(old_archives.path().join(&file), archives.path().join(&file)).unwrap();
    knobas_app::backup::restore(&fresh, &file).await.unwrap();

    let refused = only(&fresh.pool, &registry)
        .await
        .refused
        .unwrap_or_default();
    assert!(
        refused.contains(&format!("and the backup pinned {pinned}")),
        "{refused}"
    );
    assert!(!builds(&registry));
}

#[tokio::test]
async fn a_share_export_carries_no_external_adapter_record() {
    let forge = Forge::start().await;
    forge.publish("v0.1.0", &fixture_bytes(), |_| {}).await;
    let registry = Registry::default();
    let (state, archives, store) = backup_service("share-adapter", &registry, &forge).await;
    install_from(
        &state.pool,
        &registry,
        store.path(),
        &forge,
        &forge.repo_url(),
    )
    .await;
    let every = knobas_app::backup::ShareParts {
        links: true,
        assets: true,
        contexts: true,
        notes: true,
        time: true,
        sources: true,
        smart_lists: true,
        ticket_views: true,
        link_sets: true,
        state_colours: true,
    };
    let share = knobas_app::backup::share_export(&state, every)
        .await
        .unwrap();
    let backup = knobas_app::backup::export_now(&state).await.unwrap();

    let tables = |file: String| {
        let path = archives.path().join(file);
        async move {
            knobas_db::backup::archive_contents(&path)
                .await
                .unwrap()
                .into_iter()
                .filter(|e| e.kind == "TABLE DATA" && e.schema == "knobas")
                .map(|e| e.name)
                .collect::<Vec<_>>()
        }
    };
    assert!(
        !tables(share.file)
            .await
            .contains(&"external_adapter".to_owned())
    );
    assert!(
        tables(backup.file)
            .await
            .contains(&"external_adapter".to_owned()),
        "the backup is what carries the record, so the share export's absence is a choice"
    );
}

// -- the real public repository (live, `#[ignore]`) --------------------------------

/// Criterion 1's real public repository: `KNOBAS_ADAPTER_LIVE_REPO` names a
/// GitHub repository whose latest release carries a `knobas-adapter.json`
/// and the fixture component it names. Off the gate, because the gate takes
/// no network; run with
/// `KNOBAS_ADAPTER_LIVE_REPO=https://github.com/<o>/<r> cargo test -p knobas-app --test it -- --ignored a_public_github_repository`.
#[tokio::test]
#[ignore = "live: reaches github.com; set KNOBAS_ADAPTER_LIVE_REPO"]
async fn a_public_github_repository_installs_its_latest_release() {
    let repo = std::env::var("KNOBAS_ADAPTER_LIVE_REPO")
        .expect("KNOBAS_ADAPTER_LIVE_REPO names the public test repository");
    let (pool, _connector) = scratch("release-live").await;
    let store = tempfile::tempdir().unwrap();
    let registry = Registry::default();
    let endpoints = Endpoints::default();

    let installed =
        install::install_from(&pool, &registry, store.path(), &endpoints, &repo, None, &[])
            .await
            .unwrap_or_else(|error| panic!("{repo} must install: {error}"));
    assert!(installed.tag.is_some(), "a release has a tag");
    assert!(install::artifact_path(store.path(), &installed.artifact_sha256).is_file());
    let list = installed::check_updates(&pool, &registry, &endpoints)
        .await
        .unwrap();
    assert_eq!(
        list[0].update,
        Some(UpdateCheck::Current),
        "the latest is installed"
    );
}

/// An update that cannot reach its release is a failed check, not a
/// refusal: nothing was held to the checks.
#[tokio::test]
async fn an_update_that_cannot_reach_its_release_is_a_failed_check() {
    let forge = Forge::start().await;
    forge.publish("v0.1.0", &fixture_bytes(), |_| {}).await;
    let (pool, _connector) = scratch("update-unreachable").await;
    let store = tempfile::tempdir().unwrap();
    let registry = Registry::default();
    install_from(&pool, &registry, store.path(), &forge, &forge.repo_url()).await;
    forge.server.reset().await;

    let Err(error) = installed::update(
        &pool,
        &registry,
        &knobas_app::sources::live::LiveSources::default(),
        store.path(),
        &forge.endpoints(),
        "wasm-fixture",
        None,
        &[],
    )
    .await
    else {
        panic!("an unreachable release must not update");
    };
    assert!(
        matches!(
            only(&pool, &registry).await.update,
            Some(UpdateCheck::Failed { .. })
        ),
        "{error}"
    );
    assert!(builds(&registry));
}

// -- permissions (#2659, ADR-0065) ---------------------------------------------

const SIGN_IN: &str = "Without it, signing in to an instance behind SSO fails.";

/// The permission to see the credential, required, as a manifest asks for it.
fn asks_credential(m: &mut serde_json::Value) {
    m["permissions"] = serde_json::json!([
        { "id": "credential", "required": true, "without": SIGN_IN },
    ]);
}

/// What the loaded adapter's component was told it holds, as the fixture's
/// `test_connection` reads it back.
async fn told(registry: &Registry) -> serde_json::Value {
    told_by(registry, "surveys").await
}

/// What the component was told it holds, in the source `id` builds.
async fn told_by(registry: &Registry, id: &str) -> serde_json::Value {
    let source = registry
        .build(knobas_source::instance::SourceInstance {
            id: id.to_owned(),
            kind: "wasm-fixture".to_owned(),
            display_name: "Harbour surveys".to_owned(),
            base_url: String::new(),
            auth: None,
            secret: None,
            account: None,
            config: serde_json::json!({ "fault": "none" }),
        })
        .expect("the fixture builds");
    let info = source
        .test_connection()
        .await
        .expect("the fixture connects");
    let detail: serde_json::Value = serde_json::from_str(&info.detail.unwrap()).unwrap();
    detail["permissions"].clone()
}

async fn preview_install(forge: &Forge, registry: &Registry) -> install::AdapterPreview {
    install::preview_install(registry, &forge.endpoints(), &forge.repo_url())
        .await
        .expect("the release passes every check")
}

async fn install_confirmed(
    pool: &PgPool,
    registry: &Registry,
    store: &Path,
    forge: &Forge,
    confirmed: &str,
) -> Result<install::InstalledAdapter, InstallError> {
    install_declining(pool, registry, store, forge, confirmed, &[]).await
}

/// A confirmed install whose dialog switched off each of `declined` (#2660).
async fn install_declining(
    pool: &PgPool,
    registry: &Registry,
    store: &Path,
    forge: &Forge,
    confirmed: &str,
    declined: &[Permission],
) -> Result<install::InstalledAdapter, InstallError> {
    install::install_from(
        pool,
        registry,
        store,
        &forge.endpoints(),
        &forge.repo_url(),
        Some(confirmed),
        declined,
    )
    .await
}

/// The preview carries each permission the manifest asks for; the confirmed
/// install stores what the reader confirmed, and the component holds it, also
/// after a restart reads the row again.
#[tokio::test]
async fn a_confirmed_install_holds_the_permissions_its_preview_showed() {
    let forge = Forge::start().await;
    forge
        .publish("v0.1.0", &fixture_bytes(), |m| {
            m["permissions"] = serde_json::json!([
                { "id": "credential", "required": true, "without": SIGN_IN },
                { "id": "passwords", "required": false, "without": "No secret reads." },
            ]);
        })
        .await;
    let (pool, _connector) = scratch("permissions-install").await;
    let store = tempfile::tempdir().unwrap();
    let registry = Registry::default();

    let shown = preview_install(&forge, &registry).await;
    assert_eq!(
        shown.permissions,
        [
            install::AdapterPermission {
                id: "credential".to_owned(),
                required: true,
                without: SIGN_IN.to_owned(),
            },
            install::AdapterPermission {
                id: "passwords".to_owned(),
                required: false,
                without: "No secret reads.".to_owned(),
            },
        ]
    );
    install_confirmed(
        &pool,
        &registry,
        store.path(),
        &forge,
        &shown.confirm_sha256,
    )
    .await
    .expect("the confirmed release installs");
    // An optional permission the dialog left switched on is held with the rest.
    assert_eq!(
        told(&registry).await,
        serde_json::json!(["credential", "passwords"])
    );

    let restarted = Registry::default();
    install::load_installed(&pool, &restarted, store.path())
        .await
        .unwrap();
    assert_eq!(
        told(&restarted).await,
        serde_json::json!(["credential", "passwords"])
    );
}

/// An adapter whose manifest asks for nothing holds nothing.
#[tokio::test]
async fn an_install_that_asks_for_nothing_holds_nothing() {
    let forge = Forge::start().await;
    forge.publish("v0.1.0", &fixture_bytes(), |_| {}).await;
    let (pool, _connector) = scratch("permissions-none").await;
    let store = tempfile::tempdir().unwrap();
    let registry = Registry::default();
    let shown = preview_install(&forge, &registry).await;
    assert!(shown.permissions.is_empty());
    install_confirmed(
        &pool,
        &registry,
        store.path(),
        &forge,
        &shown.confirm_sha256,
    )
    .await
    .unwrap();
    assert_eq!(told(&registry).await, serde_json::json!([]));
}

/// The confirm hash covers the permissions: a manifest that asks for one,
/// or says another sentence, after the preview, around the same artifact, is
/// refused as changed. An install no reader confirmed takes no permission.
#[tokio::test]
async fn an_install_whose_permissions_changed_after_the_preview_is_refused() {
    let forge = Forge::start().await;
    forge.publish("v0.1.0", &fixture_bytes(), |_| {}).await;
    let (pool, _connector) = scratch("permissions-changed").await;
    let store = tempfile::tempdir().unwrap();
    let registry = Registry::default();
    let shown = preview_install(&forge, &registry).await;
    forge
        .publish("v0.1.0", &fixture_bytes(), asks_credential)
        .await;

    let Err(error) = install_confirmed(
        &pool,
        &registry,
        store.path(),
        &forge,
        &shown.confirm_sha256,
    )
    .await
    else {
        panic!("a permission the reader was not shown must not install");
    };
    assert_eq!(
        error.to_ipc().message,
        "the release changed after it was checked: its artifact, hosts, limits or permissions \
         are not the ones shown"
    );
    let asked = preview_install(&forge, &registry).await;
    forge
        .publish("v0.1.0", &fixture_bytes(), |m| {
            asks_credential(m);
            m["permissions"][0]["without"] = "Nothing at all stops working.".into();
        })
        .await;
    assert!(
        install_confirmed(
            &pool,
            &registry,
            store.path(),
            &forge,
            &asked.confirm_sha256
        )
        .await
        .is_err(),
        "another sentence is another permission list"
    );

    let Err(unconfirmed) = install::install_from(
        &pool,
        &registry,
        store.path(),
        &forge.endpoints(),
        &forge.repo_url(),
        None,
        &[],
    )
    .await
    else {
        panic!("an install no reader confirmed takes no permission");
    };
    assert_eq!(
        unconfirmed.to_ipc().message,
        "the release asks for the permission \"credential\", which no reader confirmed"
    );
    assert!(installed::list(&pool, &registry).await.unwrap().is_empty());
}

/// An update that asks for a permission the adapter did not have shows it
/// beside what is installed, and switches only on a fresh confirm: never
/// unconfirmed, never on a confirm from before the permission was asked.
#[tokio::test]
async fn an_update_asking_for_a_new_permission_shows_it_and_needs_a_fresh_confirm() {
    let forge = Forge::start().await;
    forge.publish("v0.1.0", &fixture_bytes(), |_| {}).await;
    let (pool, _connector) = scratch("permissions-update").await;
    let store = tempfile::tempdir().unwrap();
    let registry = Registry::default();
    install_from(&pool, &registry, store.path(), &forge, &forge.repo_url()).await;
    forge.publish("v0.2.0", &newer_bytes(), |_| {}).await;
    let before = installed::preview_update(&pool, &registry, &forge.endpoints(), "wasm-fixture")
        .await
        .unwrap()
        .release
        .confirm_sha256;
    let newer = forge
        .publish("v0.2.0", &newer_bytes(), asks_credential)
        .await;

    let preview = installed::preview_update(&pool, &registry, &forge.endpoints(), "wasm-fixture")
        .await
        .unwrap();
    assert!(preview.installed.permissions.is_empty());
    assert_eq!(
        preview.release.permissions,
        [install::AdapterPermission {
            id: "credential".to_owned(),
            required: true,
            without: SIGN_IN.to_owned(),
        }]
    );
    for confirmed in [None, Some(before.as_str())] {
        let Err(error) = installed::update(
            &pool,
            &registry,
            &knobas_app::sources::live::LiveSources::default(),
            store.path(),
            &forge.endpoints(),
            "wasm-fixture",
            confirmed,
            &[],
        )
        .await
        else {
            panic!("{confirmed:?} is no confirm of the new permission");
        };
        assert_eq!(
            error.to_ipc().code,
            knobas_app::IpcErrorCode::Invalid,
            "{error}"
        );
        assert_eq!(only(&pool, &registry).await.tag.as_deref(), Some("v0.1.0"));
        assert_eq!(told(&registry).await, serde_json::json!([]));
    }

    installed::update(
        &pool,
        &registry,
        &knobas_app::sources::live::LiveSources::default(),
        store.path(),
        &forge.endpoints(),
        "wasm-fixture",
        Some(&preview.release.confirm_sha256),
        &[],
    )
    .await
    .expect("the fresh confirm switches");
    assert_eq!(only(&pool, &registry).await.artifact_sha256, sha_of(&newer));
    assert_eq!(told(&registry).await, serde_json::json!(["credential"]));
    let again = installed::preview_update(&pool, &registry, &forge.endpoints(), "wasm-fixture")
        .await
        .unwrap();
    assert_eq!(again.installed.permissions, again.release.permissions);
}

/// The stored permissions are the `knobas` schema's, so a backup carries
/// them and the restore's reinstall holds them again (#2659's ruling).
#[tokio::test]
async fn a_backup_restored_holds_the_permissions_the_install_held() {
    let forge = Forge::start().await;
    forge
        .publish("v0.1.0", &fixture_bytes(), asks_credential)
        .await;
    let registry = Registry::default();
    let (old, old_archives, old_store) = backup_service("permissions-old", &registry, &forge).await;
    let shown = preview_install(&forge, &registry).await;
    install_confirmed(
        &old.pool,
        &registry,
        old_store.path(),
        &forge,
        &shown.confirm_sha256,
    )
    .await
    .unwrap();
    let file = knobas_app::backup::export_now(&old).await.unwrap().file;

    let restored = Registry::default();
    let (fresh, archives, _store) = backup_service("permissions-fresh", &restored, &forge).await;
    std::fs::copy(old_archives.path().join(&file), archives.path().join(&file)).unwrap();
    knobas_app::backup::restore(&fresh, &file)
        .await
        .expect("the restore");

    assert_eq!(only(&fresh.pool, &restored).await.refused, None);
    assert_eq!(told(&restored).await, serde_json::json!(["credential"]));
}

// -- an optional permission's switch (#2660, #2661) ------------------------------

const NO_SECRETS: &str = "Without it, the adapter fills no passwords role.";

/// A required credential and an optional passwords role, as a manifest asks.
fn asks_both(m: &mut serde_json::Value) {
    m["permissions"] = serde_json::json!([
        { "id": "credential", "required": true, "without": SIGN_IN },
        { "id": "passwords", "required": false, "without": NO_SECRETS },
    ]);
}

/// A backup carries the reader's choice too: an optional permission the
/// install went without is not held after the restore's reinstall (#2660).
#[tokio::test]
async fn a_backup_restored_goes_without_the_permission_the_reader_declined() {
    let forge = Forge::start().await;
    forge.publish("v0.1.0", &fixture_bytes(), asks_both).await;
    let registry = Registry::default();
    let (old, old_archives, old_store) = backup_service("declined-old", &registry, &forge).await;
    let shown = preview_install(&forge, &registry).await;
    install_declining(
        &old.pool,
        &registry,
        old_store.path(),
        &forge,
        &shown.confirm_sha256,
        &[Permission::Passwords],
    )
    .await
    .unwrap();
    let file = knobas_app::backup::export_now(&old).await.unwrap().file;

    let restored = Registry::default();
    let (fresh, archives, _store) = backup_service("declined-fresh", &restored, &forge).await;
    std::fs::copy(old_archives.path().join(&file), archives.path().join(&file)).unwrap();
    knobas_app::backup::restore(&fresh, &file)
        .await
        .expect("the restore");

    let row = only(&fresh.pool, &restored).await;
    assert_eq!(row.refused, None);
    assert_eq!(
        row.permissions
            .iter()
            .map(|p| (p.id.as_str(), p.held))
            .collect::<Vec<_>>(),
        [("credential", true), ("passwords", false)]
    );
    assert_eq!(told(&restored).await, serde_json::json!(["credential"]));
}

/// The install dialog's switch: a confirmed install that went without an
/// optional permission stores it so, and the component of every source of
/// the adapter reads that it does not hold it, also after a restart.
#[tokio::test]
async fn an_install_that_declines_an_optional_permission_holds_only_the_rest() {
    let forge = Forge::start().await;
    forge.publish("v0.1.0", &fixture_bytes(), asks_both).await;
    let (pool, _connector) = scratch("permissions-declined").await;
    let store = tempfile::tempdir().unwrap();
    let registry = Registry::default();
    let shown = preview_install(&forge, &registry).await;

    install_declining(
        &pool,
        &registry,
        store.path(),
        &forge,
        &shown.confirm_sha256,
        &[Permission::Passwords],
    )
    .await
    .expect("going without an optional permission installs");
    for id in ["surveys", "harbour-archive"] {
        assert_eq!(
            told_by(&registry, id).await,
            serde_json::json!(["credential"]),
            "{id}"
        );
    }

    let restarted = Registry::default();
    install::load_installed(&pool, &restarted, store.path())
        .await
        .unwrap();
    assert_eq!(told(&restarted).await, serde_json::json!(["credential"]));
}

/// Declining a required permission is not offered: a confirm that sends it
/// declined is refused, and nothing is installed.
#[tokio::test]
async fn an_install_that_declines_a_required_permission_is_refused() {
    let forge = Forge::start().await;
    forge.publish("v0.1.0", &fixture_bytes(), asks_both).await;
    let (pool, _connector) = scratch("permissions-required").await;
    let store = tempfile::tempdir().unwrap();
    let registry = Registry::default();
    let shown = preview_install(&forge, &registry).await;

    let Err(error) = install_declining(
        &pool,
        &registry,
        store.path(),
        &forge,
        &shown.confirm_sha256,
        &[Permission::Credential],
    )
    .await
    else {
        panic!("a required permission cannot be declined");
    };
    let ipc = error.to_ipc();
    assert_eq!(ipc.code, knobas_app::IpcErrorCode::Invalid);
    assert_eq!(
        ipc.message,
        "the permission \"credential\" is required: the way to go without it is not to install \
         the adapter"
    );
    assert!(installed::list(&pool, &registry).await.unwrap().is_empty());
    registry
        .check_free("wasm-fixture")
        .expect("nothing was installed");
}

/// An update keeps the reader's earlier choices and asks only about what is
/// new: a newly asked optional permission the update's dialog switched off is
/// not held, and an earlier choice is not moved by a decline it sends.
#[tokio::test]
async fn an_update_keeps_earlier_choices_and_asks_only_about_what_is_new() {
    let forge = Forge::start().await;
    forge
        .publish("v0.1.0", &fixture_bytes(), |m| {
            m["permissions"] = serde_json::json!([
                { "id": "passwords", "required": false, "without": NO_SECRETS },
            ]);
        })
        .await;
    let (pool, _connector) = scratch("permissions-update-new").await;
    let store = tempfile::tempdir().unwrap();
    let registry = Registry::default();
    let shown = preview_install(&forge, &registry).await;
    install_confirmed(
        &pool,
        &registry,
        store.path(),
        &forge,
        &shown.confirm_sha256,
    )
    .await
    .unwrap();
    forge
        .publish("v0.2.0", &newer_bytes(), |m| {
            m["permissions"] = serde_json::json!([
                { "id": "passwords", "required": false, "without": NO_SECRETS },
                { "id": "credential", "required": false, "without": SIGN_IN },
            ]);
        })
        .await;
    let preview = installed::preview_update(&pool, &registry, &forge.endpoints(), "wasm-fixture")
        .await
        .unwrap();

    installed::update(
        &pool,
        &registry,
        &knobas_app::sources::live::LiveSources::default(),
        store.path(),
        &forge.endpoints(),
        "wasm-fixture",
        Some(&preview.release.confirm_sha256),
        &[Permission::Passwords, Permission::Credential],
    )
    .await
    .expect("the confirmed update switches");
    assert_eq!(told(&registry).await, serde_json::json!(["passwords"]));
}

/// Each permission as Settings lists it (#2661).
fn held_line(id: &str, required: bool, without: &str, held: bool) -> installed::HeldPermission {
    installed::HeldPermission {
        id: id.to_owned(),
        required,
        without: without.to_owned(),
        held,
    }
}

/// Settings lists each permission an installed adapter asks for, with the
/// author's sentence and whether it holds it.
#[tokio::test]
async fn settings_lists_each_permission_whether_it_is_held_and_its_sentence() {
    let forge = Forge::start().await;
    forge.publish("v0.1.0", &fixture_bytes(), asks_both).await;
    let (pool, _connector) = scratch("permissions-listed").await;
    let store = tempfile::tempdir().unwrap();
    let registry = Registry::default();
    let shown = preview_install(&forge, &registry).await;
    install_declining(
        &pool,
        &registry,
        store.path(),
        &forge,
        &shown.confirm_sha256,
        &[Permission::Passwords],
    )
    .await
    .unwrap();

    assert_eq!(
        only(&pool, &registry).await.permissions,
        [
            held_line("credential", true, SIGN_IN, true),
            held_line("passwords", false, NO_SECRETS, false),
        ]
    );
}

/// The live reads' registry, counting the sources it builds.
struct Counting {
    inner: Registry,
    builds: std::sync::atomic::AtomicUsize,
}

impl knobas_sync::scheduler::AdapterRegistry for Counting {
    fn descriptors(&self) -> Vec<knobas_source::SourceDescriptor> {
        self.inner.templates()
    }

    fn build(
        &self,
        instance: knobas_source::instance::SourceInstance,
    ) -> Result<Box<dyn knobas_source::Source>, knobas_source::SourceError> {
        self.builds
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.inner.build(instance)
    }
}

/// A source `surveys` of the installed fixture, read as a page reads it:
/// through the live reads, over a registry that counts its builds.
struct LiveReads {
    pool: PgPool,
    counting: Arc<Counting>,
    secrets: Arc<dyn knobas_secrets::SecretStore>,
    live: knobas_app::sources::live::LiveSources,
}

impl LiveReads {
    async fn of(pool: &PgPool, registry: &Registry) -> Self {
        sqlx::query(
            "insert into knobas.source_config (id, kind, display_name, base_url, auth_kind, config)
             values ('surveys', 'wasm-fixture', 'Harbour surveys', '', 'none', '{\"fault\": \"none\"}')",
        )
        .execute(pool)
        .await
        .unwrap();
        Self {
            pool: pool.clone(),
            counting: Arc::new(Counting {
                inner: registry.clone(),
                builds: std::sync::atomic::AtomicUsize::new(0),
            }),
            secrets: Arc::new(knobas_secrets::MemoryStore::new()),
            live: knobas_app::sources::live::LiveSources::default(),
        }
    }

    async fn read(&self) {
        let reads: Arc<dyn knobas_sync::scheduler::AdapterRegistry> = self.counting.clone();
        knobas_app::sources::crud::view(
            &self.pool,
            &self.secrets,
            &reads,
            &self.live,
            "surveys:survey-2",
            None,
        )
        .await
        .expect("the survey reads")
        .expect("a survey has a view");
    }

    fn builds(&self) -> usize {
        self.counting
            .builds
            .load(std::sync::atomic::Ordering::SeqCst)
    }
}

/// Switching an optional permission in Settings stores the choice and
/// rebuilds the adapter's sources: the component holds the new choice on its
/// next call, the live reads build their source again, and a restart loads
/// the choice. Switched back on, it is held again.
#[tokio::test]
async fn switching_an_optional_permission_stores_it_and_rebuilds_the_sources() {
    let forge = Forge::start().await;
    forge.publish("v0.1.0", &fixture_bytes(), asks_both).await;
    let (pool, _connector) = scratch("permissions-switched").await;
    let store = tempfile::tempdir().unwrap();
    let registry = Registry::default();
    let shown = preview_install(&forge, &registry).await;
    install_confirmed(
        &pool,
        &registry,
        store.path(),
        &forge,
        &shown.confirm_sha256,
    )
    .await
    .unwrap();
    let reads = LiveReads::of(&pool, &registry).await;
    reads.read().await;
    reads.read().await;
    assert_eq!(
        reads.builds(),
        1,
        "the live reads keep the source they built"
    );

    let status = installed::switch_permission(
        &pool,
        &registry,
        &reads.live,
        "wasm-fixture",
        "passwords",
        false,
    )
    .await
    .expect("an optional permission switches");
    assert_eq!(
        status.permissions,
        [
            held_line("credential", true, SIGN_IN, true),
            held_line("passwords", false, NO_SECRETS, false),
        ]
    );
    assert_eq!(told(&registry).await, serde_json::json!(["credential"]));
    reads.read().await;
    assert_eq!(
        reads.builds(),
        2,
        "the switch rebuilt the live reads' source"
    );

    let restarted = Registry::default();
    install::load_installed(&pool, &restarted, store.path())
        .await
        .unwrap();
    assert_eq!(told(&restarted).await, serde_json::json!(["credential"]));

    installed::switch_permission(
        &pool,
        &registry,
        &reads.live,
        "wasm-fixture",
        "passwords",
        true,
    )
    .await
    .unwrap();
    assert_eq!(
        told(&registry).await,
        serde_json::json!(["credential", "passwords"])
    );
}

/// A required permission has no switch: switching it off is refused and
/// changes nothing; so is an id the adapter does not ask for, one knobas
/// does not know, and an adapter that is not installed.
#[tokio::test]
async fn a_required_or_unasked_permission_does_not_switch() {
    let forge = Forge::start().await;
    forge
        .publish("v0.1.0", &fixture_bytes(), asks_credential)
        .await;
    let (pool, _connector) = scratch("permissions-no-switch").await;
    let store = tempfile::tempdir().unwrap();
    let registry = Registry::default();
    let shown = preview_install(&forge, &registry).await;
    install_confirmed(
        &pool,
        &registry,
        store.path(),
        &forge,
        &shown.confirm_sha256,
    )
    .await
    .unwrap();
    let live = knobas_app::sources::live::LiveSources::default();

    for (kind, id, on, message) in [
        (
            "wasm-fixture",
            "credential",
            false,
            "the permission \"credential\" is required: the way to go without it is not to \
             install the adapter",
        ),
        (
            "wasm-fixture",
            "passwords",
            true,
            "the adapter does not ask for the permission \"passwords\"",
        ),
        (
            "wasm-fixture",
            "disk",
            true,
            "permission \"disk\" is not one this knobas knows (credential, passwords)",
        ),
        (
            "nautical-charts",
            "credential",
            true,
            "no external adapter of kind \"nautical-charts\" is installed",
        ),
    ] {
        let Err(error) = installed::switch_permission(&pool, &registry, &live, kind, id, on).await
        else {
            panic!("{kind} {id} must not switch");
        };
        assert_eq!(error.to_ipc().message, message);
    }
    assert_eq!(told(&registry).await, serde_json::json!(["credential"]));
    assert_eq!(
        only(&pool, &registry).await.permissions,
        [held_line("credential", true, SIGN_IN, true)]
    );
}

/// An update switches the live reads too: a page's next read builds its
/// source again from the new release, not from the one it built before.
#[tokio::test]
async fn an_update_rebuilds_the_live_reads_source() {
    let forge = Forge::start().await;
    forge.publish("v0.1.0", &fixture_bytes(), |_| {}).await;
    let (pool, _connector) = scratch("update-live").await;
    let store = tempfile::tempdir().unwrap();
    let registry = Registry::default();
    install_from(&pool, &registry, store.path(), &forge, &forge.repo_url()).await;
    let reads = LiveReads::of(&pool, &registry).await;
    reads.read().await;
    assert_eq!(reads.builds(), 1);
    forge.publish("v0.2.0", &newer_bytes(), |_| {}).await;

    installed::update(
        &pool,
        &registry,
        &reads.live,
        store.path(),
        &forge.endpoints(),
        "wasm-fixture",
        None,
        &[],
    )
    .await
    .expect("the newer release switches");
    reads.read().await;
    assert_eq!(
        reads.builds(),
        2,
        "the update rebuilt the live reads' source"
    );
}
