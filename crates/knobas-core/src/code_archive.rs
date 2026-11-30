//! A code host's archive of a tree, unpacked for the files pass (#2700).
//!
//! A forge's archive is untrusted bytes. A built-in forge's archive read
//! (Gitea's) and an adapter's (`trees.read-archive`, which the WASM host
//! spools) both land as an anonymous temporary file, and both are unpacked
//! here, so the limits on what an archive can make knobas hold are written
//! once: each path handed once, an entry's size as it is read, and an end
//! to an archive that inflates without bound.

use std::collections::HashSet;
use std::io::{BufRead as _, Read as _, Seek as _};

/// The most a spooled archive unpacks to before the read fails: 4 GiB.
/// That is room for any tree the files pass reads as one archive (at most
/// 1 GiB of files, `knobas_sync::code_files::ARCHIVE_TREE_CAP`) with its
/// headers, and an end to a small archive that inflates without bound.
pub const UNPACKED_CAP: u64 = 4 << 30;

/// The spooled archive read entry by entry from its start: a tar, gzipped
/// or not. An entry's path loses its first component, the archive's
/// folder; one that is not a regular file, that `wanted` refuses, that is
/// larger than [`crate::code_text::SIZE_CAP`], or whose path was already
/// handed, is skipped unread. Nothing is written to disk: a path is only
/// ever matched against `wanted`, so a `..` in it reaches no file.
///
/// # Errors
///
/// An archive that cannot be read, or that unpacks past `cap` bytes (pass
/// [`UNPACKED_CAP`]); what it handed before then is the caller's to drop.
pub fn unpack(
    mut spool: std::fs::File,
    cap: u64,
    wanted: &(dyn for<'p> Fn(&'p str) -> bool + Sync),
    each: &mut (dyn FnMut(String, Vec<u8>) + Send),
) -> std::io::Result<()> {
    spool.rewind()?;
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
        if entry.size() > crate::code_text::SIZE_CAP {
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
    use std::io::Write as _;

    use super::unpack;

    /// A tar of `entries` (path, bytes), gzipped when `gzip`, spooled and
    /// left at its end, as a spool is once written.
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
        file
    }

    fn unpacked(
        spool: std::fs::File,
        cap: u64,
    ) -> (std::io::Result<()>, BTreeMap<String, Vec<Vec<u8>>>) {
        let mut got: BTreeMap<String, Vec<Vec<u8>>> = BTreeMap::new();
        let mut each = |path: String, bytes: Vec<u8>| got.entry(path).or_default().push(bytes);
        let answer = unpack(spool, cap, &|_| true, &mut each);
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

    /// An entry's size is the one it is read at: a pax `size` past
    /// [`crate::code_text::SIZE_CAP`] skips the entry, though its raw header
    /// says it is empty, and the entry after it still reads.
    #[test]
    fn a_pax_size_past_the_size_cap_skips_the_entry() {
        let big = vec![b'x'; usize::try_from(crate::code_text::SIZE_CAP).unwrap() + 1];
        let mut builder = tar::Builder::new(Vec::new());
        builder
            .append_pax_extensions([("size", big.len().to_string().as_bytes())])
            .expect("a pax header");
        let mut header = tar::Header::new_ustar();
        header.set_path("top/big.json").expect("a path");
        header.set_size(0);
        header.set_mode(0o644);
        header.set_cksum();
        builder.append(&header, &big[..]).expect("the entry");
        let mut header = tar::Header::new_gnu();
        header.set_size(2);
        header.set_mode(0o644);
        header.set_cksum();
        builder
            .append_data(&mut header, "top/README.md", &b"r\n"[..])
            .expect("an entry");
        let mut spool = tempfile::tempfile().expect("a spool");
        spool
            .write_all(&builder.into_inner().expect("a tar"))
            .expect("spooled");

        let (answer, got) = unpacked(spool, 8 << 20);
        answer.expect("unpacked");
        assert!(!got.contains_key("big.json"), "past the size cap");
        assert_eq!(got["README.md"], [b"r\n".to_vec()]);
    }

    /// A plain tar reads as a gzipped one does: an adapter may answer
    /// either.
    #[test]
    fn an_uncompressed_tar_is_read() {
        let spool = spooled(&[("top/src/lib.rs", b"fn f() {}\n")], false);
        let (answer, got) = unpacked(spool, 1 << 20);
        answer.expect("unpacked");
        assert_eq!(got["src/lib.rs"], [b"fn f() {}\n".to_vec()]);
    }
}
