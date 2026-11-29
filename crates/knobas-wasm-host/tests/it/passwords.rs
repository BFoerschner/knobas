//! The passwords role crosses the boundary under its permission (#2668,
//! ADR-0056, ADR-0065 *The two permissions*): the fixture patched into a
//! vault claims the role, and its secret read is called through the
//! `Source` object: live, one request and never a second, with every log
//! line of the call dropped; its direct writes are sent once and never
//! queued; and its code keys travel through the sink beside the entries,
//! never in one (#2669). An adapter without the `passwords` permission
//! fills nothing of the role, and a component built against 1.7.0 or
//! earlier gets the trait's defaults.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use knobas_source::contract::{Fault, KeySink, battery};
use knobas_source::instance::SourceInstance;
use knobas_source::passwords::{SecretAnswer, SecretAsk, SecretRef, SecretText, Write};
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
    assert_eq!(claim.reads, ["read_secret", "entry_attachments"]);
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
    /// `422` with the body.
    Refuse(&'static str),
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
                    Answers::Refuse(body) => {
                        let reply = format!(
                            "HTTP/1.1 422 Unprocessable Entity\r\ncontent-length: {}\r\n\r\n{body}",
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
/// again: the read fails with no answer to carry, and the vault saw one
/// request on one connection. A built-in's client sends a read the server
/// hung up on once more (#2657); a secret read never is. The fixture reads
/// it with the SDK's client as sent once (#2688), as a built-in's secret read
/// sent with `no_retry` reads it: unconfirmed, which a page shows as the vault
/// not answering.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_reveal_the_vault_hung_up_on_is_never_sent_again() {
    let (address, received, connections) = stand_in(Answers::HangUp).await;
    let source = reaching(&address, "vault");
    let answer = source.read_secret(&password_of(GATE)).await;
    assert!(
        matches!(&answer, Err(SourceError::Unconfirmed { status: None, message }) if message.contains("HttpProtocolError")),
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
        ours.iter().any(|line| line.contains(
            "wrote 1 log lines while it read or wrote a protected value; they were dropped"
        )),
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
    assert!(sink.keys.is_empty(), "no code key reached the sink");
    assert!(
        matches!(
            source.passwords_write(set_password("Spring-Tide-9")).await,
            Err(SourceError::Protocol { status: None, .. })
        ),
        "a write is refused by name"
    );
    assert!(received.lock().unwrap().is_empty(), "nothing was sent");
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

/// The gate's code key, as the fixture hands it: spelt here, not read from
/// the fixture.
const GATE_KEY: &str = "JBSWY3DPEHPK3PXP";

fn set_password(password: &str) -> Write {
    Write::SetPassword {
        entity: GATE.to_owned(),
        password: SecretText::new(password),
        comment: None,
        listed_in: None,
    }
}

/// A sync hands the gate's code key to the sink beside its entry: the key
/// is in no item's title, search text or payload, and in no line the host
/// logged for the source.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_sync_hands_the_code_key_beside_its_entry_and_nowhere_else() {
    const ID: &str = "vault-keys-2669";
    let lines = crate::limits::logged();
    let source = vault(vec![Permission::Passwords])
        .build(instance(ID, "", json!({})))
        .expect("the vault builds");
    let mut sink = KeySink::default();
    source.sync(None, &mut sink).await.expect("the sync runs");
    let keys: Vec<(&str, &str, u8, u16)> = sink
        .keys
        .iter()
        .map(|(entity, key)| (entity.as_str(), key.secret.expose(), key.digits, key.period))
        .collect();
    assert_eq!(keys, [("vault-keys-2669:pw-gate", GATE_KEY, 6, 30)]);
    let needle = GATE_KEY.to_ascii_lowercase();
    for item in &sink.items {
        let text = format!("{}\n{}\n{}", item.title, item.body_text, item.payload);
        assert!(
            !text.to_ascii_lowercase().contains(&needle),
            "{}",
            item.entity
        );
    }
    assert!(
        lines
            .lock()
            .unwrap()
            .iter()
            .filter(|(source, _)| source == ID)
            .all(|(_, line)| !line.to_ascii_lowercase().contains(&needle)),
        "the key reached the log"
    );
}

/// A password saved on the gate reaches the vault once, as its body's
/// request, and answers the entry as a sync would emit it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_password_is_saved_with_one_request() {
    let (address, received, _) = stand_in(Answers::Value("")).await;
    let source = reaching(&address, "vault");
    let written = source
        .passwords_write(set_password("Spring-Tide-9"))
        .await
        .expect("the write lands");
    assert_eq!(
        written.item.map(|i| i.entity.to_string()).as_deref(),
        Some(GATE)
    );
    assert!(written.otp_key.is_none());
    assert_eq!(*received.lock().unwrap(), ["PUT /vault/pw-gate/password"]);
}

/// A vault that hangs up on the write is not sent it again: the write is
/// unconfirmed, and the vault saw one request on one connection.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_password_write_the_vault_hung_up_on_is_never_sent_again() {
    let (address, received, connections) = stand_in(Answers::HangUp).await;
    let source = reaching(&address, "vault");
    let answer = source.passwords_write(set_password("Spring-Tide-9")).await;
    assert!(
        matches!(answer, Err(SourceError::Unconfirmed { .. })),
        "{:?}",
        answer.map(|_| ())
    );
    assert_eq!(received.lock().unwrap().len(), 1, "one request");
    assert_eq!(connections.load(Ordering::SeqCst), 1, "on one connection");
}

/// A vault that refuses a password quoting it: the fixture fails the write
/// with the vault's words, and the host takes the password out of them
/// before the error reaches the app, which logs and shows it (ADR-0056).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_refusal_that_quotes_the_new_password_is_redacted() {
    let (address, received, _) =
        stand_in(Answers::Refuse("the password Spring-Tide-9 is too short")).await;
    let source = reaching(&address, "vault");
    let answer = source.passwords_write(set_password("Spring-Tide-9")).await;
    let Err(SourceError::Protocol {
        status: Some(422),
        message,
    }) = answer
    else {
        panic!("refused with the vault's status: {:?}", answer.map(|_| ()));
    };
    assert_eq!(message, "the password [redacted] is too short");
    assert_eq!(received.lock().unwrap().len(), 1, "one request");
}

