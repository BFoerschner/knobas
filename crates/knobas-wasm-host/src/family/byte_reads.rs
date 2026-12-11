//! Byte reads, a family of `knobas:adapter@1.8.0` (spec #2638): file, artifact and attachment bytes, an attachment download and the archive read, each written into a host-owned sink.
//!
//! The host's half of `wit/byte-reads.wit`. A function of this family puts here:
//! the index of its optional export in [`Exports`], found by
//! [`Exports::lookup`] at load; the forwarding its `Source` method makes,
//! which `WasmSource`'s method calls in one line; the `Host` impl of an
//! import on `HostState`; and in [`trim`], the descriptor keys a component
//! built against 1.7.0 or earlier could not have declared.
//!
//! # The byte sink (#2672)
//!
//! Every byte read crosses the same way: the call's store holds a
//! [`ByteSlot`] with the read's cap, the component writes each chunk into
//! `byte-sink.write` as it reads, and the slot collects them in the host's
//! memory, never the component's. A write past the cap is refused, and the
//! read is answered as too large whatever the component then says. The
//! component answers only what the bytes are ([`Wrote`]) and their standing.
//! A later byte read calls [`read_bytes`] with its own export's index and
//! arguments, and gets the same [`FileBytes`] answer. A read too large for
//! the host's memory takes [`ByteSlot::spooled`] instead, as the archive
//! read in `family::code_reads::archive` (#2680) does: the writes go to an
//! anonymous temporary file of the host's, under the same cap.
//!
//! # A loose file (1.13.0, #2842)
//!
//! `loose-files.loose-bytes` writes into the same sink and answers what it
//! wrote ([`LooseWrote`]) in a shape of its own, so the outcomes a loose
//! file has and a file in a repository has not can join it.

use knobas_source::view::{FileBytes, LooseAt, LooseBytes, WithStanding};
use knobas_source::{SourceDescriptor, SourceError};
use wasmtime::component::{Component, ComponentExportIndex, ComponentNamedList, Lower};

use crate::bindings::knobas::adapter::byte_sink;
use crate::source::WasmSource;
use crate::{HostState, LoadError, Version, convert, wit};

/// The interface the family's exports are in.
const BYTES_EXPORT: &str = "knobas:adapter/bytes";

/// The interface the byte read of a loose file is in (1.13.0, #2842).
const LOOSE_FILES_EXPORT: &str = "knobas:adapter/loose-files";

/// The family's optional exports, as the component exports them.
#[derive(Debug, Default)]
pub(crate) struct Exports {
    /// `bytes.file-bytes` (1.8.0, #2672).
    file_bytes: Option<ComponentExportIndex>,
    /// `bytes.artifact-bytes` (1.8.0, #2673).
    artifact_bytes: Option<ComponentExportIndex>,
    /// `bytes.attachment-bytes` (1.8.0, #2673).
    attachment_bytes: Option<ComponentExportIndex>,
    /// `loose-files.loose-bytes` (1.13.0, #2842).
    loose_bytes: Option<ComponentExportIndex>,
}

impl Exports {
    /// Find the family's exports in `component` (`crate::optional_export`).
    pub(crate) fn lookup(component: &Component) -> Result<Self, LoadError> {
        Ok(Self {
            file_bytes: crate::optional_export(component, BYTES_EXPORT, "file-bytes")?,
            artifact_bytes: crate::optional_export(component, BYTES_EXPORT, "artifact-bytes")?,
            attachment_bytes: crate::optional_export(component, BYTES_EXPORT, "attachment-bytes")?,
            loose_bytes: crate::optional_export(component, LOOSE_FILES_EXPORT, "loose-bytes")?,
        })
    }

    /// Whether the component reads loose files (`loose-files`, 1.13.0).
    pub(crate) fn reads_loose_files(&self) -> bool {
        self.loose_bytes.is_some()
    }
}

