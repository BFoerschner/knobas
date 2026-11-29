//! The passwords role crosses the boundary under its permission (#2668,
//! ADR-0056, ADR-0065 *The two permissions*): the fixture patched into a
//! vault claims the role, and its secret read is called through the
//! `Source` object: live, one request and never a second, with every log
//! line of the call dropped. An adapter without the `passwords` permission
//! fills nothing of the role, and a component built against 1.7.0 or
//! earlier gets the trait's default.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use knobas_source::contract::{Fault, KeySink, battery};
use knobas_source::instance::SourceInstance;
use knobas_source::passwords::{SecretAnswer, SecretAsk, SecretRef};
use knobas_source::role::data::DataCheck;
use knobas_source::{Source, SourceError};
use knobas_wasm_host::permission::Permission;
use knobas_wasm_host::{WasmAdapter, patched_fixture};
use serde_json::json;

/// The literal the fixture reads to be a vault, as built and as patched.
const VAULT: &str = "passwords-role:no!";
const VAULT_ON: &str = "passwords-role:yes";

const GATE: &str = "vault:pw-gate";

/// The fixture patched into a vault, holding `permissions`.
fn vault(permissions: Vec<Permission>) -> WasmAdapter {
    WasmAdapter::from_bytes(&patched_fixture(VAULT, VAULT_ON))
        .expect("the vault loads")
        .with_permissions(permissions)
}

fn instance(id: &str, base_url: &str, config: serde_json::Value) -> SourceInstance {
    SourceInstance {
        id: id.to_owned(),
        kind: "wasm-fixture".to_owned(),
        display_name: "Harbour vault".to_owned(),
        base_url: base_url.to_owned(),
        auth: None,
        secret: None,
        account: None,
        config,
    }
}

fn password_of(entity: &str) -> SecretAsk {
    SecretAsk {
        entity: entity.to_owned(),
        which: SecretRef::Password,
        comment: None,
        folder: None,
    }
}

fn granted() -> Box<dyn Source> {
    vault(vec![Permission::Passwords])
        .build(instance("vault", "", json!({})))
        .expect("the vault builds")
}

#[test]
fn the_vault_claims_the_passwords_role_and_passes_install_s_role_check() {
    let descriptor = granted().descriptor();
    let claim = descriptor
        .roles
        .iter()
        .find(|c| c.role == knobas_source::role::PASSWORDS)
        .expect("the vault claims the role");
    assert_eq!(claim.reads, ["read_secret"]);
    assert!(descriptor.passwords.is_some(), "it says what it offers");
    knobas_source::role::check(&descriptor).expect("install's role check passes");
}

#[tokio::test]
async fn the_vault_s_first_sync_passes_the_role_s_data_check() {
    let source = granted();
    let mut sink = KeySink::default();
    source.sync(None, &mut sink).await.expect("the sync runs");
    let kinds: Vec<&str> = sink
        .items
        .iter()
        .filter(|i| knobas_source::passwords::is_password_kind(&i.kind))
        .map(|i| i.kind.as_str())
        .collect();
    assert_eq!(
        kinds,
        [
            "password_folder",
            "password_folder",
            "password_entry",
            "password_entry"
        ]
    );
    let mut check = DataCheck::new(&source.descriptor());
    for item in &sink.items {
        check.observe(&item.kind, &item.payload);
    }
    let verdict = check
        .finish()
        .into_iter()
        .find(|v| v.role == knobas_source::role::PASSWORDS)
        .expect("the passwords role is judged");
    assert_eq!(verdict.miss, None);
    assert!(verdict.complete, "every kind was seen: {:?}", verdict.seen);
}

/// The read crosses: an entry's password is the value the vault made, and
/// a folder, which is no entry, is not offered.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_secret_crosses_through_the_source_object() {
    let source = granted();
    let Ok(SecretAnswer::Value(value)) = source.read_secret(&password_of(GATE)).await else {
        panic!("the gate's password is answered");
    };
    assert_eq!(value.expose(), "pw-gate/password-fixture-secret");
    let field = SecretAsk {
        which: SecretRef::Field { name: "PIN".into() },
        ..password_of("vault:pw-radio")
    };
    assert!(matches!(
        source.read_secret(&field).await,
        Ok(SecretAnswer::Value(v)) if v.expose() == "pw-radio/field/PIN-fixture-secret"
    ));
    assert!(matches!(
        source.read_secret(&password_of("vault:pw-office")).await,
        Ok(SecretAnswer::NotOffered)
    ));
}