/// An edit that sets a code key answers it, and the entry it answers says
/// it has one.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_edit_answers_the_code_key_it_set() {
    let source = granted();
    let written = source
        .passwords_write(Write::EditEntry {
            entity: "vault:pw-radio".to_owned(),
            title: Some("VHF radio console, bridge".to_owned()),
            username: None,
            address: None,
            notes: None,
            expires: None,
            folder: None,
            otp_key: Some(SecretText::new("ORSXG5BRGIZTI")),
            comment: None,
            listed_in: None,
        })
        .await
        .expect("the edit lands");
    let key = written.otp_key.expect("the key it set");
    assert_eq!(key.secret.expose(), "ORSXG5BRGIZTI");
    let item = written.item.expect("the entry");
    assert_eq!(item.title, "VHF radio console, bridge");
    assert!(item.payload["otp"].is_object(), "{}", item.payload);
    assert!(!item.payload.to_string().contains("ORSXG5BRGIZTI"));
}

/// A write the descriptor does not list is refused by name, and nothing
/// reaches the vault: the host does not call the component, which would
/// send it (`"performs_undeclared"`).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_undeclared_write_is_refused_with_nothing_sent() {
    let (address, received, _) = stand_in(Answers::Value("")).await;
    let source = vault(vec![Permission::Passwords])
        .with_hosts(vec![
            knobas_wasm_host::allow::HostPattern::parse(&address).unwrap(),
        ])
        .build(instance(
            "vault",
            &format!("http://{address}"),
            json!({ "performs_undeclared": true }),
        ))
        .expect("the vault builds");
    let answer = source
        .passwords_write(Write::RequestAccess {
            entity: GATE.to_owned(),
            comment: "night shift".to_owned(),
        })
        .await;
    assert!(
        matches!(answer, Err(SourceError::Protocol { status: None, .. })),
        "{:?}",
        answer.map(|_| ())
    );
    assert!(received.lock().unwrap().is_empty());
}

/// A component built against any frozen world exports no password write
/// and imports no code-key sink: it refuses every write by name and hands
/// no key.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn older_components_refuse_every_password_write_and_hand_no_key() {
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
                source.passwords_write(set_password("x")).await,
                Err(SourceError::Protocol { status: None, .. })
            ),
            "{}",
            path.display()
        );
        let mut sink = KeySink::default();
        source.sync(None, &mut sink).await.expect("it syncs");
        assert!(sink.keys.is_empty(), "{}", path.display());
    }
}

/// A secret read leaves no follow-up (#2666): the note the fixture leaves
/// while it reads is dropped, saying why, and the follow-up's request never
/// goes out. A follow-up's log lines would not be dropped, and its note
/// could carry the value.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_reveal_leaves_no_follow_up() {
    const ID: &str = "vault-notes-2669";
    let lines = crate::limits::logged();
    let (address, received, _) = stand_in(Answers::Value("Tide-Gauge-7")).await;
    let source = vault(vec![Permission::Passwords])
        .with_hosts(vec![
            knobas_wasm_host::allow::HostPattern::parse(&address).unwrap(),
        ])
        .build(instance(
            ID,
            &format!("http://{address}"),
            json!({ "behind": true, "notes": ["get:followed"] }),
        ))
        .expect("the vault builds");
    let answer = source
        .read_secret(&password_of("vault-notes-2669:pw-gate"))
        .await;
    assert!(matches!(answer, Ok(SecretAnswer::Value(_))));
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert_eq!(*received.lock().unwrap(), ["GET /vault/pw-gate/password"]);
    assert!(
        lines
            .lock()
            .unwrap()
            .iter()
            .any(|(source, line)| source == ID
                && line
                    .contains("a call that reads or writes a protected value leaves no follow-up")),
        "the drop is said"
    );
}

