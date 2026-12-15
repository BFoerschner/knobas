//! The **direct action** (spec #2870, #2874, interface 1.15.0): a source
//! action sent at once, never queued, and answered when the source has.
//!
//! A form's *Test* sends its action this way (a **direct call**, a check),
//! and its *Save* does where a secret changed (a **direct write**, #2875).
//! Each is a [`Source::direct_action`](crate::Source::direct_action) with
//! every field of the form: its id, its value as read and as edited, and
//! whether it is secret. A secret's value travels as a
//! [`SecretText`], which never prints and which nothing turns into a queued
//! write: a [`DirectAction`] is no [`WriteOp`](crate::WriteOp), so the write
//! queue, whose rows are those, cannot hold one.
//!
//! **The descriptor declares it** ([`SourceDescriptor::direct_actions`]):
//! which of its source actions may be sent directly, and which of those are
//! checks, which change nothing at the source. The method is called only for
//! one so declared ([`SourceDescriptor::declares_direct`]); any other is
//! refused by name with nothing sent ([`undeclared`]). [`check`] holds the
//! declaration to its rules, battery clause 47.
//!
//! **Frozen once landed**, as every SPI type is (§10.8).
//!
//! [`SourceDescriptor::direct_actions`]: crate::SourceDescriptor::direct_actions
//! [`SourceDescriptor::declares_direct`]: crate::SourceDescriptor::declares_direct

use serde::{Deserialize, Serialize};

use crate::page::PageAddress;
use crate::passwords::SecretText;
use knobas_spi_types::tone::Tone;

/// A source action the descriptor says may be sent directly
/// ([`SourceDescriptor::direct_actions`](crate::SourceDescriptor::direct_actions)).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "entity.ts")]
pub struct DirectDecl {
    /// The source action's id, as `source_actions` lists it.
    pub id: String,
    /// A **check**: it changes nothing at the source, so knobas reads
    /// nothing after it. A form's *Test* is one. Left out when `false`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(optional, as = "Option<bool>")]
    pub check: bool,
    /// **Direct only** (spec #2879, #2882, `knobas:adapter@1.16.0` and
    /// later): never queued. A form whose *Save* it is always sends it as a
    /// direct write, whatever changed, and the write queue refuses it. A
    /// write, never a check (battery clause 49). A component built against
    /// an earlier minor has it dropped by the host. Left out when `false`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(optional, as = "Option<bool>")]
    pub only: bool,
}

impl DirectDecl {
    /// `id`, declared direct; [`Self::checking`] makes it a check and
    /// [`Self::only`] direct only.
    #[must_use]
    pub fn new(id: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            check: false,
            only: false,
        }
    }

    /// This declaration as a check.
    #[must_use]
    pub fn checking(mut self) -> Self {
        self.check = true;
        self
    }

    /// This declaration as direct only (#2882): never queued.
    #[must_use]
    pub fn only(mut self) -> Self {
        self.only = true;
        self
    }
}

/// One field of the form a direct action is sent from: every field, changed
/// or not, by its id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
#[ts(export_to = "entity.ts")]
pub enum DirectField {
    /// A field that is no secret: its value as read and as edited, as text
    /// (an on/off `"true"` or `"false"`). Unchanged, the two are the same.
    Plain {
        id: String,
        read: String,
        edited: String,
    },
    /// A secret field (#2875): no value as read, only whether one is `set`,
    /// and the reader's new value where one was typed; `None`, left empty,
    /// is unchanged. Its `Debug` prints `<redacted>`.
    Secret {
        id: String,
        set: bool,
        #[serde(default)]
        edited: Option<SecretText>,
    },
    /// A loose-file field (spec #2879, #2883, `knobas:adapter@1.16.0`): its
    /// loose file's key as the value `read`, and its bytes as `edited`, in
    /// the character set the reader picked, at most
    /// [`BYTES_CAP`](crate::view::BYTES_CAP). Unchanged, they are the bytes
    /// as read, so an adapter needs no second rule for an unchanged file;
    /// `None` is a file never read whole (too large, no longer there), which
    /// the reader could not change. A component built against an earlier
    /// minor is never handed one.
    Bytes {
        id: String,
        read: String,
        #[serde(default)]
        edited: Option<DirectBytes>,
    },
}

