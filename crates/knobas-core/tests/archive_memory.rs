//! What an untrusted archive can make [`code_archive::unpack`] hold (#2715),
//! measured as what is allocated while it reads. A binary of its own,
//! because it swaps the global allocator for one that counts: that a lying
//! archive fails, or that its path is never asked about, does not say the
//! host never held it.

use std::alloc::{GlobalAlloc, Layout, System};
use std::io::{Read as _, Write as _};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use knobas_core::code_archive::{UNPACKED_CAP, unpack};

/// System's allocator, which counts the bytes live and the most there were.
struct Counting;

static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
/// One measurement at a time: the tests in this binary take turns.
static TURN: Mutex<()> = Mutex::new(());

// SAFETY: every call is passed to `System` unchanged; only counters move.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let live = LIVE.fetch_add(layout.size(), Ordering::SeqCst) + layout.size();
        PEAK.fetch_max(live, Ordering::SeqCst);
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size(), Ordering::SeqCst);
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// What one lying extension entry declares, and holds: 8 MiB.
const DECLARED: u64 = 8 << 20;
/// The most an unpack may allocate over a skipped entry: its read buffers
/// and the small file beside it, far under the 1 MiB a pax entry may have.
const MOST: usize = 512 << 10;

fn header(kind: tar::EntryType, size: u64) -> tar::Header {
    let mut header = match kind {
        tar::EntryType::XHeader | tar::EntryType::XGlobalHeader => tar::Header::new_ustar(),
        _ => tar::Header::new_gnu(),
    };
    header.set_entry_type(kind);
    header.set_path("lie").expect("a path");
    header.set_mode(0o644);
    header.set_size(size);
    header.set_cksum();
    header
}

/// A `.tar.gz` spool of `extensions`, each [`DECLARED`] long, then the file
/// they describe and `top/README.md`.
fn lying(extensions: &[tar::EntryType]) -> std::fs::File {
    let spool = tempfile::tempfile().expect("a spool");
    let gz = flate2::write::GzEncoder::new(spool, flate2::Compression::fast());
    let mut builder = tar::Builder::new(gz);
    for kind in extensions {
        builder
            .append(
                &header(*kind, DECLARED),
                std::io::repeat(b'a').take(DECLARED),
            )
            .expect("the lie");
    }
    for path in ["top/described.txt", "top/README.md"] {
        let mut header = tar::Header::new_gnu();
        header.set_size(2);
        header.set_mode(0o644);
        builder
            .append_data(&mut header, path, &b"r\n"[..])
            .expect("a file");
    }
    builder
        .into_inner()
        .expect("a tar")
        .finish()
        .expect("gzipped")
}

/// The unpack's answer, the paths `wanted` was asked about, and the most
/// bytes it held above what was held before it.
fn measured(spool: std::fs::File) -> (std::io::Result<()>, Vec<String>, usize) {
    let asked = Mutex::new(Vec::new());
    let before = LIVE.load(Ordering::SeqCst);
    PEAK.store(before, Ordering::SeqCst);
    let answer = unpack(
        spool,
        UNPACKED_CAP,
        &|path| {
            // Only a path's start is kept, so the witness weighs nothing.
            asked
                .lock()
                .unwrap()
                .push(path.chars().take(64).collect::<String>());
            true
        },
        &mut |_, _| {},
    );
    let held = PEAK.load(Ordering::SeqCst).saturating_sub(before);
    (answer, asked.into_inner().unwrap(), held)
}

/// A long name and a pax entry past their caps are skipped unread with the
/// member each describes; a long link and a global entry are skipped unread
/// whatever their size, and the member after them is handed.
#[test]
fn an_extension_entry_past_its_cap_is_never_held() {
    let _turn = TURN.lock().unwrap();
    for (kind, described) in [
        (tar::EntryType::GNULongName, false),
        (tar::EntryType::XHeader, false),
        (tar::EntryType::GNULongLink, true),
        (tar::EntryType::XGlobalHeader, true),
    ] {
        let (answer, asked, held) = measured(lying(&[kind]));
        assert!(held < MOST, "{kind:?}: {held} bytes held");
        answer.unwrap_or_else(|error| panic!("{kind:?}: {error}"));
        let expected: &[&str] = if described {
            &["described.txt", "README.md"]
        } else {
            &["README.md"]
        };
        assert_eq!(asked, expected, "{kind:?}");
    }
}

/// Every extension entry before one member, each past its cap: none is
/// held, so a chain adds nothing.
#[test]
fn a_chain_of_extension_entries_is_never_held() {
    let _turn = TURN.lock().unwrap();
    let (answer, asked, held) = measured(lying(&[
        tar::EntryType::XGlobalHeader,
        tar::EntryType::XHeader,
        tar::EntryType::GNULongLink,
        tar::EntryType::GNULongName,
    ]));
    assert!(held < MOST, "{held} bytes held");
    answer.expect("unpacked");
    assert_eq!(asked, ["README.md"]);
}

/// A long name or a pax entry that declares almost 4 GiB, over a stream that
/// ends after 8 MiB, fails, and neither what it declares nor what it sends is held.
#[test]
fn a_declared_size_is_not_allocated() {
    let _turn = TURN.lock().unwrap();
    for kind in [tar::EntryType::GNULongName, tar::EntryType::XHeader] {
        let spool = tempfile::tempfile().expect("a spool");
        let mut gz = flate2::write::GzEncoder::new(spool, flate2::Compression::fast());
        gz.write_all(header(kind, 4_000 << 20).as_bytes())
            .expect("a header");
        std::io::copy(&mut std::io::repeat(b'a').take(DECLARED), &mut gz).expect("the lie");
        let (answer, asked, held) = measured(gz.finish().expect("gzipped"));
        assert!(held < MOST, "{kind:?}: {held} bytes held");
        answer.expect_err("cut short");
        assert!(asked.is_empty(), "{kind:?}: {asked:?}");
    }
}