#[tokio::test]
async fn the_battery_s_passwords_clause_runs_over_the_vault() {
    let adapter = vault(vec![Permission::Passwords]);
    battery(|fault| {
        let fault = match fault {
            Fault::None => "none",
            Fault::Unauthorized => "unauthorized",
            Fault::Unreachable => "unreachable",
        };
        adapter
            .build(instance("vault", "", json!({ "fault": fault })))
            .expect("the vault builds")
    })
    .await;
}

/// How a stand-in vault answers each connection.
#[derive(Clone, Copy)]
enum Answers {
    /// `200` with the body.
    Value(&'static str),
    /// Reads the request, then closes the connection without a word.
    HangUp,
}

/// A stand-in vault: the requests it was sent (method and path), counted
/// per connection too.
async fn stand_in(answers: Answers) -> (String, Arc<Mutex<Vec<String>>>, Arc<AtomicUsize>) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let received: Arc<Mutex<Vec<String>>> = Arc::default();
    let connections = Arc::new(AtomicUsize::new(0));
    let (log, count) = (Arc::clone(&received), Arc::clone(&connections));
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            count.fetch_add(1, Ordering::SeqCst);
            let log = Arc::clone(&log);
            tokio::spawn(async move {
                let mut buf = Vec::new();
                let mut chunk = [0u8; 1024];
                while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
                    match socket.read(&mut chunk).await {
                        Ok(0) | Err(_) => return,
                        Ok(n) => buf.extend_from_slice(&chunk[..n]),
                    }
                }
                let head = String::from_utf8_lossy(&buf).into_owned();
                let line: Vec<&str> = head.split_whitespace().take(2).collect();
                log.lock().unwrap().push(line.join(" "));
                match answers {
                    Answers::Value(body) => {
                        let reply = format!(
                            "HTTP/1.1 200 OK\r\ncontent-length: {}\r\n\r\n{body}",
                            body.len()
                        );
                        let _ = socket.write_all(reply.as_bytes()).await;
                    }
                    Answers::HangUp => {}
                }
                let _ = socket.shutdown().await;
            });
        }
    });
    (address, received, connections)
}

fn reaching(address: &str, id: &str) -> Box<dyn Source> {
    vault(vec![Permission::Passwords])
        .with_hosts(vec![
            knobas_wasm_host::allow::HostPattern::parse(address).unwrap(),
        ])
        .build(instance(id, &format!("http://{address}"), json!({})))
        .expect("the vault builds")
}

/// One live request answers the value, and it is the call's only one.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_reveal_is_one_live_request() {
    let (address, received, _) = stand_in(Answers::Value("Tide-Gauge-7")).await;
    let source = reaching(&address, "vault");
    let Ok(SecretAnswer::Value(value)) = source.read_secret(&password_of(GATE)).await else {
        panic!("the stand-in's password is answered");
    };
    assert_eq!(value.expose(), "Tide-Gauge-7");
    assert_eq!(
        *received.lock().unwrap(),
        ["GET /vault/pw-gate/password"],
        "one request"
    );
}

/// A vault that hangs up on the read before it answers is not asked
/// again: the read fails as unreachable, and the vault saw one request on
/// one connection. A built-in's client sends a read the server hung up on
/// once more (#2657); a secret read never is.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_reveal_the_vault_hung_up_on_is_never_sent_again() {
    let (address, received, connections) = stand_in(Answers::HangUp).await;
    let source = reaching(&address, "vault");
    let answer = source.read_secret(&password_of(GATE)).await;
    assert!(
        matches!(answer, Err(SourceError::Unreachable(_))),
        "{answer:?}"
    );
    assert_eq!(received.lock().unwrap().len(), 1, "one request");
    assert_eq!(connections.load(Ordering::SeqCst), 1, "on one connection");
}