/// The bytes a [`DirectField::Bytes`] carries (#2883): base64 on the wire
/// (`string` in TypeScript), and a `Debug` that names only how many there
/// are, so a log line of the action never holds a message.
#[derive(Clone, PartialEq, Eq, ts_rs::TS)]
#[ts(export_to = "entity.ts", type = "string")]
pub struct DirectBytes(Vec<u8>);

impl DirectBytes {
    /// Wrap the bytes as edited.
    #[must_use]
    pub fn new(bytes: impl Into<Vec<u8>>) -> Self {
        Self(bytes.into())
    }

    /// The bytes.
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.0
    }
}

impl std::fmt::Debug for DirectBytes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "<{} bytes>", self.0.len())
    }
}

impl Serialize for DirectBytes {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use base64::Engine as _;
        serializer.serialize_str(&base64::engine::general_purpose::STANDARD.encode(&self.0))
    }
}

impl<'de> Deserialize<'de> for DirectBytes {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        use base64::Engine as _;
        let text = String::deserialize(deserializer)?;
        base64::engine::general_purpose::STANDARD
            .decode(text.as_bytes())
            .map(Self)
            .map_err(|error| serde::de::Error::custom(format!("bytes that are no base64: {error}")))
    }
}

impl DirectField {
    /// The field's id.
    #[must_use]
    pub fn id(&self) -> &str {
        match self {
            DirectField::Plain { id, .. }
            | DirectField::Secret { id, .. }
            | DirectField::Bytes { id, .. } => id,
        }
    }

    /// Whether it is a secret.
    #[must_use]
    pub fn is_secret(&self) -> bool {
        matches!(self, DirectField::Secret { .. })
    }

    /// The secret value typed into it, where it is a secret and one was.
    #[must_use]
    pub fn secret(&self) -> Option<&SecretText> {
        match self {
            DirectField::Secret { edited, .. } => edited.as_ref(),
            DirectField::Plain { .. } | DirectField::Bytes { .. } => None,
        }
    }

    /// The bytes as edited of a loose-file field (#2883), where they were
    /// read whole.
    #[must_use]
    pub fn bytes(&self) -> Option<&[u8]> {
        match self {
            DirectField::Bytes { edited, .. } => edited.as_ref().map(DirectBytes::bytes),
            DirectField::Plain { .. } | DirectField::Secret { .. } => None,
        }
    }

    /// The value as edited of a field that is no secret.
    #[must_use]
    pub fn edited(&self) -> Option<&str> {
        match self {
            DirectField::Plain { edited, .. } => Some(edited),
            DirectField::Secret { .. } | DirectField::Bytes { .. } => None,
        }
    }
}

/// A source action sent directly: what
/// [`Source::direct_action`](crate::Source::direct_action) is handed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "entity.ts")]
pub struct DirectAction {
    /// The source action's id, one the descriptor declares direct.
    pub id: String,
    /// Its target, an entity id in this source's namespace: the form's item,
    /// or, for a form that names none, the address's
    /// [`target`](PageAddress::target).
    pub entity: String,
    /// The page address the form was drawn on, where it targets that rather
    /// than an item. Left out when `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub address: Option<PageAddress>,
    /// Every field of the form, in its order.
    pub fields: Vec<DirectField>,
}

impl DirectAction {
    /// Every secret value the action carries: what a host redacts from its
    /// error and its log.
    pub fn secrets(&self) -> impl Iterator<Item = &SecretText> {
        self.fields.iter().filter_map(DirectField::secret)
    }

    /// The value as edited of the field `id`, where it is text and no secret.
    #[must_use]
    pub fn edited(&self, id: &str) -> Option<&str> {
        self.fields
            .iter()
            .find(|field| field.id() == id)
            .and_then(DirectField::edited)
    }