/// What a byte read's answer says of the bytes it wrote, as the component
/// answers it: `"read"` or `{"too_large": {"size": N}}`.
#[derive(Debug, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
enum Wrote {
    /// What it wrote into the sink is the whole answer.
    Read,
    /// Longer than the cap, its size as the source says it; nothing kept.
    TooLarge { size: u64 },
}

/// What the byte read of a loose file answers of the bytes it wrote (1.13.0,
/// #2842, #2843): `"read"`, `{"kept": {"at": RFC 3339}}`,
/// `{"too_large": {"size": N | null}}` or `"gone"`.
#[derive(Debug, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
enum LooseWrote {
    /// What it wrote into the sink is the whole file, read now.
    Read,
    /// What it wrote into the sink is the whole file, from the payload
    /// knobas handed, kept at `at`.
    Kept { at: String },
    /// Longer than the cap or its own limit, its size where known; nothing
    /// kept.
    TooLarge {
        #[serde(default)]
        size: Option<u64>,
    },
    /// No longer there, and kept nowhere.
    Gone,
}

/// The byte sink a call's store holds: the bytes a byte read has written,
/// up to its cap, and none for every other call.
pub(crate) struct ByteSlot {
    /// The read's cap; `None` outside a byte read.
    cap: Option<u64>,
    written: Vec<u8>,
    /// How many bytes were offered in all, once a write went past the cap;
    /// the read is then too large, whatever the component answers.
    over: Option<u64>,
    /// Where an archive's bytes go instead of `written` (#2680): an
    /// anonymous file of the host's, so neither the component nor the
    /// host's memory holds a repository's archive whole.
    spool: Option<Spool>,
}

/// An archive read's spool: the file and how many bytes it holds.
struct Spool {
    file: std::fs::File,
    held: u64,
}

impl ByteSlot {
    pub(crate) fn none() -> Self {
        Self {
            cap: None,
            written: Vec::new(),
            over: None,
            spool: None,
        }
    }

    /// The slot of an archive read (#2680): what is written goes to an
    /// anonymous temporary file of the host's, up to `cap`, past which it
    /// keeps nothing, as [`ByteSlot::to`] does.
    pub(crate) fn spooled(cap: u64) -> std::io::Result<Self> {
        Ok(Self {
            spool: Some(Spool {
                file: tempfile::tempfile()?,
                held: 0,
            }),
            ..Self::to(cap)
        })
    }

    /// The slot of a byte read that keeps at most `cap` bytes.
    fn to(cap: u64) -> Self {
        Self {
            cap: Some(cap),
            ..Self::none()
        }
    }

    /// Keep `bytes`, or refuse them past the cap, dropping what was kept.
    fn write(&mut self, bytes: &[u8]) -> Result<(), wit::SourceError> {
        let Some(cap) = self.cap else {
            return Err(wit::SourceError::Sink(
                "byte-sink was called outside a byte read".to_owned(),
            ));
        };
        let offered = bytes.len() as u64;
        if let Some(over) = &mut self.over {
            *over = over.saturating_add(offered);
            return Err(past(cap));
        }
        let held = self
            .spool
            .as_ref()
            .map_or(self.written.len() as u64, |spool| spool.held);
        let total = held + offered;
        if total > cap {
            self.over = Some(total);
            self.written = Vec::new();
            self.spool = None;
            return Err(past(cap));
        }
        if let Some(spool) = &mut self.spool {
            use std::io::Write as _;
            // A wait on the host's disk, not the component's own time.
            let _waiting = crate::limits::waiting();
            spool.file.write_all(bytes).map_err(|error| {
                wit::SourceError::Sink(format!("knobas could not keep the archive: {error}"))
            })?;
            spool.held = total;
            return Ok(());
        }
        self.written.extend_from_slice(bytes);
        Ok(())
    }

