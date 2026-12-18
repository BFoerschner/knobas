//! A code host's archive of a tree, unpacked for the files pass (#2700).
//!
//! A forge's archive is untrusted bytes. A built-in forge's archive read
//! (Gitea's) and an adapter's (`trees.read-archive`, which the WASM host
//! spools) both land as an anonymous temporary file, and both are unpacked
//! here, so the limits on what an archive can make knobas hold are written
//! once: each path handed once, an entry's size as it is read, a cap on the
//! entries that only name another (#2715), and an end to an archive that
//! inflates without bound.
//!
//! The archive's members are read **raw**. Left to itself `tar` reads each
//! GNU long-name, long-link and pax entry whole before it hands over the
//! member after it, so one that declares gigabytes is held before knobas
//! sees it. Raw, it hands such an entry over as a member with its size and
//! nothing read ([`Described`]), and stays the one program that finds where
//! each header is: a second reader that disagreed with it is how a crafted
//! archive gets past a check.

use std::borrow::Cow;
use std::collections::HashSet;
use std::io::{BufRead as _, Read as _, Seek as _};

/// The most a spooled archive unpacks to before the read fails: 4 GiB.
/// That is room for any tree the files pass reads as one archive (at most
/// 1 GiB of files, `knobas_sync::code_files::ARCHIVE_TREE_CAP`) with its
/// headers, and an end to a small archive that inflates without bound.
pub const UNPACKED_CAP: u64 = 4 << 30;

/// The longest GNU long name that is read: 64 KiB. A path a person or a
/// build made is under 4 KiB.
const LONG_NAME_CAP: u64 = 64 << 10;

/// The largest pax entry that is read: 1 MiB. It holds a path and times,
/// and in an adapter's archive it may hold a file's extended attributes.
const PAX_CAP: u64 = 1 << 20;

/// The spooled archive read entry by entry from its start: a tar, gzipped
/// or not. An entry's path loses its first component, the archive's
/// folder; one that is not a regular file, that `wanted` refuses, that is
/// larger than [`crate::code_text::SIZE_CAP`], or whose path was already
/// handed, is skipped unread. So is one whose long name or pax entry is
/// past its cap ([`LONG_NAME_CAP`], [`PAX_CAP`]): its path is not known.
/// Nothing is written to disk: a path is only ever matched against
/// `wanted`, so a `..` in it reaches no file.
///
/// # Errors
///
/// An archive that cannot be read, that unpacks past `cap` bytes (pass
/// [`UNPACKED_CAP`]), or that can't be followed past one of its members: a
/// pax `size` unlike the member's header's, or a sparse member whose map is
/// not in its header. What it handed before then is the caller's to
/// drop.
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
    let mut described = Described::default();
    for entry in archive.entries()?.raw(true) {
        let mut entry = entry?;
        if described.takes(&mut entry)? {
            continue;
        }
        let described = std::mem::take(&mut described);
        described.check_size(entry.size())?;
        check_sparse(entry.header())?;
        if entry.header().entry_type() != tar::EntryType::Regular {
            continue;
        }
        let Some(path) = described.path(entry.header()) else {
            continue;
        };
        let Some((_, path)) = path.split_once('/') else {
            continue;
        };
        if path.is_empty() || handed.contains(path) || !wanted(path) {
            continue;
        }
        // The header's size, which is the size a raw member is read at.
        if entry.size() > crate::code_text::SIZE_CAP {
            continue;
        }
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes)?;
        handed.insert(path.to_owned());
        each(path.to_owned(), bytes);
    }
    described.check_end()
}

/// What the extension entries read so far say of the member after them.
///
/// A path too long for a header stands in an entry before its member: GNU
/// tar's `L` (and `K` for a link's target), or pax's `x`, a list of records.
#[derive(Default)]
struct Described {
    /// The member's path, from an `L` entry.
    long_name: Option<Extension>,
    /// Whether a `K` entry came: [`unpack`] hands no link, so it is unread.
    long_link: bool,
    /// The member's pax records, from an `x` entry.
    pax: Option<Extension>,
}

/// One extension entry.
enum Extension {
    Read(Vec<u8>),
    /// Past its cap: skipped unread.
    TooLarge,
}

impl Extension {
    /// `entry` read whole, or left unread where it declares more than `cap`.
    fn read<R: std::io::Read>(entry: &mut tar::Entry<'_, R>, cap: u64) -> std::io::Result<Self> {
        if entry.size() > cap {
            return Ok(Self::TooLarge);
        }
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes)?;
        Ok(Self::Read(bytes))
    }
}