    /// The bytes as edited of the loose-file field `id` (#2883), where they
    /// were read whole.
    #[must_use]
    pub fn bytes(&self, id: &str) -> Option<&[u8]> {
        self.fields
            .iter()
            .find(|field| field.id() == id)
            .and_then(DirectField::bytes)
    }
}

/// A line a direct action answers with: drawn beside the form in its tone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "entity.ts")]
pub struct DirectLine {
    pub tone: Tone,
    pub text: String,
}

/// What a direct action answered, once the source has. A failure is a
/// [`SourceError`](crate::SourceError) like any write's, and one that went
/// out with no answer is [`SourceError::Unconfirmed`](crate::SourceError::Unconfirmed).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(tag = "answer", rename_all = "snake_case", deny_unknown_fields)]
#[ts(export_to = "entity.ts")]
pub enum DirectAnswer {
    /// Done, with a line to show where the source has one to say. Left out
    /// when `None`.
    Done {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        line: Option<DirectLine>,
    },
    /// The source would not, and why, in its words.
    Refused { reason: String },
}

/// The refusal of a direct action the descriptor does not declare direct:
/// nothing was sent.
#[must_use]
pub fn undeclared(source: &str, id: &str) -> crate::SourceError {
    crate::SourceError::protocol(format!(
        "source {source:?} does not declare the source action {id:?} as one sent directly, so \
         nothing was sent"
    ))
}

/// The declaration's rules (battery clause 47): each direct action a source
/// action the descriptor declares, and named once.
///
/// # Errors
///
/// The first rule the declaration breaks, in words.
pub fn check(d: &crate::SourceDescriptor) -> Result<(), String> {
    let mut seen: Vec<&str> = Vec::new();
    for decl in &d.direct_actions {
        if !d.source_actions.contains(&decl.id) {
            return Err(format!(
                "direct action {:?} is no source action the descriptor declares in \
                 `source_actions` ({:?}): a direct action is a source action sent at once",
                decl.id, d.source_actions
            ));
        }
        if seen.contains(&decl.id.as_str()) {
            return Err(format!(
                "direct action {:?} is declared twice in `direct_actions`",
                decl.id
            ));
        }
        seen.push(&decl.id);
    }
    Ok(())
}