    /// An archive read's answer (#2680): the spooled file, at its start,
    /// where the component answers `"read"`; `None` where it answers no
    /// archive. An archive past the cap, and one the component says is,
    /// fail the read.
    pub(crate) fn archive(
        self,
        source: &WasmSource,
        answered: Result<String, wit::SourceError>,
    ) -> Result<Option<std::fs::File>, SourceError> {
        let past_cap = |size: u64| {
            SourceError::protocol(format!(
                "{} adapter: the archive is past knobas' cap of {} bytes ({size} offered); \
                 its files are read one at a time",
                source.adapter().kind(),
                self.cap.unwrap_or(0)
            ))
        };
        if let Some(size) = self.over {
            return Err(past_cap(size));
        }
        let said: WithStanding<Option<Wrote>> = source
            .decode_named(
                Some(answered.map_err(convert::error_from(source.needles()))?),
                "archive read",
            )?
            .unwrap_or_else(|| WithStanding::unsaid(None));
        match said.answer {
            None => Ok(None),
            Some(Wrote::TooLarge { size }) => Err(past_cap(size)),
            Some(Wrote::Read) => {
                use std::io::Seek as _;
                let Some(mut spool) = self.spool else {
                    return Ok(None);
                };
                spool.file.rewind().map_err(|error| {
                    SourceError::protocol(format!(
                        "knobas could not read the archive back: {error}"
                    ))
                })?;
                Ok(Some(spool.file))
            }
        }
    }

    /// The read's answer: too large where a write went past the cap,
    /// whatever `answered`; else the component's answer, its `"read"` being
    /// the bytes written.
    fn answer(
        self,
        source: &WasmSource,
        answered: Result<String, wit::SourceError>,
    ) -> Result<WithStanding<Option<FileBytes>>, SourceError> {
        if let Some(size) = self.over {
            return Ok(WithStanding::unsaid(Some(FileBytes::TooLarge { size })));
        }
        let said: WithStanding<Option<Wrote>> = source
            .decode_named(
                Some(answered.map_err(convert::error_from(source.needles()))?),
                "byte read",
            )?
            .unwrap_or_else(|| WithStanding::unsaid(None));
        let answer = said.answer.map(|wrote| match wrote {
            Wrote::Read => FileBytes::Read(self.written),
            Wrote::TooLarge { size } => FileBytes::TooLarge { size },
        });
        Ok(WithStanding {
            answer,
            standing: said.standing,
        })
    }
}

impl ByteSlot {
    /// The byte read of a loose file's answer (#2842): too large where a
    /// write went past the cap, whatever `answered`; else the component's
    /// answer, its `"read"` being the bytes written.
    fn loose(
        self,
        source: &WasmSource,
        answered: Result<String, wit::SourceError>,
    ) -> Result<Option<LooseBytes>, SourceError> {
        #[derive(serde::Deserialize)]
        struct Said {
            #[serde(default)]
            answer: Option<LooseWrote>,
        }
        if let Some(size) = self.over {
            return Ok(Some(LooseBytes::TooLarge { size: Some(size) }));
        }
        let said: Option<Said> = source.decode_named(
            Some(answered.map_err(convert::error_from(source.needles()))?),
            "loose file's byte read",
        )?;
        let Some(wrote) = said.and_then(|said| said.answer) else {
            return Ok(None);
        };
        Ok(Some(match wrote {
            LooseWrote::Read => LooseBytes::Read(self.written),
            LooseWrote::Kept { at } => {
                // knobas draws when it was kept, so it is held to an instant.
                if chrono::DateTime::parse_from_rfc3339(&at).is_err() {
                    return Err(SourceError::protocol(format!(
                        "the loose file's byte read says it was kept at {at:?}, which is not an RFC 3339 instant"
                    )));
                }
                LooseBytes::Kept {
                    bytes: self.written,
                    at,
                }
            }
            LooseWrote::TooLarge { size } => LooseBytes::TooLarge { size },
            LooseWrote::Gone => LooseBytes::Gone,
        }))
    }
}

/// The sink's refusal of a write past `cap`.
fn past(cap: u64) -> wit::SourceError {
    wit::SourceError::Sink(format!(
        "the byte read is past its cap of {cap} bytes; knobas keeps none of it"
    ))
}

