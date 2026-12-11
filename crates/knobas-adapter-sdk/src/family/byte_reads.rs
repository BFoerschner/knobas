//! Byte reads, a family of `knobas:adapter@1.8.0` (spec #2638): file, artifact and attachment bytes, an attachment download and the archive read, each written into a host-owned sink.
//!
//! The SDK's glue for `wit/byte-reads.wit`, compiled only against the current
//! world. A function of this family puts here: the generated `Guest` impl
//! of its export, which calls the [`Adapter`](crate::Adapter) method, as
//! `glue.rs` does for `tickets`; and the safe wrapper of an import, as
//! [`Sink`](crate::Sink) wraps `sink`. The `Adapter` method itself goes
//! under this family's line in the trait, with a default.

use crate::Adapter;
use crate::bindings::exports::knobas::adapter::bytes::Guest;
use crate::bindings::knobas::adapter::types as wit;
use crate::convert::{self, error_from_wit, error_to_wit, to_json};
use knobas_source::SourceError;
use knobas_source::view::WithStanding;

/// Where a byte read writes its bytes (1.8.0, #2672): `byte-sink`, owned by
/// the host, which keeps them in its own memory and holds the read's cap.
/// Write each chunk as it is read, so the component never holds the file
/// whole. A write past [`cap`](ByteSink::cap) is refused: return the error
/// with `?`, and knobas answers the read as too large whatever the adapter
/// answers.
pub struct ByteSink {
    cap: u64,
}

impl ByteSink {
    /// The most bytes this read may write.
    #[must_use]
    pub fn cap(&self) -> u64 {
        self.cap
    }

    /// The next bytes, in order. An error is the sink's: return it as it
    /// came.
    pub fn write(&mut self, bytes: &[u8]) -> Result<(), SourceError> {
        crate::bindings::knobas::adapter::byte_sink::write(bytes).map_err(error_from_wit)
    }
}

/// The sink of a byte read capped at `cap`: every byte read of the SDK's,
/// in this family and in the code reads' blob and archive (#2680).
pub(crate) fn sink(cap: u64) -> ByteSink {
    ByteSink { cap }
}

/// What a byte read answers of the bytes (1.8.0, #2672): the bytes
/// themselves went into the [`ByteSink`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ByteAnswer {
    /// What was written into the sink is the whole file.
    Read,
    /// The file is longer than the sink's cap, `size` bytes as the source
    /// says, and nothing was written: say it without reading past the cap.
    TooLarge { size: u64 },
}

/// What the byte read of a loose file answers of the bytes (1.13.0, #2842,
/// #2843): the bytes themselves went into the [`ByteSink`].
#[cfg(since_1_13)]
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LooseAnswer {
    /// What was written into the sink is the whole file, read from your
    /// server now.
    Read,
    /// What was written into the sink is the whole file, taken from the
    /// payload knobas handed you, since your server no longer has it. `at`
    /// is when that payload was written, RFC 3339 (`2026-12-01T11:58:20Z`):
    /// knobas draws it beside the file.
    Kept { at: String },
    /// The file is longer than the sink's cap or your server's own limit,
    /// its size where you know it, and nothing was written.
    TooLarge { size: Option<u64> },
    /// Your server no longer has the file, and no payload knobas handed you
    /// holds it. Nothing was written.
    Gone,
}

/// `loose-files.loose-bytes` (1.13.0, #2842): `at` and the payload decoded,
/// the adapter's bytes into the host's sink, its answer encoded as
/// `{"answer": LooseAnswer | null}`. An `at` or a payload that does not
/// decode is a protocol error: knobas wrote both.
#[cfg(since_1_13)]
mod loose_files {
    use super::{ByteSink, LooseAnswer};
    use crate::Adapter;
    use crate::bindings::exports::knobas::adapter::loose_files::Guest;
    use crate::bindings::knobas::adapter::types as wit;
    use crate::convert::{self, error_to_wit, to_json};
    use knobas_source::SourceError;

    #[derive(serde::Serialize)]
    struct Said {
        answer: Option<LooseAnswer>,
    }

    impl<A: Adapter> Guest for A {
        fn loose_bytes(
            instance: wit::Instance,
            at: String,
            key: String,
            payload: Option<String>,
            cap: u64,
        ) -> Result<String, wit::SourceError> {
            let unread = |what: &str, error: serde_json::Error| {
                error_to_wit(SourceError::protocol(format!(
                    "knobas handed a {what} the adapter could not read: {error}"
                )))
            };
            let at: knobas_source::view::LooseAt =
                serde_json::from_str(&at).map_err(|error| unread("loose file's place", error))?;
            let payload: Option<serde_json::Value> = payload
                .map(|payload| serde_json::from_str(&payload))
                .transpose()
                .map_err(|error| unread("payload", error))?;
            let mut sink = ByteSink { cap };
            let answer = Adapter::loose_bytes(
                &A::new(convert::instance(instance)),
                &at,
                &key,
                payload.as_ref(),
                &mut sink,
            )
            .map_err(error_to_wit)?;
            Ok(to_json(&Said { answer }))
        }
    }
}

/// `bytes.file-bytes` (#2672): the adapter's bytes into the host's sink,
/// its answer and standing encoded as `WithStanding`'s JSON.
impl<A: Adapter> Guest for A {
    fn file_bytes(
        instance: wit::Instance,
        entity: String,
        path: String,
        commit: Option<String>,
        cap: u64,
    ) -> Result<String, wit::SourceError> {
        let mut sink = ByteSink { cap };
        let answer: WithStanding<Option<ByteAnswer>> = Adapter::file_bytes(
            &A::new(convert::instance(instance)),
            &entity,
            &path,
            commit.as_deref(),
            &mut sink,
        )
        .map_err(error_to_wit)?;
        Ok(to_json(&answer))
    }

    /// `bytes.artifact-bytes` (#2673), its answer with no standing.
    fn artifact_bytes(
        instance: wit::Instance,
        entity: String,
        path: String,
        cap: u64,
    ) -> Result<String, wit::SourceError> {
        let mut sink = ByteSink { cap };
        let answer = Adapter::artifact_bytes(
            &A::new(convert::instance(instance)),
            &entity,
            &path,
            &mut sink,
        )
        .map_err(error_to_wit)?;
        Ok(to_json(&WithStanding::unsaid(answer)))
    }

    /// `bytes.attachment-bytes` (#2673), its answer with no standing.
    fn attachment_bytes(
        instance: wit::Instance,
        entity: String,
        url: String,
        cap: u64,
    ) -> Result<String, wit::SourceError> {
        let mut sink = ByteSink { cap };
        let answer = Adapter::attachment_bytes(
            &A::new(convert::instance(instance)),
            &entity,
            &url,
            &mut sink,
        )
        .map_err(error_to_wit)?;
        Ok(to_json(&WithStanding::unsaid(answer)))
    }
}

/// The download target's attachment (1.8.0, #2673), as `downloads.download`
/// hands it: `{"kind": "attachment", "url", "name"}`.
#[derive(serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum AttachmentTarget {
    Attachment { url: String, name: String },
}

/// `downloads.download`'s target when it is an attachment: its address and
/// name; `None` for a run's target. The glue hands it to
/// [`Adapter::download_attachment`] in place of [`Adapter::download`].
pub(crate) fn attachment_target(target: &str) -> Option<(String, String)> {
    match serde_json::from_str::<AttachmentTarget>(target).ok()? {
        AttachmentTarget::Attachment { url, name } => Some((url, name)),
    }
}