// -- an entry's attachment (#2673) ---------------------------------------------

/// The gate's entry lists one attachment, the berth manual, by an id the
/// vault resolves itself.
const MANUAL: &str = "gate-manual";
const BERTH_PDF: &[u8] = include_bytes!("../../../knobas-wasm-fixture/assets/berth-manual.pdf");

/// A download sink that keeps what it is given.
#[derive(Default)]
struct Kept {
    name: Option<String>,
    bytes: Vec<u8>,
}

#[async_trait::async_trait]
impl knobas_source::run::DownloadSink for Kept {
    async fn start(&mut self, file_name: &str) -> Result<(), SourceError> {
        self.name = Some(file_name.to_owned());
        Ok(())
    }
    async fn write(&mut self, bytes: &[u8]) -> Result<(), SourceError> {
        self.bytes.extend_from_slice(bytes);
        Ok(())
    }
}

/// The vault offers attachments, its claim reads them, and the gate's
/// entry lists the manual, which previews and saves through the source.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_entry_s_attachment_previews_and_saves() {
    let source = granted();
    let descriptor = source.descriptor();
    assert!(descriptor.passwords.as_ref().is_some_and(|o| o.attachments));
    knobas_source::role::check(&descriptor).expect("the offer and the claim's read agree");
    let mut sink = KeySink::default();
    source.sync(None, &mut sink).await.expect("the sync runs");
    let gate = sink
        .items
        .iter()
        .find(|i| i.entity.to_string() == GATE)
        .expect("the gate syncs");
    assert_eq!(
        gate.payload["attachments"],
        json!({ "state": "listed", "files": [{ "id": MANUAL, "name": "berth-manual.pdf", "size": BERTH_PDF.len() }] })
    );
    assert_eq!(
        source
            .attachment_bytes(GATE, MANUAL, knobas_source::view::ATTACHMENT_CAP)
            .await
            .expect("the read crosses"),
        Some(knobas_source::view::FileBytes::Read(BERTH_PDF.to_vec()))
    );
    let mut kept = Kept::default();
    assert!(
        source
            .download_attachment(GATE, MANUAL, "berth-manual.pdf", &mut kept)
            .await
            .expect("the download crosses")
    );
    assert_eq!(kept.name.as_deref(), Some("berth-manual.pdf"));
    assert_eq!(kept.bytes, BERTH_PDF);
}

/// An entry's attachment is a protected value (ADR-0056): the vault logs
/// what it read, and while the preview or the save runs the host drops the
/// line and says only how many it dropped.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_log_lines_of_an_attachment_read_are_dropped() {
    const ID: &str = "vault-quiet-2673";
    let lines = crate::limits::logged();
    let source = vault(vec![Permission::Passwords])
        .build(instance(ID, "", json!({})))
        .expect("the vault builds");
    let entity = format!("{ID}:pw-gate");
    source
        .attachment_bytes(&entity, MANUAL, knobas_source::view::ATTACHMENT_CAP)
        .await
        .expect("the read crosses");
    source
        .download_attachment(&entity, MANUAL, "berth-manual.pdf", &mut Kept::default())
        .await
        .expect("the download crosses");
    let ours: Vec<String> = lines
        .lock()
        .unwrap()
        .iter()
        .filter(|(source, _)| source == ID)
        .map(|(_, message)| message.clone())
        .collect();
    assert!(
        ours.iter().all(|line| !line.contains("read attachment")),
        "the vault's line reached the log: {ours:?}"
    );
    assert_eq!(
        ours.iter()
            .filter(|line| line.contains(
                "wrote 1 log lines while it read or wrote a protected value; they were dropped"
            ))
            .count(),
        2,
        "{ours:?}"
    );
}

/// A vault that hangs up on an attachment read or save is not asked again:
/// one request on one connection each, read as the vault not answering, as
/// for a reveal.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_attachment_read_the_vault_hung_up_on_is_never_sent_again() {
    let (address, received, connections) = stand_in(Answers::HangUp).await;
    let source = reaching(&address, "vault");
    let read = source
        .attachment_bytes(GATE, MANUAL, knobas_source::view::ATTACHMENT_CAP)
        .await;
    assert!(
        matches!(&read, Err(SourceError::Unconfirmed { status: None, message }) if message.contains("HttpProtocolError")),
        "{read:?}"
    );
    assert_eq!(received.lock().unwrap().len(), 1, "one request");
    assert_eq!(connections.load(Ordering::SeqCst), 1, "on one connection");
    let saved = source
        .download_attachment(GATE, MANUAL, "berth-manual.pdf", &mut Kept::default())
        .await;
    assert!(
        matches!(saved, Err(SourceError::Unconfirmed { status: None, .. })),
        "{saved:?}"
    );
    assert_eq!(
        *received.lock().unwrap(),
        [
            format!("GET /vault/pw-gate/attachments/{MANUAL}"),
            format!("GET /vault/pw-gate/attachments/{MANUAL}")
        ],
        "one request each"
    );
    assert_eq!(connections.load(Ordering::SeqCst), 2);
}
