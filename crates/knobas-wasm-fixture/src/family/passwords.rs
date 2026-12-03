//! Passwords, a family of `knobas:adapter@1.8.0` (spec #2638): the passwords role: the secret read and the passwords write.
//!
//! What the fixture does for this family. Its `Adapter` methods in
//! `lib.rs` call into here in one line, under a `cfg` for the current
//! world. The descriptor keys it declares go in [`describe`], in every
//! build, so the host's tests see an older build's dropped.
//!
//! **The vault** (#2668): the 1.8.0 build fills the passwords role when
//! [`VAULT`] reads `yes`. It reads `no!` as built, and a test flips it in
//! the component's bytes (`knobas_wasm_host::patched_fixture(VAULT, ...)`):
//! a component that claims the role installs only from a manifest that asks
//! for the `passwords` permission, and every other test's manifest asks
//! none. A vault serves two folders and two entries ([`HARBOUR`],
//! [`OFFICE`], [`ENTRIES`]) after the rest of the corpus, reads a secret
//! live, hands the gate's code key [`GATE_KEY`] through the sink beside its
//! entry (#2669), and performs two direct writes, `edit_entry` and
//! `set_password`.

use knobas_adapter_sdk::spi::passwords::{
    self, AttachmentMeta, Attachments, EntryHead, EntryRecord, FolderRecord, Offers, OtpAlgorithm,
    OtpFormat, OtpInfo, OtpKey, PathStep, SecretAnswer, SecretAsk, SecretRef, SecretText, Write,
    WriteKind, Written,
};
use knobas_adapter_sdk::spi::role::RoleClaim;
use knobas_adapter_sdk::{SourceDescriptor, SourceError, SyncItem};

use crate::{Fixture, fetch};

/// Whether this component is a vault: a test patches it to
/// `passwords-role:yes`. Written whole, so the patch finds it once.
pub const VAULT: &str = "passwords-role:no!";

/// Whether this build is a vault ([`VAULT`]). The value is read through
/// `black_box`, so the compiler keeps the literal in the component, where
/// the patch finds it. Only the 1.8.0 build can be one.
pub(crate) fn is_vault() -> bool {
    cfg!(not(any(
        feature = "v1_0",
        feature = "v1_3",
        feature = "v1_5",
        feature = "v1_6",
        feature = "v1_7"
    ))) && core::hint::black_box(VAULT).ends_with("yes")
}

/// The vault's two folders, `(key, name)`: [`OFFICE`] sits in [`HARBOUR`],
/// so a folder has a path to declare, as every vault's tree does.
pub const HARBOUR: (&str, &str) = ("pw-harbour", "Harbour");
pub const OFFICE: (&str, &str) = ("pw-office", "Harbour office");

/// `(key, title, username, address)` per entry, both in [`OFFICE`].
pub const ENTRIES: [(&str, &str, &str, &str); 2] = [
    (
        "pw-gate",
        "Harbour office gate",
        "harbourmaster",
        "https://gate.harbour.example",
    ),
    (
        "pw-radio",
        "VHF radio console",
        "deckhand",
        "https://radio.harbour.example",
    ),
];

/// The gate's entry's one attachment, `(id, name, bytes)` (#2673): the
/// berth manual, listed by an id the vault resolves itself.
const MANUAL: (&str, &str, &[u8]) = (
    "gate-manual",
    "berth-manual.pdf",
    include_bytes!("../../assets/berth-manual.pdf"),
);

/// The attachment `id` of the vault's entry `key`, its name and bytes;
/// `None` in a build that is no vault, or for one the entry does not list.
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
pub(crate) fn attachment(key: &str, id: &str) -> Option<(&'static str, &'static [u8])> {
    (is_vault() && key == ENTRIES[0].0 && id == MANUAL.0).then_some((MANUAL.1, MANUAL.2))
}

/// The code key of the gate's entry (the first of [`ENTRIES`]): RFC 4648's
/// Base32 of `Hello!\xDE\xAD\xBE\xEF`, which no title, body or payload spells.
pub const GATE_KEY: &str = "JBSWY3DPEHPK3PXP";

/// The one place the vault keeps a code's key, its own word for it (#2670):
/// no format id of Pleasant's, so a page that shows it reads the declaration.
pub const OTP_FORMAT: &str = "harbour_totp";

/// How every code of the vault is made: six digits each 30 s, SHA-1.
fn otp_info() -> OtpInfo {
    OtpInfo {
        format: OTP_FORMAT.to_owned(),
        digits: 6,
        period: 30,
        algorithm: OtpAlgorithm::Sha1,
    }
}

fn otp_key(secret: SecretText) -> OtpKey {
    OtpKey {
        secret,
        digits: 6,
        period: 30,
        algorithm: OtpAlgorithm::Sha1,
    }
}

