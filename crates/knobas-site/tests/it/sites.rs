//! The controller on the fake platform (decisions §10, §14, §17, §24): every
//! command, hook and lifetime rule, with no window.

use std::collections::HashMap;
use std::sync::Arc;

use knobas_site::fake::{FakeHost, FakeShell};
use knobas_site::host::ViewEvent;
use knobas_site::keys::Platform;
use knobas_site::policy::{Base, OtherSite, SiteRules};
use knobas_site::sites::{SiteAct, SiteAsked, SiteInsets, SiteRoutedTo, install_host};
use knobas_site::state::{SiteFailure, SitePhase};
use knobas_site::{Config, SiteError, SiteEvent, Sites};

struct World {
    sites: Sites,
    shell: Arc<FakeShell>,
    host: FakeHost,
    _dir: std::path::PathBuf,
}

fn rules(base: &str) -> SiteRules {
    SiteRules {
        base: Base::parse(base).unwrap(),
        allowed: vec![],
        others: vec![],
        confined: false,
    }
}

/// Keep the lines `no_log_line_holds_the_password` captures from being switched off by another
/// test (#2697). While at most one subscriber is registered, `tracing` asks only the thread that
/// reaches a line first whether anyone listens, and keeps the answer for the whole process. With
/// two more registered for good, it asks every subscriber.
fn ask_every_subscriber() {
    use tracing::{Dispatch, subscriber::NoSubscriber};
    static KEPT: std::sync::OnceLock<[Dispatch; 2]> = std::sync::OnceLock::new();
    KEPT.get_or_init(|| [(); 2].map(|()| Dispatch::new(NoSubscriber::default())));
}