/// The direct-only declaration's rule (battery clause 49, #2882): a
/// direct-only action is declared as one sent directly, which its place in
/// `direct_actions` makes it, and as a write: a check is never queued
/// anyway, so one marked direct only says two things at once.
///
/// # Errors
///
/// The first declaration that breaks it, in words.
pub fn check_only(d: &crate::SourceDescriptor) -> Result<(), String> {
    match d.direct_actions.iter().find(|decl| decl.only && decl.check) {
        Some(decl) => Err(format!(
            "direct action {:?} is declared direct only and a check: direct only is a write that is \
             never queued, and a check changes nothing, so drop `only` or `check`",
            decl.id
        )),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn tested() -> DirectAction {
        DirectAction {
            id: "test_lane".into(),
            entity: "yard:lane-reefer".into(),
            address: None,
            fields: vec![
                DirectField::Plain {
                    id: "speed".into(),
                    read: "25".into(),
                    edited: "45".into(),
                },
                DirectField::Secret {
                    id: "gate".into(),
                    set: true,
                    edited: Some(SecretText::new("Tide-Gauge-7")),
                },
            ],
        }
    }

    /// #2874: a direct action crosses as JSON with every field, its secret's
    /// value in the clear for the adapter, and never prints it.
    #[test]
    fn a_direct_action_crosses_with_its_secret_and_never_prints_it() {
        let action = tested();
        let wire = serde_json::to_value(&action).unwrap();
        assert_eq!(
            wire,
            json!({
                "id": "test_lane",
                "entity": "yard:lane-reefer",
                "fields": [
                    { "kind": "plain", "id": "speed", "read": "25", "edited": "45" },
                    { "kind": "secret", "id": "gate", "set": true, "edited": "Tide-Gauge-7" },
                ],
            })
        );
        let back: DirectAction = serde_json::from_value(wire).unwrap();
        assert_eq!(back, action);
        assert!(!format!("{action:?}").contains("Tide-Gauge"), "{action:?}");
        assert_eq!(
            action.secrets().map(SecretText::expose).collect::<Vec<_>>(),
            ["Tide-Gauge-7"]
        );
        assert_eq!(action.edited("speed"), Some("45"));
        assert_eq!(action.edited("gate"), None);
        // A secret left empty is unchanged.
        let empty: DirectField =
            serde_json::from_value(json!({ "kind": "secret", "id": "gate", "set": false }))
                .unwrap();
        assert_eq!(empty.secret(), None);
    }

    /// #2883 (1.16.0): a loose-file field crosses as bytes, its key as the
    /// value read and its bytes as edited in base64; `None` is a file never
    /// read whole, so unchanged. Its `Debug` names only how many bytes.
    #[test]
    fn a_loose_file_field_crosses_as_its_key_and_its_bytes() {
        let edifact = b"NAD+BY+++M\xfcller GmbH'".to_vec();
        let action = DirectAction {
            id: "recover".into(),
            entity: "yard:T-4711".into(),
            address: None,
            fields: vec![
                DirectField::Bytes {
                    id: "ordersOut".into(),
                    read: "T-4711-m2".into(),
                    edited: Some(DirectBytes::new(edifact.clone())),
                },
                DirectField::Bytes {
                    id: "manifestOut".into(),
                    read: "T-4711-big".into(),
                    edited: None,
                },
            ],
        };
        let wire = serde_json::to_value(&action).unwrap();
        assert_eq!(
            wire["fields"],
            json!([
                { "kind": "bytes", "id": "ordersOut", "read": "T-4711-m2", "edited": "TkFEK0JZKysrTfxsbGVyIEdtYkgn" },
                { "kind": "bytes", "id": "manifestOut", "read": "T-4711-big", "edited": null },
            ])
        );
        let back: DirectAction = serde_json::from_value(wire).unwrap();
        assert_eq!(back, action);
        assert_eq!(action.bytes("ordersOut"), Some(edifact.as_slice()));
        assert_eq!(action.bytes("manifestOut"), None);
        assert_eq!(action.edited("ordersOut"), None, "no text");
        assert!(!action.fields[0].is_secret());
        let printed = format!("{action:?}");
        assert!(
            !printed.contains("ller") && printed.contains("<21 bytes>"),
            "{printed}"
        );
        // Left out, it is unchanged; base64 that doesn't decode is refused.
        let unread: DirectField =
            serde_json::from_value(json!({ "kind": "bytes", "id": "a", "read": "k" })).unwrap();
        assert_eq!(
            unread,
            DirectField::Bytes {
                id: "a".into(),
                read: "k".into(),
                edited: None
            }
        );
        assert!(
            serde_json::from_value::<DirectField>(
                json!({ "kind": "bytes", "id": "a", "read": "k", "edited": "%%" })
            )
            .is_err()
        );
    }

    /// #2874: the answer is *done*, with an optional line, or *refused*,
    /// with a reason.
    #[test]
    fn an_answer_is_done_with_a_line_or_refused_with_a_reason() {
        let done = DirectAnswer::Done {
            line: Some(DirectLine {
                tone: Tone::Ok,
                text: "The yard would take these settings.".into(),
            }),
        };
        assert_eq!(
            serde_json::to_value(&done).unwrap(),
            json!({ "answer": "done", "line": { "tone": "ok", "text": "The yard would take these settings." } })
        );
        assert_eq!(
            serde_json::from_value::<DirectAnswer>(json!({ "answer": "done" })).unwrap(),
            DirectAnswer::Done { line: None }
        );
        assert_eq!(
            serde_json::from_value::<DirectAnswer>(
                json!({ "answer": "refused", "reason": "over 40 km/h" })
            )
            .unwrap(),
            DirectAnswer::Refused {
                reason: "over 40 km/h".into()
            }
        );
    }

    /// #2874: a direct action is a declared source action, declared once; a
    /// check says so, and a plain one leaves `check` off the wire.
    #[test]
    fn a_direct_action_is_a_declared_source_action_named_once() {
        let mut d = crate::SourceDescriptor {
            source_actions: vec!["save_lane".into(), "test_lane".into()],
            direct_actions: vec![DirectDecl::new("test_lane").checking()],
            ..crate::tests::a_descriptor()
        };
        assert_eq!(check(&d), Ok(()));
        assert_eq!(
            serde_json::to_value(&d.direct_actions).unwrap(),
            json!([{ "id": "test_lane", "check": true }])
        );
        assert_eq!(
            serde_json::to_value(DirectDecl::new("save_lane")).unwrap(),
            json!({ "id": "save_lane" })
        );
        d.direct_actions.push(DirectDecl::new("store_lane"));
        assert!(
            check(&d)
                .unwrap_err()
                .starts_with("direct action \"store_lane\" is no source action"),
        );
        d.direct_actions[1] = DirectDecl::new("test_lane");
        assert!(
            check(&d)
                .unwrap_err()
                .starts_with("direct action \"test_lane\" is declared twice")
        );
    }

    /// #2882 (1.16.0): a direct-only action is declared as one sent
    /// directly, `only` on the wire, and is no check (clause 49); a plain
    /// declaration leaves `only` off the wire and reads as not direct only.
    #[test]
    fn a_direct_only_action_is_a_direct_write_never_queued() {
        let mut d = crate::SourceDescriptor {
            source_actions: vec!["recover".into(), "save_lane".into()],
            direct_actions: vec![
                DirectDecl::new("recover").only(),
                DirectDecl::new("save_lane"),
            ],
            ..crate::tests::a_descriptor()
        };
        assert_eq!(check(&d), Ok(()));
        assert_eq!(check_only(&d), Ok(()));
        assert_eq!(
            serde_json::to_value(&d.direct_actions).unwrap(),
            json!([{ "id": "recover", "only": true }, { "id": "save_lane" }])
        );
        assert!(d.direct_only("recover"));
        assert!(!d.direct_only("save_lane"));
        assert!(!d.direct_only("no_such_action"));
        d.direct_actions[0] = DirectDecl::new("recover").only().checking();
        assert!(
            check_only(&d)
                .unwrap_err()
                .starts_with("direct action \"recover\" is declared direct only and a check"),
        );
    }

    /// #2874: the descriptor answers a declared direct action's declaration
    /// and refuses any other by name, saying nothing was sent; a descriptor
    /// with none decodes as one that declares none.
    #[test]
    fn only_a_declared_direct_action_is_sent() {
        let d = crate::SourceDescriptor {
            id: "yard".into(),
            source_actions: vec!["save_lane".into(), "test_lane".into()],
            direct_actions: vec![DirectDecl::new("test_lane").checking()],
            ..crate::tests::a_descriptor()
        };
        assert!(d.declares_direct("test_lane").expect("declared").check);
        let refused = d.declares_direct("save_lane").unwrap_err();
        assert!(
            matches!(&refused, crate::SourceError::Protocol { status: None, message }
                if message.contains("\"save_lane\"") && message.contains("nothing was sent")),
            "{refused:?}"
        );
        let mut wire = serde_json::to_value(&d).unwrap();
        assert_eq!(
            wire["direct_actions"],
            json!([{ "id": "test_lane", "check": true }])
        );
        wire.as_object_mut().unwrap().remove("direct_actions");
        let older: crate::SourceDescriptor = serde_json::from_value(wire).unwrap();
        assert!(older.direct_actions.is_empty());
        let none = serde_json::to_value(crate::tests::a_descriptor()).unwrap();
        assert!(none.get("direct_actions").is_none(), "left out when empty");
    }
}