impl byte_sink::Host for HostState {
    async fn write(&mut self, bytes: Vec<u8>) -> Result<(), wit::SourceError> {
        self.bytes.write(&bytes)
    }
}

/// One byte read through the sink: the export at `index` called on a fresh
/// instance with the arguments `params` builds, within the adapter's
/// deadline and memory cap and with its HTTP allowance, its bytes collected
/// up to `cap`. Every byte read of the family answers through here.
pub(crate) async fn read_bytes<P>(
    source: &WasmSource,
    index: ComponentExportIndex,
    cap: u64,
    params: impl FnOnce(wit::Instance) -> P,
) -> Result<WithStanding<Option<FileBytes>>, SourceError>
where
    P: ComponentNamedList + Lower + Send + Sync + 'static,
{
    type Answer = (Result<String, wit::SourceError>,);
    let (answered, slot) = source
        .optional_call::<P, Answer>(index, params, ByteSlot::to(cap))
        .await?;
    slot.answer(source, answered)
}

/// [`read_bytes`] of a protected value (#2673): the call is a secret call
/// ([`WasmSource::secret_bytes`]), its log lines dropped and none of its
/// requests sent twice.
async fn read_secret_bytes<P>(
    source: &WasmSource,
    index: ComponentExportIndex,
    cap: u64,
    params: impl FnOnce(wit::Instance) -> P,
) -> Result<WithStanding<Option<FileBytes>>, SourceError>
where
    P: ComponentNamedList + Lower + Send + Sync + 'static,
{
    type Answer = (Result<String, wit::SourceError>,);
    let (answered, slot) = source
        .secret_bytes::<P, Answer>(index, params, ByteSlot::to(cap))
        .await?;
    slot.answer(source, answered)
}

/// `bytes.artifact-bytes` where the component exports it (#2673), and the
/// trait's default, no bytes, where it does not: a component built against
/// 1.7.0 or earlier. The run's artifacts are read live and never kept, so
/// the standing the component says is not asked for.
pub(crate) async fn artifact_bytes(
    source: &WasmSource,
    entity: &str,
    path: &str,
    cap: u64,
) -> Result<Option<FileBytes>, SourceError> {
    let Some(index) = source.adapter().inner.families.byte_reads.artifact_bytes else {
        return Ok(None);
    };
    let (entity, path) = (entity.to_owned(), path.to_owned());
    Ok(read_bytes(source, index, cap, move |instance| {
        (instance, entity, path, cap)
    })
    .await?
    .answer)
}

/// The host's refusal of an attachment address the component may not be
/// handed ([`crate::net::Policy::refuses_address`]): a foreign host's, or
/// another scheme's. Through the redactor, as every error a component's
/// text reaches is: the address is the component's.
fn refused(source: &WasmSource, url: &str) -> Result<(), SourceError> {
    match source.policy().refuses_address(url) {
        Some(why) => Err(source.needles().redact_error(SourceError::protocol(format!(
            "{} adapter: {why}",
            source.adapter().kind()
        )))),
        None => Ok(()),
    }
}

/// Whether an attachment of `source` is a protected value (ADR-0056): the
/// source fills the passwords role under its permission, so the
/// attachments it reads are its entries'.
fn protected(source: &WasmSource) -> bool {
    crate::family::passwords::fills_role(source.adapter(), source.descriptor_ref())
}

/// `bytes.attachment-bytes` where the component exports it (#2673), and the
/// trait's default, no bytes, where it does not. An address the component
/// may not be handed is refused before any call ([`refused`]); a source
/// that fills the passwords role reads it as a secret call. An attachment
/// is kept once read by its address, so the standing is not asked for.
pub(crate) async fn attachment_bytes(
    source: &WasmSource,
    entity: &str,
    url: &str,
    cap: u64,
) -> Result<Option<FileBytes>, SourceError> {
    refused(source, url)?;
    let Some(index) = source.adapter().inner.families.byte_reads.attachment_bytes else {
        return Ok(None);
    };
    let (entity, url) = (entity.to_owned(), url.to_owned());
    let params = move |instance| (instance, entity, url, cap);
    let read = if protected(source) {
        read_secret_bytes(source, index, cap, params).await?
    } else {
        read_bytes(source, index, cap, params).await?
    };
    Ok(read.answer)
}