fn world() -> World {
    ask_every_subscriber();
    let shell = Arc::new(FakeShell::new());
    let host = FakeHost::default();
    install_host(Box::new(host.clone()));
    let dir = std::env::temp_dir().join(format!(
        "knobas-site-test-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    let sites = Sites::new(
        shell.clone(),
        Config {
            profile_dir: dir.clone(),
            keychain_service: "dev.knobas.desktop.test".into(),
            downloads_dir: Some(dir.join("Downloads")),
            devtools: false,
            platform: Platform::Mac,
        },
    );
    let mut map = HashMap::new();
    let mut jira = rules("https://jira.example");
    jira.others = vec![OtherSite {
        source: "wiki".into(),
        base: Base::parse("https://wiki.example").unwrap(),
    }];
    map.insert("jira".to_owned(), jira);
    map.insert("wiki".to_owned(), rules("https://wiki.example"));
    map.insert("kuma".to_owned(), rules("https://kuma.example"));
    sites.set_rules(map);
    World {
        sites,
        shell,
        host,
        _dir: dir,
    }
}

const INSETS: SiteInsets = SiteInsets {
    top: 93.0,
    right: 0.0,
    bottom: 28.0,
    left: 0.0,
};

fn statuses(shell: &FakeShell) -> Vec<knobas_site::state::SiteStatus> {
    shell
        .take_events()
        .into_iter()
        .filter_map(|event| match event {
            SiteEvent::Status(status) => Some(status),
            _ => None,
        })
        .collect()
}

async fn open_live(w: &World, source: &str, url: &str) {
    assert_eq!(
        w.sites.open(source, None, INSETS, false).await,
        Ok(SiteAsked {
            done: true,
            asks: None
        })
    );
    w.host.report(source, ViewEvent::Committed(url.into()));
    w.shell.drain();
}

#[tokio::test(flavor = "current_thread", start_paused = true)]
async fn an_address_the_site_may_not_show_is_invalid_and_a_source_with_the_switch_off_is_not_offered()
 {
    let w = world();
    assert!(matches!(
        w.sites
            .open("jira", Some("https://evil.test/".into()), INSETS, false)
            .await,
        Err(SiteError::Invalid(_))
    ));
    assert!(
        matches!(
            w.sites
                .open("jira", Some("https://wiki.example/x".into()), INSETS, false)
                .await,
            Err(SiteError::Invalid(_))
        ),
        "another source's address is that source's site"
    );
    assert!(matches!(
        w.sites
            .open("jira", Some("javascript:alert(1)".into()), INSETS, false)
            .await,
        Err(SiteError::Invalid(_))
    ));
    assert_eq!(
        w.sites.open("gitea", None, INSETS, false).await,
        Err(SiteError::NotOffered)
    );
    assert!(w.host.calls.borrow().is_empty(), "nothing was made");
}

#[tokio::test(flavor = "current_thread", start_paused = true)]
async fn a_redirect_to_an_unknown_host_while_landing_asks_and_allowing_lands_again() {
    let w = world();
    w.sites.open("jira", None, INSETS, false).await.unwrap();
    w.sites.show("jira", INSETS, true, true);
    assert!(w.host.navigate("jira", "https://jira.example/login"));
    assert!(
        !w.host
            .navigate("jira", "https://idp.example/sso?SAMLRequest=x")
    );
    w.shell.drain();
    let status = statuses(&w.shell).pop().unwrap();
    assert_eq!(status.phase, SitePhase::Asks);
    assert_eq!(status.asks_origin.as_deref(), Some("https://idp.example"));
    assert!(matches!(
        w.sites.answer("jira", "https://other.example", true),
        Err(SiteError::Invalid(_))
    ));
    assert_eq!(
        w.sites.answer("jira", "https://idp.example", true),
        Ok(None)
    );
    let view = w.host.view("jira");
    assert!(
        view.borrow()
            .calls
            .contains(&"load https://jira.example/".to_owned()),
        "the landing again"
    );
    assert!(
        w.host
            .navigate("jira", "https://idp.example/sso?SAMLRequest=x"),
        "now allowed"
    );
    assert!(
        w.sites
            .rules("jira")
            .unwrap()
            .allowed
            .iter()
            .any(|o| o.host == "idp.example")
    );
}

#[tokio::test(flavor = "current_thread", start_paused = true)]
async fn after_landing_an_unknown_host_goes_to_the_browser_and_another_sources_to_its_site() {
    let w = world();
    open_live(&w, "jira", "https://jira.example/").await;
    w.shell.take_events();
    assert!(!w.host.navigate("jira", "https://news.example/a"));
    assert!(!w.host.navigate("jira", "https://wiki.example/display/PAY"));
    assert!(!w.host.navigate("jira", "file:///etc/passwd"));
    let routed: Vec<_> = w
        .shell
        .take_events()
        .into_iter()
        .filter_map(|e| match e {
            SiteEvent::Routed(r) => Some(r),
            _ => None,
        })
        .collect();
    assert_eq!(routed[0].to, SiteRoutedTo::Browser);
    assert_eq!(routed[0].url, "https://news.example/a");
    assert_eq!(routed[1].to, SiteRoutedTo::Site);
    assert_eq!(routed[1].other.as_deref(), Some("wiki"));
    assert_eq!(routed[2].to, SiteRoutedTo::Refused);
    assert_eq!(routed[2].host, "file");
    assert_eq!(
        routed[2].url, "",
        "a refused address goes nowhere, not even to the page"
    );
}

#[tokio::test(flavor = "current_thread", start_paused = true)]
async fn a_forget_that_cannot_delete_yet_goes_on_the_list() {
    let w = world();
    *w.host.forget_holds.borrow_mut() = true;
    w.sites.forget("jira", true).await.unwrap();
    let list = w._dir.join("sites").join("forget.list");
    assert_eq!(std::fs::read_to_string(&list).unwrap(), "jira\n");
    assert!(matches!(
        w.sites.forget("../x", true).await,
        Err(SiteError::Invalid(_))
    ));
    std::fs::remove_dir_all(&w._dir).unwrap();
}

#[tokio::test(flavor = "current_thread", start_paused = true)]
async fn a_download_is_saved_under_downloads_with_an_id_knobas_gave() {
    let w = world();
    open_live(&w, "jira", "https://jira.example/").await;
    let (path, id) = w.host.download("jira", "../../evil.exe").unwrap();
    assert_eq!(path, w._dir.join("Downloads").join("evil.exe"));
    let id = u32::try_from(id).unwrap();
    assert_eq!(w.sites.download_path(id), Ok(path));
    assert!(matches!(
        w.sites.download_path(999),
        Err(SiteError::Invalid(_))
    ));
}

#[tokio::test(flavor = "current_thread", start_paused = true)]
async fn a_title_is_cleaned_and_the_address_follows_a_push_state() {
    let w = world();
    open_live(&w, "jira", "https://jira.example/").await;
    w.host
        .report("jira", ViewEvent::Title("PAY-1 <b>x</b>\n\u{202E}".into()));
    w.host.report(
        "jira",
        ViewEvent::History {
            url: Some("https://jira.example/browse/PAY-1?focused=1".into()),
            can_back: true,
            can_forward: false,
            loading: None,
        },
    );
    w.shell.drain();
    let status = &w.sites.statuses()[0];
    assert_eq!(status.title, "PAY-1 <b>x</b>");
    assert_eq!(
        status.url.as_deref(),
        Some("https://jira.example/browse/PAY-1?focused=1")
    );
    assert!(status.can_back);
}

// -- the saved web sign-in (ADR-0050, decisions §13 (b), ux29) ---------------

fn sign_ins(w: &World, saved: bool) {
    use knobas_site::sign_in::SignInRule;
    let mut map = HashMap::new();
    map.insert(
        "jira".to_owned(),
        SignInRule {
            saved,
            paths: vec!["/login.jsp".into()],
            any_page: false,
        },
    );
    map.insert(
        "kuma".to_owned(),
        SignInRule {
            saved,
            paths: vec![],
            any_page: true,
        },
    );
    w.sites.set_sign_ins(map);
    w.shell.drain();
}

fn asked(w: &World) -> Vec<String> {
    std::mem::take(&mut *w.shell.sign_ins.lock().unwrap())
}

fn last_status(w: &World, source: &str) -> knobas_site::state::SiteStatus {
    w.sites
        .statuses()
        .into_iter()
        .find(|status| status.source == source)
        .expect("the site is open")
}

/// What the shell does when asked: hand over the saved sign-in.
fn hand_over(w: &World, source: &str) {
    w.sites
        .fill_with(source, "bjorn".into(), "s3cr3t-Pa55".into());
    w.shell.drain();
}

#[tokio::test(flavor = "current_thread", start_paused = true)]
async fn the_fill_is_refused_natively_off_the_own_origin_in_a_redirect_and_with_nothing_saved() {
    let w = world();
    sign_ins(&w, false);
    open_live(&w, "jira", "https://jira.example/login.jsp").await;
    w.host.report(
        "jira",
        ViewEvent::Finished("https://jira.example/login.jsp".into()),
    );
    w.shell.drain();
    assert!(asked(&w).is_empty(), "nothing saved, nothing asked");
    assert!(!last_status(&w, "jira").fill);
    assert!(matches!(
        w.sites.press_fill("jira"),
        Err(SiteError::Invalid(_))
    ));
    // Even if a sign-in reached it, nothing saved is nothing typed.
    hand_over(&w, "jira");
    assert!(w.host.view("jira").borrow().sign_ins.is_empty());

    sign_ins(&w, true);
    let view = w.host.view("jira");
    // In a redirect: committed on its own origin, the engine already
    // elsewhere.
    view.borrow_mut().url = Some("https://sso.example/login".into());
    hand_over(&w, "jira");
    assert!(
        view.borrow().sign_ins.is_empty(),
        "never into a page in a redirect"
    );
    // On an allowed address: a provider's page is the provider's.
    let mut map = HashMap::new();
    let mut jira = rules("https://jira.example");
    jira.allowed = vec![knobas_site::policy::Origin::parse("https://sso.example").unwrap()];
    map.insert("jira".to_owned(), jira);
    w.sites.set_rules(map);
    w.host.report(
        "jira",
        ViewEvent::Committed("https://sso.example/login".into()),
    );
    w.shell.drain();
    hand_over(&w, "jira");
    assert!(
        view.borrow().sign_ins.is_empty(),
        "never on an allowed origin"
    );
    let status = last_status(&w, "jira");
    assert!(!status.fill);
    assert_eq!(
        status.sign_in,
        Some(knobas_site::sign_in::SiteSignIn::Provider)
    );
    assert!(matches!(
        w.sites.press_fill("jira"),
        Err(SiteError::Invalid(_))
    ));
}

/// No log line holds the password, at every level, through a whole fill:
/// asked, handed over, typed, answered, judged.
#[tokio::test(flavor = "current_thread", start_paused = true)]
async fn no_log_line_holds_the_password() {
    use std::io::Write;
    #[derive(Clone, Default)]
    struct Lines(Arc<std::sync::Mutex<Vec<u8>>>);
    impl Write for Lines {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    ask_every_subscriber();
    let lines = Lines::default();
    let writer = lines.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_writer(move || writer.clone())
        .with_ansi(false)
        .finish();
    let _guard = tracing::subscriber::set_default(subscriber);
    let w = world();
    sign_ins(&w, true);
    open_live(&w, "jira", "https://jira.example/login.jsp").await;
    w.host.report(
        "jira",
        ViewEvent::Finished("https://jira.example/login.jsp".into()),
    );
    w.shell.drain();
    let view = w.host.view("jira");
    view.borrow_mut()
        .fill_answers
        .push_back("\"filled\"".into());
    hand_over(&w, "jira");
    w.host.report(
        "jira",
        ViewEvent::Finished("https://jira.example/login.jsp".into()),
    );
    w.shell.drain();
    w.shell.set_now(1000);
    w.sites.tick().await;
    w.shell.drain();
    // Refused fills log too.
    view.borrow_mut().url = Some("https://sso.example/".into());
    hand_over(&w, "jira");
    let text = String::from_utf8(lines.0.lock().unwrap().clone()).unwrap();
    assert!(text.contains("site sign-in"), "the fill was logged: {text}");
    assert!(
        !text.contains("s3cr3t-Pa55"),
        "a log line holds the password:\n{text}"
    );
}

// ---- a confined site (ux30): a password manager's loads nothing from other websites

fn vault_world() -> World {
    let w = world();
    let mut map = HashMap::new();
    let mut vault = rules("https://vault.example:8443");
    vault.confined = true;
    vault.allowed = vec![knobas_site::policy::Origin::parse("https://sso.example").unwrap()];
    map.insert("vault".to_owned(), vault);
    map.insert("jira".to_owned(), rules("https://jira.example"));
    w.sites.set_rules(map);
    w
}

fn confined_origins(w: &World, source: &str) -> Option<Vec<String>> {
    w.host
        .view(source)
        .borrow()
        .confine
        .as_ref()
        .map(|confine| confine.origins().map(ToString::to_string).collect())
}

#[tokio::test(flavor = "current_thread", start_paused = true)]
async fn a_confined_sources_view_is_made_with_its_own_and_allowed_origins_and_others_without() {
    let w = vault_world();
    w.sites.open("vault", None, INSETS, false).await.unwrap();
    w.sites.open("jira", None, INSETS, false).await.unwrap();
    assert_eq!(
        confined_origins(&w, "vault"),
        Some(vec![
            "https://vault.example:8443".to_owned(),
            "https://sso.example".to_owned()
        ])
    );
    assert_eq!(confined_origins(&w, "jira"), None);
}

#[tokio::test(flavor = "current_thread", start_paused = true)]
async fn a_changed_allow_list_reaches_the_live_confined_view_and_an_unchanged_one_sends_nothing() {
    let w = vault_world();
    open_live(&w, "vault", "https://vault.example:8443/").await;
    open_live(&w, "jira", "https://jira.example/").await;
    let mut map = HashMap::new();
    let mut vault = rules("https://vault.example:8443");
    vault.confined = true;
    vault.allowed = vec![knobas_site::policy::Origin::parse("https://sso.example").unwrap()];
    map.insert("vault".to_owned(), vault.clone());
    let mut jira = rules("https://jira.example");
    jira.allowed = vec![knobas_site::policy::Origin::parse("https://cdn.example").unwrap()];
    map.insert("jira".to_owned(), jira);
    w.sites.set_rules(map.clone());
    w.shell.drain();
    let calls = |source: &str| -> Vec<String> {
        w.host
            .view(source)
            .borrow()
            .calls
            .iter()
            .filter(|call| call.starts_with("confine"))
            .cloned()
            .collect()
    };
    assert!(calls("vault").is_empty(), "the same rules again");
    assert!(calls("jira").is_empty(), "an unconfined site's allow-list");
    vault.allowed.clear();
    map.insert("vault".to_owned(), vault);
    w.sites.set_rules(map);
    w.shell.drain();
    assert_eq!(calls("vault"), ["confine [https://vault.example:8443]"]);
    assert_eq!(
        confined_origins(&w, "vault"),
        Some(vec!["https://vault.example:8443".to_owned()])
    );
}

/// The `make` lines of the fake host, for `source`.
fn makes(w: &World, source: &str) -> Vec<String> {
    let prefix = format!("make {source} ");
    w.host
        .calls
        .borrow()
        .iter()
        .filter(|call| call.starts_with(&prefix))
        .cloned()
        .collect()
}

/// `vault`'s rules with `allowed`, beside an unconfined Jira whose
/// allow-list changes too.
fn vault_rules(allowed: &[&str]) -> HashMap<String, SiteRules> {
    let mut vault = rules("https://vault.example:8443");
    vault.confined = true;
    vault.allowed = allowed
        .iter()
        .map(|text| knobas_site::policy::Origin::parse(text).unwrap())
        .collect();
    let mut jira = rules("https://jira.example");
    jira.allowed = vec![knobas_site::policy::Origin::parse("https://cdn.example").unwrap()];
    HashMap::from([("vault".to_owned(), vault), ("jira".to_owned(), jira)])
}

#[tokio::test(flavor = "current_thread", start_paused = true)]
async fn where_a_view_takes_its_confinement_only_when_made_a_changed_allow_list_makes_it_again_where_it_was()
 {
    // Windows: WebView2 reads a confined site's proxy and WebRTC arguments
    // when its browser starts (Fable's WebRTC ruling, 2026-11-22).
    let w = vault_world();
    *w.host.remakes.borrow_mut() = true;
    open_live(
        &w,
        "vault",
        "https://vault.example:8443/WebClient/Main?itemId=5f0c",
    )
    .await;
    open_live(&w, "jira", "https://jira.example/").await;
    let old = w.host.view("vault");
    w.sites.set_rules(vault_rules(&[]));
    w.shell.drain();
    assert!(
        !old.borrow()
            .calls
            .iter()
            .any(|call| call.starts_with("confine")),
        "the old view is not told: {:?}",
        old.borrow().calls
    );
    assert_eq!(
        old.borrow().calls.last().map(String::as_str),
        Some("dropped")
    );
    assert_eq!(
        makes(&w, "vault"),
        [
            "make vault https://vault.example:8443/",
            "make vault https://vault.example:8443/WebClient/Main?itemId=5f0c"
        ]
    );
    assert_eq!(
        confined_origins(&w, "vault"),
        Some(vec!["https://vault.example:8443".to_owned()])
    );
    // An unconfined site's allow-list makes nothing again.
    assert_eq!(makes(&w, "jira").len(), 1);
    // The same rules again: nothing.
    w.sites.set_rules(vault_rules(&[]));
    w.shell.drain();
    assert_eq!(makes(&w, "vault").len(), 2);
}

#[tokio::test(flavor = "current_thread", start_paused = true)]
async fn a_view_that_cannot_be_made_again_loads_nothing_says_so_and_retry_makes_it() {
    let w = vault_world();
    *w.host.remakes.borrow_mut() = true;
    open_live(&w, "vault", "https://vault.example:8443/WebClient/Main").await;
    *w.host.fail.borrow_mut() = Some("the session folder is still in use".into());
    w.sites.set_rules(vault_rules(&[]));
    w.shell.drain();
    let status = w
        .sites
        .statuses()
        .into_iter()
        .find(|status| status.source == "vault")
        .expect("the site stays");
    assert_eq!(
        status.failure,
        Some(SiteFailure::Other(
            knobas_site::confine::NOT_CONFINED.to_owned()
        ))
    );
    *w.host.fail.borrow_mut() = None;
    w.sites.act("vault", SiteAct::Reload, false).await.unwrap();
    w.shell.drain();
    assert_eq!(
        makes(&w, "vault").last().map(String::as_str),
        Some("make vault https://vault.example:8443/WebClient/Main")
    );
    assert_eq!(
        confined_origins(&w, "vault"),
        Some(vec!["https://vault.example:8443".to_owned()])
    );
}

#[tokio::test(flavor = "current_thread", start_paused = true)]
async fn allowing_an_origin_on_a_confined_site_confines_it_anew_before_the_landing_loads_again() {
    let w = vault_world();
    w.sites.open("vault", None, INSETS, false).await.unwrap();
    w.sites.show("vault", INSETS, true, true);
    assert!(!w.host.navigate("vault", "https://idp.example/sso"));
    w.shell.drain();
    assert_eq!(
        w.sites.answer("vault", "https://idp.example", true),
        Ok(None)
    );
    w.shell.drain();
    let calls = w.host.view("vault").borrow().calls.clone();
    let confine = calls
        .iter()
        .position(|call| {
            call == "confine [https://vault.example:8443 https://sso.example https://idp.example]"
        })
        .expect("confined anew");
    let load = calls
        .iter()
        .position(|call| call == "load https://vault.example:8443/")
        .expect("the landing again");
    assert!(confine < load, "{calls:?}");
    // An unconfined site's answer confines nothing.
    let w = world();
    w.sites.open("jira", None, INSETS, false).await.unwrap();
    w.sites.show("jira", INSETS, true, true);
    assert!(!w.host.navigate("jira", "https://idp.example/sso"));
    w.shell.drain();
    assert_eq!(
        w.sites.answer("jira", "https://idp.example", true),
        Ok(None)
    );
    w.shell.drain();
    assert!(
        !w.host
            .view("jira")
            .borrow()
            .calls
            .iter()
            .any(|call| call.starts_with("confine"))
    );
}