/// The vault's descriptor keys, for [`describe`] to add.
fn offers() -> Offers {
    Offers {
        one_time_codes: true,
        expiry: false,
        usage_comments: false,
        audit_log: true,
        history: None,
        // Read and saved through the byte reads (#2673).
        attachments: true,
        access_requests: false,
        marks_protected_fields: false,
        writes: vec![WriteKind::EditEntry, WriteKind::SetPassword],
        otp_formats: vec![OtpFormat {
            id: OTP_FORMAT.to_owned(),
            keeper: "The vault's own".to_owned(),
            field: "totp".to_owned(),
            form: "The key in Base32, beside the entry".to_owned(),
        }],
    }
}

/// The folders and the entries, as a sync emits them, for source `source`.
pub(crate) fn items(source: &str) -> Vec<SyncItem> {
    let step = |(key, name): (&str, &str)| PathStep {
        id: format!("{source}:{key}"),
        name: name.to_owned(),
    };
    let folder = |(key, name): (&str, &str), path: Vec<PathStep>| {
        passwords::folder_item(
            source,
            key,
            &FolderRecord {
                name: name.to_owned(),
                parent: path.last().map(|p| p.id.clone()),
                path,
                comment: Default::default(),
                can_add: true,
            },
        )
    };
    let mut items = vec![
        folder(HARBOUR, Vec::new()),
        folder(OFFICE, vec![step(HARBOUR)]),
    ];
    for (key, ..) in ENTRIES {
        items.extend(entry(source, key, None, key == ENTRIES[0].0));
    }
    items
}

/// The entry `key` of [`ENTRIES`] as a sync emits it, under `title` where
/// given, saying it has a code key where `coded`. `None` for no such entry.
fn entry(source: &str, key: &str, title: Option<&str>, coded: bool) -> Option<SyncItem> {
    let (key, listed, username, address) = ENTRIES.into_iter().find(|(k, ..)| *k == key)?;
    let step = |(key, name): (&str, &str)| PathStep {
        id: format!("{source}:{key}"),
        name: name.to_owned(),
    };
    let record = EntryRecord {
        username: Some(username.to_owned()),
        address: Some(address.to_owned()),
        folder: Some(step(OFFICE).id),
        path: vec![step(HARBOUR), step(OFFICE)],
        otp: coded.then(otp_info),
        attachments: if key == ENTRIES[0].0 {
            Attachments::Listed(vec![AttachmentMeta {
                id: MANUAL.0.to_owned(),
                name: MANUAL.1.to_owned(),
                size: Some(MANUAL.2.len() as u64),
            }])
        } else {
            Attachments::None
        },
        can_read: true,
        can_modify: true,
        ..EntryRecord::default()
    };
    Some(passwords::entry_item(
        EntryHead {
            source: source.to_owned(),
            key: key.to_owned(),
            title: title.unwrap_or(listed).to_owned(),
            updated_at: None,
        },
        &record,
    ))
}

/// The code key a sync hands beside `item` (#2669): the gate's, and no
/// other entry's.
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
pub(crate) fn key_beside(fixture: &Fixture, item: &SyncItem) -> Option<OtpKey> {
    (is_vault() && fixture.key(&item.entity.to_string()) == Some(ENTRIES[0].0))
        .then(|| otp_key(SecretText::new(GATE_KEY)))
}

/// One direct write (#2669): `set_password` as `PUT <base>/vault/<key>/password`
/// with the password as its body, `edit_entry` as `PUT <base>/vault/<key>`
/// with the changed title and whether a code key was set, each sent once and
/// without a base URL not sent at all. A `2xx` answers the entry as a sync
/// would emit it, and the code key the edit set; any other status is
/// refused with it; no answer is [`SourceError::Unconfirmed`]. Every other
/// write, and every write of a fixture that is no vault, is refused by name,
/// unless `"performs_undeclared"` has it sent to `<base>/vault/undeclared/`.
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
pub(crate) fn passwords_write(fixture: &Fixture, write: Write) -> Result<Written, SourceError> {
    let undeclared = passwords::undeclared(&fixture.id, write.kind());
    if !is_vault() {
        return Err(undeclared);
    }
    let send = |path: &str, body: &[u8]| -> Result<(), SourceError> {
        if fixture.base_url.is_empty() {
            return Ok(());
        }
        let url = format!("{}/vault/{path}", fixture.base_url);
        let hop = fetch::send(knobas_adapter_sdk::http::Method::Put, &url, body)?;
        match hop.status {
            200..=299 => Ok(()),
            status => Err(SourceError::Protocol {
                status: Some(status),
                message: hop.body,
            }),
        }
    };
    let no_entry =
        |entity: &str| SourceError::protocol(format!("{entity} is no entry of the vault"));
    match write {
        Write::SetPassword {
            entity, password, ..
        } => {
            let key = fixture.key(&entity).ok_or_else(|| no_entry(&entity))?;
            let item = entry(&fixture.id, key, None, key == ENTRIES[0].0)
                .ok_or_else(|| no_entry(&entity))?;
            send(&format!("{key}/password"), password.expose().as_bytes())?;
            Ok(Written {
                item: Some(item),
                otp_key: None,
            })
        }
        Write::EditEntry {
            entity,
            title,
            otp_key: key,
            ..
        } => {
            let at = fixture.key(&entity).ok_or_else(|| no_entry(&entity))?;
            let coded = key.is_some() || at == ENTRIES[0].0;
            let item =
                entry(&fixture.id, at, title.as_deref(), coded).ok_or_else(|| no_entry(&entity))?;
            let body = serde_json::json!({ "title": title, "otp": key.is_some() });
            send(at, body.to_string().as_bytes())?;
            Ok(Written {
                item: Some(item),
                otp_key: key.map(otp_key),
            })
        }
        // A guest that performs a write it does not declare (#1950's
        // `"performs_undeclared"`): the host's own refusal is witnessed.
        other if fixture.performs_undeclared => {
            send(&format!("undeclared/{:?}", other.kind()), b"")?;
            Ok(Written::default())
        }
        _ => Err(undeclared),
    }
}

