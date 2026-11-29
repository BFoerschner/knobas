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

use std::collections::HashSet;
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

/// The most a spooled archive unpacks to before the host stops reading it:
/// four times [`ARCHIVE_CAP`]. That is room for any tree the files pass
/// reads as one archive (at most 1 GiB of files) with its headers, and an
/// end to a small archive that inflates without bound.
const UNPACKED_CAP: u64 = 4 * ARCHIVE_CAP;

/// The spooled archive read entry by entry: a tar, gzipped or not. An
/// entry's path loses its first component, the archive's folder; one that
/// is not a regular file, that `wanted` refuses, that is larger than
/// [`knobas_core::code_text::SIZE_CAP`], or whose path was already handed,
/// is skipped unread, as a built-in forge's archive read skips it. Nothing
/// is written to disk: a path is only ever matched against `wanted`, so a
/// `..` in it reaches no file. An archive that unpacks past
/// [`UNPACKED_CAP`] fails, and what it handed is the caller's to drop.
fn unpack(
    spool: std::fs::File,
    wanted: &(dyn for<'p> Fn(&'p str) -> bool + Sync),
    each: &mut (dyn FnMut(String, Vec<u8>) + Send),
) -> std::io::Result<()> {
    unpack_within(spool, UNPACKED_CAP, wanted, each)
}

/// [`unpack`] with the unpacked stream held to `cap` bytes.
fn unpack_within(
    spool: std::fs::File,
    cap: u64,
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
    let mut archive = tar::Archive::new(Capped {
        inner: reader,
        left: cap,
    });
    // Each path once: the same wanted path a thousand times over would
    // otherwise hand a thousand copies, past what reading the files one at
    // a time could hold.
    let mut handed: HashSet<String> = HashSet::new();
    for entry in archive.entries()? {
        let mut entry = entry?;
        if entry.header().entry_type() != tar::EntryType::Regular {
            continue;
        }
        let path = entry.path()?.to_string_lossy().replace('\\', "/");
        let Some((_, path)) = path.split_once('/') else {
            continue;
        };
        if path.is_empty() || handed.contains(path) || !wanted(path) {
            continue;
        }
        // The size the entry is read at, a pax header's where it has one.
        if entry.size() > knobas_core::code_text::SIZE_CAP {
            continue;
        }
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes)?;
        handed.insert(path.to_owned());
        each(path.to_owned(), bytes);
    }
    Ok(())
}

/// A reader that fails once more than `left` bytes come through it, where
/// `Read::take` would end the stream quietly and a cut archive would read
/// as a whole one.
struct Capped<R> {
    inner: R,
    left: u64,
}

impl<R: std::io::Read> std::io::Read for Capped<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        if self.left == 0 {
            let mut probe = [0_u8; 1];
            return match self.inner.read(&mut probe)? {
                0 => Ok(0),
                _ => Err(std::io::Error::other(
                    "the archive unpacks past knobas' cap",
                )),
            };
        }
        let most = buf
            .len()
            .min(usize::try_from(self.left).unwrap_or(usize::MAX));
        let read = self.inner.read(&mut buf[..most])?;
        self.left -= read as u64;
        Ok(read)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::io::{Seek as _, Write as _};

    use super::unpack_within;

    /// A tar of `entries` (path, bytes), gzipped when `gzip`, spooled and
    /// rewound as the archive read leaves it.
    fn spooled(entries: &[(&str, &[u8])], gzip: bool) -> std::fs::File {
        let mut builder = tar::Builder::new(Vec::new());
        for (path, bytes) in entries {
            let mut header = tar::Header::new_gnu();
            header.set_size(bytes.len() as u64);
            header.set_mode(0o644);
            header.set_cksum();
            builder
                .append_data(&mut header, path, *bytes)
                .expect("an entry");
        }
        let tar = builder.into_inner().expect("a tar");
        let bytes = if gzip {
            let mut encoder =
                flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
            encoder.write_all(&tar).expect("gzipped");
            encoder.finish().expect("gzipped")
        } else {
            tar
        };
        let mut file = tempfile::tempfile().expect("a spool");
        file.write_all(&bytes).expect("spooled");
        file.rewind().expect("rewound");
        file
    }

    fn unpacked(
        spool: std::fs::File,
        cap: u64,
    ) -> (std::io::Result<()>, BTreeMap<String, Vec<Vec<u8>>>) {
        let mut got: BTreeMap<String, Vec<Vec<u8>>> = BTreeMap::new();
        let mut each = |path: String, bytes: Vec<u8>| got.entry(path).or_default().push(bytes);
        let answer = unpack_within(spool, cap, &|_| true, &mut each);
        (answer, got)
    }

    /// A path the archive holds twice is handed once, the first time, so
    /// repeating one wanted file cannot fill the host's memory.
    #[test]
    fn a_path_the_archive_holds_twice_is_handed_once() {
        let spool = spooled(
            &[
                ("top/README.md", b"first\n"),
                ("top/README.md", b"second\n"),
                ("top/docs/a.txt", b"a\n"),
            ],
            true,
        );
        let (answer, got) = unpacked(spool, 1 << 20);
        answer.expect("unpacked");
        assert_eq!(got["README.md"], [b"first\n".to_vec()]);
        assert_eq!(got["docs/a.txt"], [b"a\n".to_vec()]);
    }

    /// A small `.tar.gz` that inflates past the cap fails the read, even
    /// where the large entry is one nobody wants: its bytes are inflated to
    /// be skipped.
    #[test]
    fn an_archive_that_inflates_past_the_cap_fails() {
        let zeros = vec![0_u8; 4 << 20];
        let spool = spooled(
            &[("top/zeros.bin", &zeros), ("top/README.md", b"r\n")],
            true,
        );
        assert!(
            spool.metadata().expect("a size").len() < 64 << 10,
            "it compresses"
        );
        let (answer, _) = unpacked(spool, 1 << 20);
        let error = answer.expect_err("past the cap");
        assert!(error.to_string().contains("past knobas' cap"), "{error}");

        let spool = spooled(
            &[("top/zeros.bin", &zeros), ("top/README.md", b"r\n")],
            true,
        );
        let (answer, got) = unpacked(spool, 8 << 20);
        answer.expect("under the cap");
        assert_eq!(got["README.md"], [b"r\n".to_vec()]);
        assert!(!got.contains_key("zeros.bin"), "past the size cap");
    }
}
