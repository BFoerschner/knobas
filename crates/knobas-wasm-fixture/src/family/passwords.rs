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
//! [`OFFICE`], [`ENTRIES`]) after the rest of the corpus, and reads a secret live.

use knobas_adapter_sdk::spi::passwords::{
    self, EntryHead, EntryRecord, FolderRecord, Offers, PathStep, SecretAnswer, SecretAsk,
    SecretRef,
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

/// The vault's descriptor keys, for [`describe`] to add.
fn offers() -> Offers {
    Offers {
        one_time_codes: false,
        expiry: false,
        usage_comments: false,
        audit_log: true,
        history: None,
        attachments: false,
        access_requests: false,
        marks_protected_fields: false,
        writes: Vec::new(),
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
    for (key, title, username, address) in ENTRIES {
        let record = EntryRecord {
            username: Some(username.to_owned()),
            address: Some(address.to_owned()),
            folder: Some(step(OFFICE).id),
            path: vec![step(HARBOUR), step(OFFICE)],
            can_read: true,
            can_modify: true,
            ..EntryRecord::default()
        };
        items.push(passwords::entry_item(
            EntryHead {
                source: source.to_owned(),
                key: key.to_owned(),
                title: title.to_owned(),
                updated_at: None,
            },
            &record,
        ));
    }
    items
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
        let hop = fetch::send(&wasip2::http::types::Method::Get, &url, b"")
            .map_err(SourceError::Unreachable)?;
        match hop.status {
            200 => SecretAnswer::Value(passwords::SecretText::new(hop.body)),
            403 => SecretAnswer::Refused {
                reason: hop.body.trim().to_owned(),
            },
            400 if hop.body.contains("Comment required.") => SecretAnswer::CommentRequired {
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
    Ok(answer)
}

/// This family's keys in the fixture's descriptor: in a vault, the two
/// kinds, their declared paths, the role's claim with its one read, and
/// what it offers.
pub(crate) fn describe(descriptor: &mut SourceDescriptor) {
    if !is_vault() {
        return;
    }
    descriptor
        .entity_kinds
        .extend(passwords::kind_infos(true));
    descriptor.payload_paths.extend(passwords::payload_paths());
    descriptor.roles.push(RoleClaim {
        role: passwords::PASSWORDS.into(),
        reads: vec![passwords::READ_SECRET.into()],
    });
    descriptor.passwords = Some(offers());
}