impl Described {
    /// Whether `entry` is an extension entry, kept here for the member after
    /// it where it is within its cap. A pax global entry speaks for the
    /// whole archive and is skipped: what is kept here still describes the
    /// next member.
    ///
    /// # Errors
    ///
    /// A second entry of one kind before one member, as `tar` refuses it.
    fn takes<R: std::io::Read>(&mut self, entry: &mut tar::Entry<'_, R>) -> std::io::Result<bool> {
        // As `tar` does: an old header's `L` or `x` is no extension entry.
        if entry.header().as_gnu().is_none() && entry.header().as_ustar().is_none() {
            return Ok(false);
        }
        let twice = |kind: &str| {
            Err(std::io::Error::other(format!(
                "two {kind} entries describe one member of the archive"
            )))
        };
        match entry.header().entry_type() {
            tar::EntryType::GNULongName => {
                if self.long_name.is_some() {
                    return twice("long name");
                }
                self.long_name = Some(Extension::read(entry, LONG_NAME_CAP)?);
            }
            tar::EntryType::GNULongLink => {
                if self.long_link {
                    return twice("long link");
                }
                self.long_link = true;
            }
            tar::EntryType::XHeader => {
                if self.pax.is_some() {
                    return twice("pax");
                }
                self.pax = Some(Extension::read(entry, PAX_CAP)?);
            }
            tar::EntryType::XGlobalHeader => {}
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// The path of the member `header` heads, in the order `tar` takes it: its
    /// long name, else its pax `path`, else the header's. `None` where an
    /// entry that may hold it was past its cap.
    fn path(&self, header: &tar::Header) -> Option<String> {
        let bytes = match (&self.long_name, &self.pax) {
            (Some(Extension::TooLarge), _) | (_, Some(Extension::TooLarge)) => return None,
            (Some(Extension::Read(name)), _) => {
                Cow::Borrowed(name.strip_suffix(&[0]).unwrap_or(name))
            }
            (None, Some(Extension::Read(records))) => pax_values(records, b"path")
                .next()
                .map_or_else(|| header.path_bytes(), Cow::Borrowed),
            (None, None) => header.path_bytes(),
        };
        Some(String::from_utf8_lossy(&bytes).replace('\\', "/"))
    }

    /// Holds the member's pax `size`, where it has one, to `size`, its
    /// header's. `tar` reads a raw member at its header's size and looks
    /// for the next header after it, so past a member whose two sizes
    /// differ what it takes for headers may be a file's bytes. Every `size`
    /// record is held, not the first alone: readers differ in which of two
    /// they take. `git archive` writes one only for a file of 8 GiB or more.
    ///
    /// A pax entry past its cap is unread, so a `size` in it is not held.
    /// What follows its member then either fails as no header or is read as
    /// members the archive could as well have named openly, each held to
    /// every limit here.
    fn check_size(&self, size: u64) -> std::io::Result<()> {
        let Some(Extension::Read(records)) = &self.pax else {
            return Ok(());
        };
        for value in pax_values(records, b"size") {
            let pax = std::str::from_utf8(value)
                .ok()
                .and_then(|text| text.parse::<u64>().ok());
            if pax != Some(size) {
                let pax = pax.map_or_else(|| "no number".to_owned(), |pax| pax.to_string());
                return Err(std::io::Error::other(format!(
                    "a member's pax size is {pax} where its header's is {size}"
                )));
            }
        }
        Ok(())
    }

    /// An archive that ends on an extension entry was cut short, or lies.
    fn check_end(&self) -> std::io::Result<()> {
        if self.long_name.is_some() || self.long_link || self.pax.is_some() {
            return Err(std::io::Error::other(
                "no member follows the archive's last extension entry",
            ));
        }
        Ok(())
    }
}

/// Every value `records`, a pax entry's bytes, gives `key`, in their order.
/// Each line is handed to `tar`'s reader by itself: over the whole entry it
/// stops at the first blank line, which a value may hold, and a `size` after
/// one would go unseen.
fn pax_values<'r>(records: &'r [u8], key: &'static [u8]) -> impl Iterator<Item = &'r [u8]> {
    records
        .split(|byte| *byte == b'\n')
        .flat_map(tar::PaxExtensions::new)
        .flatten()
        .filter(move |record| record.key_bytes() == key)
        .map(|record| record.value_bytes())
}

/// A GNU sparse member is skipped as no regular file, but one whose map runs
/// on past its header has blocks of it between the header and the data that
/// its size does not count, so `tar` reading raw would look for the next
/// header that far too early. `tar` takes a flag of 1 for a map that runs
/// on and GNU tar any but 0, so any but 0 fails. A sparse member with no GNU
/// header, which holds no map to read, fails as it does in `tar`.
fn check_sparse(header: &tar::Header) -> std::io::Result<()> {
    let followed = !header.entry_type().is_gnu_sparse()
        || header.as_gnu().is_some_and(|gnu| gnu.isextended == [0]);
    if followed {
        return Ok(());
    }
    Err(std::io::Error::other(
        "the archive can't be read past a sparse member whose map is not in its header",
    ))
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

    /// A raw member: `kind`'s header as `size` long, then `bytes` padded to
    /// a block, whatever `size` says.
    fn member(kind: tar::EntryType, path: &str, size: u64, bytes: &[u8]) -> Vec<u8> {
        let mut header = match kind {
            tar::EntryType::GNULongName
            | tar::EntryType::GNULongLink
            | tar::EntryType::GNUSparse => tar::Header::new_gnu(),
            _ => tar::Header::new_ustar(),
        };
        header.set_entry_type(kind);
        header.set_path(path).expect("a path");
        header.set_size(size);
        header.set_mode(0o644);
        header.set_cksum();
        let mut member = header.as_bytes().to_vec();
        member.extend_from_slice(bytes);
        member.resize(member.len().next_multiple_of(512), 0);
        member
    }

    /// A regular file at `path` holding `bytes`.
    fn file(path: &str, bytes: &[u8]) -> Vec<u8> {
        member(tar::EntryType::Regular, path, bytes.len() as u64, bytes)
    }

    /// An extension entry of `kind` holding `bytes`.
    fn extension(kind: tar::EntryType, bytes: &[u8]) -> Vec<u8> {
        member(kind, "extension", bytes.len() as u64, bytes)
    }

    /// A pax record, `<length> <key>=<value>\n`, its length its own.
    fn record(key: &str, value: &str) -> Vec<u8> {
        let rest = format!(" {key}={value}\n");
        let mut length = rest.len() + 1;
        while length != rest.len() + length.to_string().len() {
            length = rest.len() + length.to_string().len();
        }
        format!("{length}{rest}").into_bytes()
    }

    /// `members` one after another and a tar's two zero blocks, spooled.
    fn planted(members: &[Vec<u8>]) -> std::fs::File {
        let mut tar = members.concat();
        tar.extend_from_slice(&[0; 1024]);
        spool_of(&tar)
    }

    /// `bytes` as a spool, with nothing after them.
    fn spool_of(bytes: &[u8]) -> std::fs::File {
        let mut file = tempfile::tempfile().expect("a spool");
        file.write_all(bytes).expect("spooled");
        file
    }

    /// The unpack of `spool`, every path `wanted` was asked about and every
    /// path handed.
    fn asked(spool: std::fs::File) -> (std::io::Result<()>, Vec<String>, Vec<String>) {
        let asked = std::sync::Mutex::new(Vec::new());
        let mut got = Vec::new();
        let answer = unpack(
            spool,
            64 << 20,
            &|path| {
                asked.lock().unwrap().push(path.to_owned());
                true
            },
            &mut |path, _| got.push(path),
        );
        (answer, asked.into_inner().unwrap(), got)
    }

    /// A long name that declares 8 MiB (#2715): it is skipped with the
    /// member it describes, whose own header names only the path's start,
    /// and the member after that one is handed. Nothing asks about the
    /// path.
    #[test]
    fn a_long_name_past_its_cap_skips_the_member_it_describes() {
        let mut name = b"top/".to_vec();
        name.resize(8 << 20, b'n');
        let (answer, asked, got) = asked(planted(&[
            extension(tar::EntryType::GNULongName, &name),
            file("top/nnnn", b"described\n"),
            file("top/README.md", b"r\n"),
        ]));
        answer.expect("unpacked");
        assert_eq!(asked, ["README.md"]);
        assert_eq!(got, ["README.md"]);
    }

    /// The same of a pax entry past its cap, whose `path` nobody reads.
    #[test]
    fn a_pax_entry_past_its_cap_skips_the_member_it_describes() {
        let mut pax = record("path", "top/described.txt");
        pax.extend_from_slice(&record("SCHILY.xattr.user.big", &"x".repeat(8 << 20)));
        let (answer, asked, got) = asked(planted(&[
            extension(tar::EntryType::XHeader, &pax),
            file("top/cut", b"described\n"),
            file("top/README.md", b"r\n"),
        ]));
        answer.expect("unpacked");
        assert_eq!(asked, ["README.md"]);
        assert_eq!(got, ["README.md"]);
    }

    /// The caps to the byte: 64 KiB of long name and 1 MiB of pax entry are
    /// read, and one byte more of either is not.
    #[test]
    fn an_extension_entry_is_read_up_to_its_cap() {
        let long = |length: usize| {
            let mut name = b"top/".to_vec();
            name.resize(length, b'n');
            extension(tar::EntryType::GNULongName, &name)
        };
        let pax = |length: usize| {
            let mut pax = record("path", "top/described.txt");
            let room = length - pax.len();
            let value = 2 * room - record("comment", &"x".repeat(room)).len();
            pax.extend_from_slice(&record("comment", &"x".repeat(value)));
            assert_eq!(pax.len(), length);
            extension(tar::EntryType::XHeader, &pax)
        };
        for (entry, read) in [
            (long(64 << 10), true),
            (long((64 << 10) + 1), false),
            (pax(1 << 20), true),
            (pax((1 << 20) + 1), false),
        ] {
            let (answer, asked, _) = asked(planted(&[entry, file("top/cut", b"d\n")]));
            answer.expect("unpacked");
            assert_eq!(asked.len(), usize::from(read));
            assert!(!asked.contains(&"cut".to_owned()), "the header's own path");
        }
    }

    /// A member's path is its long name where it has one, else its pax
    /// `path`, else its header's, and an extension entry describes the next
    /// member only.
    #[test]
    fn a_member_s_path_is_its_long_name_then_its_pax_path() {
        let long = || extension(tar::EntryType::GNULongName, b"top/long\0");
        let pax = || extension(tar::EntryType::XHeader, &record("path", "top/pax"));
        let (answer, asked, _) = asked(planted(&[
            pax(),
            long(),
            file("top/one", b"1\n"),
            pax(),
            file("top/two", b"2\n"),
            file("top/three", b"3\n"),
        ]));
        answer.expect("unpacked");
        assert_eq!(asked, ["long", "pax", "three"]);
    }

    /// A chain of extension entries that names one member twice fails the
    /// archive, whichever of the two is past its cap, and so does one with
    /// no member after it.
    #[test]
    fn two_extension_entries_of_a_kind_fail_the_archive() {
        let member = || file("top/a", b"a\n");
        let huge = vec![b'n'; 2 << 20];
        for (kind, says) in [
            (tar::EntryType::GNULongName, "two long name entries"),
            (tar::EntryType::GNULongLink, "two long link entries"),
            (tar::EntryType::XHeader, "two pax entries"),
        ] {
            let small = || extension(kind, &record("path", "top/b"));
            for chain in [
                vec![small(), small(), member()],
                vec![extension(kind, &huge), small(), member()],
                vec![small(), extension(kind, &huge), member()],
            ] {
                let (answer, asked, _) = asked(planted(&chain));
                let error = answer.expect_err("two of a kind");
                assert!(error.to_string().contains(says), "{error}");
                assert!(asked.is_empty(), "{asked:?}");
            }
            for last in [small(), extension(kind, &huge)] {
                let (answer, _, _) = asked(planted(&[member(), last]));
                let error = answer.expect_err("nothing described");
                assert!(error.to_string().contains("no member follows"), "{error}");
            }
        }
    }

    /// A long link and a global pax entry are skipped and say nothing of
    /// the member after them, and a global entry between an extension entry
    /// and its member takes nothing from that member.
    #[test]
    fn a_long_link_and_a_global_entry_are_skipped() {
        let global = || extension(tar::EntryType::XGlobalHeader, &record("path", "top/g"));
        let (answer, asked, got) = asked(planted(&[
            global(),
            extension(tar::EntryType::GNULongLink, b"top/elsewhere\0"),
            file("top/a", b"a\n"),
            extension(tar::EntryType::GNULongName, b"top/long\0"),
            global(),
            file("top/b", b"b\n"),
        ]));
        answer.expect("unpacked");
        assert_eq!(asked, ["a", "long"]);
        assert_eq!(got, ["a", "long"]);
    }

    /// A member is read at its header's size. A pax `size` that repeats it
    /// changes nothing; one that says anything else fails the archive
    /// (#2715), for past such a member the stream can't be followed: one
    /// reader's file is another's headers. An archive that plants a second
    /// file inside the first one's bytes hands neither.
    #[test]
    fn a_pax_size_unlike_the_header_s_fails_the_archive() {
        let sized = |size: &str| extension(tar::EntryType::XHeader, &record("size", size));
        let (answer, _, got) = asked(planted(&[
            sized("2"),
            file("top/a", b"a\n"),
            file("top/README.md", b"r\n"),
        ]));
        answer.expect("the header's own size");
        assert_eq!(got, ["a", "README.md"]);

        let hidden = file("top/hidden", b"h\n");
        for (size, header, bytes) in [
            (hidden.len().to_string().as_str(), 0, &hidden[..]),
            ("0", 2, &b"a\n"[..]),
            ("524289", 2, &b"a\n"[..]),
            ("two", 2, &b"a\n"[..]),
            ("", 2, &b"a\n"[..]),
        ] {
            let (answer, asked, _) = asked(planted(&[
                sized(size),
                member(tar::EntryType::Regular, "top/a", header, bytes),
                file("top/README.md", b"r\n"),
            ]));
            let error = answer.expect_err("a size that differs");
            assert!(error.to_string().contains("pax size"), "{size}: {error}");
            assert!(asked.is_empty(), "{size}: {asked:?}");
        }

        // The second of two sizes lies, and the size of a member nobody
        // would read.
        let mut twice = record("size", "2");
        twice.extend_from_slice(&record("size", "3"));
        // One after a blank line, where `tar`'s own reader stops.
        let mut blank = record("comment", "a\n");
        blank.extend_from_slice(&record("size", "3"));
        for members in [
            [
                extension(tar::EntryType::XHeader, &twice),
                file("top/a", b"a\n"),
            ],
            [
                extension(tar::EntryType::XHeader, &blank),
                file("top/a", b"a\n"),
            ],
            [
                sized("512"),
                member(tar::EntryType::Symlink, "top/link", 0, b""),
            ],
        ] {
            let (answer, _, _) = asked(planted(&members));
            let error = answer.expect_err("a size that differs");
            assert!(error.to_string().contains("pax size"), "{error}");
        }
    }

    /// A GNU sparse member is no regular file and is skipped. One whose map
    /// runs on past its header puts bytes before its data that its size
    /// does not count, so the archive fails rather than read on from the
    /// wrong place.
    #[test]
    fn a_sparse_member_is_skipped_or_fails_the_archive() {
        let sparse = |extended: u8| {
            let mut header = tar::Header::new_gnu();
            header.set_entry_type(tar::EntryType::GNUSparse);
            header.set_path("top/sparse").expect("a path");
            header.set_size(2);
            header.set_mode(0o644);
            let gnu = header.as_gnu_mut().expect("a GNU header");
            gnu.realsize[..12].copy_from_slice(b"00000000002\0");
            gnu.sparse[0].offset.copy_from_slice(b"00000000000\0");
            gnu.sparse[0].numbytes.copy_from_slice(b"00000000002\0");
            gnu.isextended[0] = extended;
            header.set_cksum();
            let mut member = header.as_bytes().to_vec();
            if extended != 0 {
                member.extend_from_slice(&[0; 512]);
            }
            member.extend_from_slice(b"s\n");
            member.resize(member.len().next_multiple_of(512), 0);
            member
        };
        let readme = || file("top/README.md", b"r\n");
        let (answer, _, got) = asked(planted(&[sparse(0), readme()]));
        answer.expect("unpacked");
        assert_eq!(got, ["README.md"]);

        for extended in [1, b'1'] {
            let (answer, _, got) = asked(planted(&[sparse(extended), readme()]));
            let error = answer.expect_err("the stream can't be followed");
            assert!(error.to_string().contains("sparse"), "{error}");
            assert!(got.is_empty(), "{got:?}");
        }
    }

    /// An archive cut short inside a member fails: in a header, in an
    /// extension entry, between one and the member it describes, and in a
    /// member's bytes. One cut between two members ends there, as a tar
    /// without its zero blocks does.
    #[test]
    fn an_archive_cut_short_fails() {
        let long = extension(tar::EntryType::GNULongName, &[b'n'; 600]);
        let tar = [long, file("top/a", &[b'a'; 600])].concat();
        for at in [
            1, 100, 511, 512, 700, 1535, 1536, 1600, 2047, 2048, 2100, 3071,
        ] {
            let (answer, _, _) = asked(spool_of(&tar[..at]));
            assert!(answer.is_err(), "cut at {at}");
        }
        let (answer, _, _) = asked(spool_of(&tar));
        answer.expect("whole, without the zero blocks");
    }

    /// The archives the real tars make of one tree (`tests/fixtures/archives`)
    /// unpack to its files, in GNU and in pax form: paths over 100 bytes,
    /// paths that are not ASCII, and both at once.
    #[test]
    fn long_and_non_ascii_names_from_the_real_tars_unpack() {
        let expected: BTreeMap<String, Vec<Vec<u8>>> = [
            ("z.txt".to_owned(), "short\n"),
            (
                "Straßen/Überführung/größe-日本.txt".to_owned(),
                "non-ascii\n",
            ),
            (format!("Straßen/{}.txt", "ü".repeat(70)), "both\n"),
            (
                format!("{}/{}.txt", "d".repeat(60), "f".repeat(120)),
                "long\n",
            ),
        ]
        .into_iter()
        .map(|(path, text)| (path, vec![text.as_bytes().to_vec()]))
        .collect();
        for (name, archive) in [
            (
                "bsdtar-gnutar",
                &include_bytes!("../tests/fixtures/archives/bsdtar-gnutar.tar.gz")[..],
            ),
            (
                "bsdtar-pax",
                &include_bytes!("../tests/fixtures/archives/bsdtar-pax.tar.gz")[..],
            ),
            (
                "gnutar-gnu",
                &include_bytes!("../tests/fixtures/archives/gnutar-gnu.tar.gz")[..],
            ),
            (
                "gnutar-pax",
                &include_bytes!("../tests/fixtures/archives/gnutar-pax.tar.gz")[..],
            ),
        ] {
            let (answer, got) = unpacked(spool_of(archive), 1 << 20);
            answer.unwrap_or_else(|error| panic!("{name}: {error}"));
            assert_eq!(got, expected, "{name}");
        }
    }

    /// What a forge sends is `git archive`'s tar: a global entry that holds
    /// the commit, then a pax entry before each path too long for a header.
    #[test]
    fn a_git_archive_with_long_paths_unpacks() {
        let dir = tempfile::tempdir().expect("a directory");
        let git = |args: &[&str]| {
            let out = std::process::Command::new("git")
                .arg("-C")
                .arg(dir.path())
                // Nothing of the caller's repository or configuration.
                .env_remove("GIT_DIR")
                .env_remove("GIT_WORK_TREE")
                .env_remove("GIT_INDEX_FILE")
                .env("GIT_CONFIG_GLOBAL", "/dev/null")
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .env("GIT_AUTHOR_DATE", "2026-12-18T12:00:00Z")
                .env("GIT_COMMITTER_DATE", "2026-12-18T12:00:00Z")
                .args(["-c", "user.name=knobas test"])
                .args(["-c", "user.email=test@knobas.invalid"])
                .args(["-c", "commit.gpgsign=false", "-c", "core.autocrlf=false"])
                .args(args)
                .output()
                .expect("git runs");
            assert!(
                out.status.success(),
                "git {args:?}: {}",
                String::from_utf8_lossy(&out.stderr)
            );
            out.stdout
        };
        let long = format!("docs/{}.txt", "n".repeat(120));
        let accented = format!("docs/{}.txt", "ü".repeat(60));
        std::fs::create_dir(dir.path().join("docs")).expect("a folder");
        git(&["init", "--quiet"]);
        for path in ["README.md", &long, &accented] {
            std::fs::write(dir.path().join(path), format!("{path}\n")).expect("a file");
        }
        git(&["add", "--all"]);
        git(&["commit", "--quiet", "--message", "long paths"]);
        let tar = git(&["archive", "--format=tar", "--prefix=repo/", "HEAD"]);
        assert_eq!(tar[156], b'g', "a global entry first");

        let (answer, got) = unpacked(spool_of(&tar), 1 << 20);
        answer.expect("unpacked");
        let expected = ["README.md", &long, &accented]
            .map(|path| (path.to_owned(), vec![format!("{path}\n").into_bytes()]));
        assert_eq!(got, expected.into());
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