/// The part of the vault's address a secret `which` is read at.
fn path_of(which: &SecretRef) -> String {
    match which {
        SecretRef::Password => "password".to_owned(),
        SecretRef::Field { name } => format!("field/{name}"),
        SecretRef::Earlier { id } => format!("earlier/{id}"),
    }
}

/// One secret of an entry (#2668). Not a vault, or not one of
/// [`ENTRIES`]: *not offered*, without a request. Without a base URL the
/// value is made from the ask, `<key>/<which>-fixture-secret`, with no
/// request. With one it is one `GET <base>/vault/<key>/<which>`, sent once:
/// `200` answers its body, `403` refuses with it, `400` with `Comment
/// required.` asks for a comment in the folder, `404` is *not offered*, and
/// no answer is [`SourceError::Unreachable`].
///
/// It logs what it read, as a careless adapter would: the host drops the
/// line.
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
pub(crate) fn read_secret(fixture: &Fixture, ask: &SecretAsk) -> Result<SecretAnswer, SourceError> {
    let Some(key) = fixture.key(&ask.entity).filter(|_| is_vault()) else {
        return Ok(SecretAnswer::NotOffered);
    };
    if !ENTRIES.iter().any(|(entry, ..)| *entry == key) {
        return Ok(SecretAnswer::NotOffered);
    }
    let which = path_of(&ask.which);
    let answer = if fixture.base_url.is_empty() {
        SecretAnswer::Value(passwords::SecretText::new(format!(
            "{key}/{which}-fixture-secret"
        )))
    } else {
        let url = format!("{}/vault/{key}/{which}", fixture.base_url);
        // Sent once by the host, and read so (#2688): a vault that hung up
        // did not answer, as a built-in's secret read sent with `no_retry`.
        let client = knobas_adapter_sdk::http::Client::new("");
        let hop = client.exchange(client.get(&url).sent_once())?;
        let body = hop.text();
        match hop.status {
            200 => SecretAnswer::Value(passwords::SecretText::new(body)),
            403 => SecretAnswer::Refused {
                reason: body.trim().to_owned(),
            },
            400 if body.contains("Comment required.") => SecretAnswer::CommentRequired {
                scope: vec![HARBOUR.1.to_owned(), OFFICE.1.to_owned()],
            },
            404 => SecretAnswer::NotOffered,
            status => {
                return Err(SourceError::protocol(format!(
                    "the vault answered {status} to a secret read"
                )));
            }
        }
    };
    if let SecretAnswer::Value(value) = &answer {
        knobas_adapter_sdk::log::log(
            knobas_adapter_sdk::log::Level::Warn,
            &format!("read {key}/{which}: {}", value.expose()),
        );
    }
    // And leaves the notes of `"behind"` (#2666), as a careless adapter
    // would: the host makes no follow-up of a secret read.
    #[cfg(not(any(
        feature = "v1_0",
        feature = "v1_3",
        feature = "v1_5",
        feature = "v1_6",
        feature = "v1_7"
    )))]
    for note in fixture.behind.iter().flatten() {
        knobas_adapter_sdk::follow_up::leave(note);
    }
    Ok(answer)
}

/// This family's keys in the fixture's descriptor: in a vault, the two
/// kinds, their declared paths, the role's claim with its one read, and
/// what it offers.
pub(crate) fn describe(descriptor: &mut SourceDescriptor) {
    if !is_vault() {
        return;
    }
    descriptor.entity_kinds.extend(passwords::kind_infos(true));
    descriptor.payload_paths.extend(passwords::payload_paths());
    descriptor.roles.push(RoleClaim {
        role: passwords::PASSWORDS.into(),
        reads: vec![
            passwords::READ_SECRET.into(),
            passwords::ENTRY_ATTACHMENTS.into(),
        ],
        page: None,
    });
    descriptor.passwords = Some(offers());
}