/// The download target's attachment (#2673): `downloads.download` of
/// `{"kind": "attachment", "url", "name"}`, sent only to a component built
/// against 1.8.0 or later, which can say it; one built earlier reads no
/// attachments (`false`) and keeps its run downloads. Refused before any
/// call as [`attachment_bytes`] is, and a secret call for a source that
/// fills the passwords role.
pub(crate) async fn download_attachment(
    source: &WasmSource,
    entity: &str,
    url: &str,
    name: &str,
    sink: &mut dyn knobas_source::run::DownloadSink,
) -> Result<bool, SourceError> {
    refused(source, url)?;
    if source.adapter().version().before(crate::FAMILIES_FROM) {
        return Ok(false);
    }
    let target = serde_json::json!({ "kind": "attachment", "url": url, "name": name }).to_string();
    source
        .download_to(entity, &target, sink, protected(source))
        .await
}

/// `bytes.file-bytes` where the component exports it (#2672), and the
/// trait's default, no bytes and no standing, where it does not: a component
/// built against 1.7.0 or earlier.
pub(crate) async fn file_bytes(
    source: &WasmSource,
    entity: &str,
    path: &str,
    commit: Option<&str>,
    cap: u64,
) -> Result<WithStanding<Option<FileBytes>>, SourceError> {
    let Some(index) = source.adapter().inner.families.byte_reads.file_bytes else {
        return Ok(WithStanding::unsaid(None));
    };
    let (entity, path, commit) = (
        entity.to_owned(),
        path.to_owned(),
        commit.map(str::to_owned),
    );
    read_bytes(source, index, cap, move |instance| {
        (instance, entity, path, commit, cap)
    })
    .await
}

/// `loose-files.loose-bytes` where the component exports it (1.13.0,
/// #2842), and the trait's default, no bytes, where it does not: a component
/// built against 1.12.0 or earlier, which names no loose file. `at` and the
/// payload cross as their JSON; the bytes through the host's sink, up to
/// `cap`.
pub(crate) async fn loose_bytes(
    source: &WasmSource,
    at: &LooseAt,
    key: &str,
    payload: Option<&serde_json::Value>,
    cap: u64,
) -> Result<Option<LooseBytes>, SourceError> {
    type Answer = (Result<String, wit::SourceError>,);
    let Some(index) = source.adapter().inner.families.byte_reads.loose_bytes else {
        return Ok(None);
    };
    let at = serde_json::to_string(at).map_err(|error| {
        SourceError::protocol(format!(
            "knobas could not say where the loose file is: {error}"
        ))
    })?;
    let payload = payload.map(serde_json::Value::to_string);
    let key = key.to_owned();
    let (answered, slot) = source
        .optional_call::<_, Answer>(
            index,
            move |instance| (instance, at, key, payload, cap),
            ByteSlot::to(cap),
        )
        .await?;
    slot.loose(source, answered)
}

/// Drop from `descriptor` what a component built against `version` could
/// not have declared, as `source::descriptor` drops `web_sign_in`.
pub(crate) fn trim(version: Version, descriptor: &mut SourceDescriptor) {
    let _ = (version, descriptor);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Past the cap nothing is kept, every later write is refused, and the
    /// size counts every byte offered.
    #[test]
    fn a_write_past_the_cap_keeps_nothing_and_counts_what_was_offered() {
        let mut slot = ByteSlot::to(10);
        assert!(slot.write(&[1; 6]).is_ok());
        assert!(slot.write(&[1; 4]).is_ok(), "at the cap exactly");
        assert!(slot.write(&[1; 1]).is_err());
        assert!(slot.write(&[1; 5]).is_err());
        assert_eq!(slot.over, Some(16));
        assert!(slot.written.is_empty());
    }
}