/// The fixture logs what it read; while the read runs the host drops the
/// line and writes only how many it dropped. The same source's other calls
/// still log.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_log_lines_of_a_reveal_are_dropped() {
    const ID: &str = "vault-quiet-2668";
    let lines = crate::limits::logged();
    let source = vault(vec![Permission::Passwords])
        .build(instance(ID, "", json!({ "log_flood": 1 })))
        .expect("the vault builds");
    let Ok(SecretAnswer::Value(value)) = source
        .read_secret(&password_of("vault-quiet-2668:pw-gate"))
        .await
    else {
        panic!("the password is answered");
    };
    let secret = value.expose().to_owned();
    source.test_connection().await.expect("it connects");
    let ours: Vec<String> = lines
        .lock()
        .unwrap()
        .iter()
        .filter(|(source, _)| source == ID)
        .map(|(_, message)| message.clone())
        .collect();
    assert!(
        ours.iter().all(|line| !line.contains(&secret)),
        "the value reached the log: {ours:?}"
    );
    assert!(
        ours.iter().any(|line| line
            .contains("wrote 1 log lines while it read a protected value; they were dropped")),
        "{ours:?}"
    );
    assert!(
        ours.iter().any(|line| line.len() > 1000),
        "a call that reads no secret still logs: {ours:?}"
    );
}

/// The host enforces a denial: the vault without the permission claims no
/// role, offers nothing, syncs no entry and answers no secret, with no
/// call into the component.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn without_the_permission_the_vault_fills_nothing_of_the_role() {
    let (address, received, _) = stand_in(Answers::Value("Tide-Gauge-7")).await;
    let source = vault(Vec::new())
        .with_hosts(vec![
            knobas_wasm_host::allow::HostPattern::parse(&address).unwrap(),
        ])
        .build(instance("vault", &format!("http://{address}"), json!({})))
        .expect("the vault builds");
    let descriptor = source.descriptor();
    assert!(
        descriptor
            .roles
            .iter()
            .all(|c| c.role != knobas_source::role::PASSWORDS),
        "{:?}",
        descriptor.roles
    );
    assert_eq!(descriptor.passwords, None);
    knobas_source::role::check(&descriptor).expect("what is left is consistent");
    assert!(matches!(
        source.read_secret(&password_of(GATE)).await,
        Ok(SecretAnswer::NotOffered)
    ));
    assert!(received.lock().unwrap().is_empty(), "nothing was sent");
    let mut sink = KeySink::default();
    source.sync(None, &mut sink).await.expect("the sync runs");
    assert!(
        sink.items
            .iter()
            .all(|i| !knobas_source::passwords::is_password_kind(&i.kind)),
        "no entry or folder reached the sink"
    );
}

/// The fixture as built is no vault: no claim, and no secret.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_fixture_as_built_is_no_vault() {
    let source = knobas_wasm_host::load_fixture()
        .with_permissions(vec![Permission::Passwords])
        .build(instance("vault", "", json!({})))
        .unwrap();
    assert!(source.descriptor().passwords.is_none());
    assert!(matches!(
        source.read_secret(&password_of(GATE)).await,
        Ok(SecretAnswer::NotOffered)
    ));
}

/// A component built against any frozen world exports no secret read: it
/// loads and answers *not offered*, the trait's default.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn older_components_load_and_answer_not_offered() {
    for path in [
        knobas_wasm_host::fixture_component_v1_0(),
        knobas_wasm_host::fixture_component_v1_3(),
        knobas_wasm_host::fixture_component_v1_5(),
        knobas_wasm_host::fixture_component_v1_6(),
        knobas_wasm_host::fixture_component_v1_7(),
    ] {
        let old = WasmAdapter::load(&path)
            .expect("an older 1.x loads")
            .with_permissions(vec![Permission::Passwords]);
        let source = old
            .build(instance("vault", "", json!({})))
            .expect("it builds");
        assert!(
            matches!(
                source.read_secret(&password_of(GATE)).await,
                Ok(SecretAnswer::NotOffered)
            ),
            "{}",
            path.display()
        );
    }
}
