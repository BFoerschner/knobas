//! A code host's files for the store and for *Everything* (#2680, spec
//! #2638): the host's half of `code-reads.wit`'s `trees.read-blob` and
//! `trees.read-archive`.
//!
//! Both are byte reads (`family::byte_reads`): the component writes what it
//! reads into `byte-sink`, chunk by chunk, so it never holds a file or an
//! archive whole. A blob is kept in the host's memory up to its cap, as a
//! file's bytes are. An archive goes to an anonymous temporary file of the
//! host's instead ([`ByteSlot::spooled`]), up to [`ARCHIVE_CAP`]; once the
//! call has returned the host unpacks it and hands each file the files pass
//! wants, as a built-in forge's archive read does (ADR-0065 *No disk, no
//! other channel*: the component gets no disk, the host keeps the archive).

use std::io::{BufRead as _, Read as _};
use std::sync::Arc;

use knobas_source::SourceError;
use knobas_source::view::FileBytes;
use wasmtime::component::{Component, ComponentExportIndex};

use crate::family::byte_reads::{ByteSlot, read_bytes};
use crate::source::WasmSource;
use crate::{LoadError, net, wit};

/// The interface both reads are in.
const TREES_EXPORT: &str = "knobas:adapter/trees";

/// The largest archive the host keeps: the files pass reads no tree larger
/// than this as one archive (`knobas_sync::code_files::ARCHIVE_TREE_CAP`).
pub(crate) const ARCHIVE_CAP: u64 = 1 << 30;

/// `trees`' byte reads, as the component exports them.
#[derive(Debug, Default)]
pub(crate) struct Exports {
    /// `trees.read-blob` (1.8.0, #2680).
    read_blob: Option<ComponentExportIndex>,
    /// `trees.read-archive` (1.8.0, #2680).
    read_archive: Option<ComponentExportIndex>,
}

impl Exports {
    /// Find them in `component` (`crate::optional_export`).
    pub(crate) fn lookup(component: &Component) -> Result<Self, LoadError> {
        Ok(Self {
            read_blob: crate::optional_export(component, TREES_EXPORT, "read-blob")?,
            read_archive: crate::optional_export(component, TREES_EXPORT, "read-archive")?,
        })
    }
}

/// `trees.read-blob` where the component exports it: the file's bytes, or
/// `None` past `cap` and where the component reads none. `None` too where
/// it does not export it: a component built against 1.7.0 or earlier
/// stores no file.
pub(crate) async fn read_blob(
    source: &WasmSource,
    repository: &str,
    commit: &str,
    path: &str,
    cap: u64,
) -> Result<Option<Vec<u8>>, SourceError> {
    let Some(index) = source
        .adapter()
        .inner
        .families
        .code_reads
        .archives
        .read_blob
    else {
        return Ok(None);
    };
    let (repository, commit, path) = (repository.to_owned(), commit.to_owned(), path.to_owned());
    let read = read_bytes(source, index, cap, move |instance| {
        (instance, repository, commit, path, cap)
    })
    .await?;
    Ok(match read.answer {
        Some(FileBytes::Read(bytes)) => Some(bytes),
        Some(FileBytes::TooLarge { .. }) | None => None,
    })
}

/// `trees.read-archive` where the component exports it: the archive
/// spooled by the host, then each regular file `wanted` names handed to
/// `each` by its path in the tree. Answers the requests the read sent, as
/// the host counted them. `None` where the component has no archive or
/// does not export the read (built against 1.7.0 or earlier): the files
/// pass then reads a file at a time.
pub(crate) async fn read_archive(
    source: &WasmSource,
    repository: &str,
    commit: &str,
    wanted: &(dyn for<'p> Fn(&'p str) -> bool + Sync),
    each: &mut (dyn FnMut(String, Vec<u8>) + Send),
) -> Result<Option<u32>, SourceError> {
    let Some(index) = source
        .adapter()
        .inner
        .families
        .code_reads
        .archives
        .read_archive
    else {
        return Ok(None);
    };
    type Answer = (Result<String, wit::SourceError>,);
    let slot = ByteSlot::spooled(ARCHIVE_CAP).map_err(|error| {
        SourceError::protocol(format!("knobas has no spool for an archive: {error}"))
    })?;
    let counted = net::Counted::new(u32::MAX);
    let (repository_id, commit_sha) = (repository.to_owned(), commit.to_owned());
    let (answered, slot) = source
        .optional_call_in::<(wit::Instance, String, String, u64), Answer, ByteSlot>(
            index,
            |instance| (instance, repository_id, commit_sha, ARCHIVE_CAP),
            |state| {
                state.bytes = slot;
                state.hooks.count(Arc::clone(&counted));
            },
            |state| std::mem::replace(&mut state.bytes, ByteSlot::none()),
        )
        .await?;
    let Some(spool) = slot.archive(source, answered)? else {
        return Ok(None);
    };
    let kind = source.adapter().kind();
    let unpack = move || unpack(spool, wanted, each);
    let unpacked = match tokio::runtime::Handle::try_current().map(|handle| handle.runtime_flavor())
    {
        Ok(tokio::runtime::RuntimeFlavor::MultiThread) => tokio::task::block_in_place(unpack),
        _ => unpack(),
    };
    unpacked.map_err(|error| {
        SourceError::protocol(format!(
            "{kind} adapter: an unreadable archive of {commit} of {repository}: {error}"
        ))
    })?;
    Ok(Some(counted.sent()))
}

/// The spooled archive read entry by entry: a tar, gzipped or not. An
/// entry's path loses its first component, the archive's folder; one that
/// is not a regular file, that `wanted` refuses, or that is larger than
/// [`knobas_core::code_text::SIZE_CAP`] is skipped unread, as a built-in
/// forge's archive read skips it.
fn unpack(
    spool: std::fs::File,
    wanted: &(dyn for<'p> Fn(&'p str) -> bool + Sync),
    each: &mut (dyn FnMut(String, Vec<u8>) + Send),
) -> std::io::Result<()> {
    let mut buffered = std::io::BufReader::new(spool);
    let gzipped = buffered.fill_buf()?.starts_with(&[0x1f, 0x8b]);
    let reader: Box<dyn std::io::Read> = if gzipped {
        Box::new(flate2::read::GzDecoder::new(buffered))
    } else {
        Box::new(buffered)
    };
    let mut archive = tar::Archive::new(reader);
    for entry in archive.entries()? {
        let mut entry = entry?;
        if entry.header().entry_type() != tar::EntryType::Regular {
            continue;
        }
        let path = entry.path()?.to_string_lossy().replace('\\', "/");
        let Some((_, path)) = path.split_once('/') else {
            continue;
        };
        if path.is_empty() || !wanted(path) {
            continue;
        }
        if entry.header().size()? > knobas_core::code_text::SIZE_CAP {
            continue;
        }
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes)?;
        each(path.to_owned(), bytes);
    }
    Ok(())
}
