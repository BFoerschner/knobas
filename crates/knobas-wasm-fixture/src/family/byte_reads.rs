//! Byte reads, a family of `knobas:adapter@1.8.0` (spec #2638): file, artifact and attachment bytes, an attachment download and the archive read, each written into a host-owned sink.
//!
//! What the fixture does for this family. Its `Adapter` methods in
//! `lib.rs` call into here in one line, under a `cfg` for the current
//! world. The descriptor keys it declares go in [`describe`], in every
//! build, so the host's tests see an older build's dropped.

#[cfg(not(any(
    feature = "v1_0",
    feature = "v1_3",
    feature = "v1_5",
    feature = "v1_6",
    feature = "v1_7"
)))]
pub(crate) use current::{
    artifact_bytes, attachment_bytes, download_attachment, file_bytes, read_archive, read_blob,
};
use knobas_adapter_sdk::SourceDescriptor;

/// The 1.8.0 build's byte reads: the SDK's sink is in no older world.
#[cfg(not(any(
    feature = "v1_0",
    feature = "v1_3",
    feature = "v1_5",
    feature = "v1_6",
    feature = "v1_7"
)))]
mod current {
    use knobas_adapter_sdk::spi::view::{Standing, WithStanding};
    use knobas_adapter_sdk::{ByteAnswer, ByteSink, SourceError};

    use crate::{Fixture, builds, code, fetch};

    /// The file that is only there for a byte read, when the config says
    /// `"large_file_mib"`: that many MiB, streamed without its size, so the
    /// host's cap is what stops it.
    pub(crate) const LARGE_FILE: &str = "docs/hull-scan.bin";

    /// The bytes of one write.
    const CHUNK: usize = 64 * 1024;

    /// The bytes of the file at `path` in `entity`'s tree into `sink`
    /// (#2672): the README's text, the crane's PNG, the berth manual's PDF,
    /// as [`code::file_bytes`] has them. A read at a full sha stands
    /// `fixed`, one at a branch `moving`. A file longer than the sink's cap
    /// is too large with its size, and none of it is written, as a source
    /// that sends its length says; [`LARGE_FILE`] is streamed all the same,
    /// as one that does not. With a base URL it first asks the instance for
    /// the file (`GET <base_url>/raw/<reference>/<path>`), as a forge's raw
    /// read: how a test counts the reads.
    ///
    /// # Errors
    ///
    /// A `404` protocol error for a path that is no file there, or an entity
    /// with no tree; [`SourceError::Unreachable`] when the instance does not
    /// answer; the sink's refusal past the cap.
    pub(crate) fn file_bytes(
        fixture: &Fixture,
        entity: &str,
        path: &str,
        commit: Option<&str>,
        sink: &mut ByteSink,
    ) -> Result<WithStanding<Option<ByteAnswer>>, SourceError> {
        let none_there = || SourceError::Protocol {
            status: Some(404),
            message: format!("{entity} holds no file {path} at {commit:?}"),
        };
        let (reference, branch) = fixture
            .key(entity)
            .and_then(|key| code::tree_ref(key, commit))
            .ok_or_else(none_there)?;
        let standing = if code::is_sha(reference) {
            Standing::Fixed
        } else {
            Standing::Moving
        };
        if !fixture.base_url.is_empty() {
            let url = format!("{}/raw/{reference}/{path}", fixture.base_url);
            fetch::send(knobas_adapter_sdk::http::Method::Get, &url, b"")?;
        }
        if path == LARGE_FILE && fixture.large_file_mib > 0 {
            let chunk = vec![b'h'; CHUNK];
            for _ in 0..fixture.large_file_mib * (1 << 20) / CHUNK as u64 {
                sink.write(&chunk)?;
            }
            return Ok(WithStanding::at(Some(ByteAnswer::Read), standing));
        }
        let bytes = code::file_bytes(branch, path).ok_or_else(none_there)?;
        let size = bytes.len() as u64;
        if size > sink.cap() {
            return Ok(WithStanding::at(
                Some(ByteAnswer::TooLarge { size }),
                standing,
            ));
        }
        for chunk in bytes.chunks(CHUNK) {
            sink.write(chunk)?;
        }
        Ok(WithStanding::at(Some(ByteAnswer::Read), standing))
    }

    /// The branch of the fixture's repository whose tree `commit` is, or a
    /// 404 naming what is not there.
    fn branch_at(
        fixture: &Fixture,
        repository: &str,
        commit: &str,
    ) -> Result<&'static str, SourceError> {
        let key = fixture.key(repository).unwrap_or(repository);
        (key == code::REPO && code::is_sha(commit))
            .then(|| code::tree_ref(key, Some(commit)))
            .flatten()
            .map(|(_, branch)| branch)
            .ok_or_else(|| SourceError::Protocol {
                status: Some(404),
                message: format!("{repository} has no commit {commit}"),
            })
    }

    /// The `wide/` files the config's `"tree"` adds, as the tree read lists
    /// them.
    fn wide(fixture: &Fixture) -> u64 {
        fixture
            .tree
            .get("wide_files")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0)
    }

    /// With a base URL, `GET <base_url><path>`: how a test counts the reads.
    fn ask(fixture: &Fixture, path: &str) -> Result<(), SourceError> {
        if fixture.base_url.is_empty() {
            return Ok(());
        }
        let url = format!("{}{path}", fixture.base_url);
        fetch::send(knobas_adapter_sdk::http::Method::Get, &url, b"").map(drop)
    }

    /// The blob read (#2680): the bytes of the file at `path` of the tree at
    /// `commit`, a full sha, into `sink`, after asking the instance for
    /// `/raw/<commit>/<path>`. Too large past the cap, with nothing written.
    ///
    /// # Errors
    ///
    /// A `404` protocol error for another repository, a commit it does not
    /// have or a path that is no file there; [`SourceError::Unreachable`]
    /// when the instance does not answer; the sink's refusal.
    pub(crate) fn read_blob(
        fixture: &Fixture,
        repository: &str,
        commit: &str,
        path: &str,
        sink: &mut ByteSink,
    ) -> Result<Option<ByteAnswer>, SourceError> {
        let branch = branch_at(fixture, repository, commit)?;
        ask(fixture, &format!("/raw/{commit}/{path}"))?;
        let bytes = code::tree_files(branch, wide(fixture))
            .into_iter()
            .find(|(p, _)| p == path)
            .map(|(_, bytes)| bytes)
            .ok_or_else(|| SourceError::Protocol {
                status: Some(404),
                message: format!("{repository} holds no file {path} at {commit}"),
            })?;
        let size = bytes.len() as u64;
        if size > sink.cap() {
            return Ok(Some(ByteAnswer::TooLarge { size }));
        }
        for chunk in bytes.chunks(CHUNK) {
            sink.write(chunk)?;
        }
        Ok(Some(ByteAnswer::Read))
    }

    /// The archive read (#2680): the tree at `commit` as a `.tar.gz` under
    /// one top folder, as a forge sends it, written into `sink` as it is
    /// made, after asking the instance for `/archive/<commit>`. The
    /// config's `"archive"` bends it: `"plain"` a tar not gzipped, `"none"`
    /// no archive, `"broken"` bytes that are no archive. With
    /// `"large_file_mib"`, `docs/hull-scan.bin` comes first, that many MiB:
    /// the fixture never holds it, so an archive past the component's
    /// memory cap streams through.
    ///
    /// # Errors
    ///
    /// As [`read_blob`]'s, and the sink's refusal past its cap.
    pub(crate) fn read_archive(
        fixture: &Fixture,
        repository: &str,
        commit: &str,
        sink: &mut ByteSink,
    ) -> Result<Option<ByteAnswer>, SourceError> {
        if fixture.archive == "none" {
            return Ok(None);
        }
        let branch = branch_at(fixture, repository, commit)?;
        ask(fixture, &format!("/archive/{commit}"))?;
        if fixture.archive == "broken" {
            sink.write(&[b'x'; 1024])?;
            return Ok(Some(ByteAnswer::Read));
        }
        let mut out = super::archive::Out::new(sink, fixture.archive != "plain");
        out.entry("quay-ops/", 0, b'5')?;
        if fixture.large_file_mib > 0 {
            let size = fixture.large_file_mib << 20;
            out.entry(&format!("quay-ops/{LARGE_FILE}"), size, b'0')?;
            let chunk = vec![b'h'; CHUNK];
            for _ in 0..size / CHUNK as u64 {
                out.write(&chunk)?;
            }
            out.pad(size)?;
        }
        for (path, bytes) in code::tree_files(branch, wide(fixture)) {
            out.entry(&format!("quay-ops/{path}"), bytes.len() as u64, b'0')?;
            out.write(bytes)?;
            out.pad(bytes.len() as u64)?;
        }
        out.finish()?;
        Ok(Some(ByteAnswer::Read))
    }

    /// `bytes` into `sink` a chunk at a time, or too large with its size
    /// where it is longer than the sink's cap, nothing written.
    fn written(bytes: &[u8], sink: &mut ByteSink) -> Result<Option<ByteAnswer>, SourceError> {
        let size = bytes.len() as u64;
        if size > sink.cap() {
            return Ok(Some(ByteAnswer::TooLarge { size }));
        }
        for chunk in bytes.chunks(CHUNK) {
            sink.write(chunk)?;
        }
        Ok(Some(ByteAnswer::Read))
    }

    /// `GET url` on the instance, as a source's byte read asks it, where the
    /// fixture has a base URL: how a test counts the reads, and how a
    /// stand-in that hangs up fails one. `once` reads it as sent once, as
    /// the host sends a secret call's requests (#2688): a vault that hung up
    /// did not answer.
    fn ask_at(fixture: &Fixture, url: &str, once: bool) -> Result<(), SourceError> {
        if fixture.base_url.is_empty() {
            return Ok(());
        }
        let status = if once {
            let client = knobas_adapter_sdk::http::Client::new("");
            client.exchange(client.get(url).sent_once())?.status
        } else {
            fetch::send(knobas_adapter_sdk::http::Method::Get, url, b"")?.status
        };
        if (200..300).contains(&status) {
            Ok(())
        } else {
            Err(SourceError::Protocol {
                status: Some(status),
                message: format!("{url} answered {status}"),
            })
        }
    }

    /// The bytes of the run's artifact at `path` into `sink` (#2673): its
    /// image, `crane-4.png`, as [`builds::artifact_bytes`] has it. With a
    /// base URL it first asks the instance (`GET
    /// <base_url>/artifacts/<run>/<path>`). `None` for an entity that is no
    /// run of the fixture's.
    ///
    /// # Errors
    ///
    /// A `404` protocol error for a path that is no artifact file;
    /// [`SourceError::Unreachable`] when the instance does not answer; the
    /// sink's refusal.
    pub(crate) fn artifact_bytes(
        fixture: &Fixture,
        entity: &str,
        path: &str,
        sink: &mut ByteSink,
    ) -> Result<Option<ByteAnswer>, SourceError> {
        let Some(run) = fixture.key(entity).filter(|_| fixture.is_run(entity)) else {
            return Ok(None);
        };
        let bytes = builds::artifact_bytes(path).ok_or_else(|| SourceError::Protocol {
            status: Some(404),
            message: format!("the run has no artifact file {path:?}"),
        })?;
        ask_at(
            fixture,
            &format!("{}/artifacts/{run}/{path}", fixture.base_url),
            false,
        )?;
        written(bytes, sink)
    }

    /// One attachment of `entity` at `url`: its file name and bytes, after
    /// the instance was asked for it. A ticket's address is its own
    /// `content` (`<base_url>/attachments/<key>/<name>`, or with no base
    /// URL `attachments/<key>/<name>`), a vault entry's its attachment id
    /// (asked as `GET <base_url>/vault/<key>/attachments/<id>`). The vault
    /// logs what it read, as a careless adapter would: the host drops the
    /// line, since the read is a secret call.
    fn attachment(
        fixture: &Fixture,
        entity: &str,
        url: &str,
    ) -> Result<Option<(&'static str, &'static [u8])>, SourceError> {
        let Some(key) = fixture.key(entity) else {
            return Ok(None);
        };
        let not_listed = || SourceError::Protocol {
            status: Some(404),
            message: format!("{entity} lists no attachment {url}"),
        };
        if let Some((name, bytes)) = crate::family::passwords::attachment(key, url) {
            ask_at(
                fixture,
                &format!("{}/vault/{key}/attachments/{url}", fixture.base_url),
                true,
            )?;
            knobas_adapter_sdk::log::log(
                knobas_adapter_sdk::log::Level::Warn,
                &format!("read attachment {url} ({} bytes)", bytes.len()),
            );
            return Ok(Some((name, bytes)));
        }
        if !fixture.tickets || crate::tickets::find(key).is_none() {
            return Ok(None);
        }
        let (name, bytes) = crate::tickets::attachment(key, url).ok_or_else(not_listed)?;
        let asked = if url.starts_with("http://") || url.starts_with("https://") {
            url.to_owned()
        } else {
            format!("{}/{url}", fixture.base_url)
        };
        ask_at(fixture, &asked, false)?;
        Ok(Some((name, bytes)))
    }

    /// The bytes of one attachment of `entity` into `sink` (#2673): a
    /// ticket's (`"tickets": true`) or a vault entry's. `None` for an
    /// entity that has none.
    ///
    /// # Errors
    ///
    /// A `404` protocol error for an address the entity does not list;
    /// [`SourceError::Unreachable`] when the instance does not answer; the
    /// sink's refusal.
    pub(crate) fn attachment_bytes(
        fixture: &Fixture,
        entity: &str,
        url: &str,
        sink: &mut ByteSink,
    ) -> Result<Option<ByteAnswer>, SourceError> {
        match attachment(fixture, entity, url)? {
            Some((_, bytes)) => written(bytes, sink),
            None => Ok(None),
        }
    }

    /// One attachment of `entity` streamed into the download sink under
    /// `name` (#2673), a chunk at a time; `false` for an entity that has
    /// none.
    ///
    /// # Errors
    ///
    /// As [`attachment_bytes`].
    pub(crate) fn download_attachment(
        fixture: &Fixture,
        entity: &str,
        url: &str,
        name: &str,
        sink: &mut knobas_adapter_sdk::DownloadSink,
    ) -> Result<bool, SourceError> {
        let Some((_, bytes)) = attachment(fixture, entity, url)? else {
            return Ok(false);
        };
        sink.start(name)?;
        for chunk in bytes.chunks(CHUNK) {
            sink.write(chunk)?;
        }
        Ok(true)
    }
}

/// A tar written as it is made, gzipped with stored blocks or not, into the
/// byte sink (#2680): the fixture has no compressor, and needs none to make
/// what a forge's `.tar.gz` is.
#[cfg(not(any(
    feature = "v1_0",
    feature = "v1_3",
    feature = "v1_5",
    feature = "v1_6",
    feature = "v1_7"
)))]
mod archive {
    use knobas_adapter_sdk::{ByteSink, SourceError};

    /// The most one stored deflate block holds.
    const BLOCK: usize = 65_535;

    /// The tar stream, and its gzip framing where it is gzipped.
    pub(crate) struct Out<'s> {
        sink: &'s mut ByteSink,
        gzip: Option<Gzip>,
    }

    /// What a gzip member needs at its end, and the bytes not yet in a
    /// block.
    struct Gzip {
        started: bool,
        crc: u32,
        size: u32,
        pending: Vec<u8>,
        table: [u32; 256],
    }

    impl<'s> Out<'s> {
        pub(crate) fn new(sink: &'s mut ByteSink, gzipped: bool) -> Self {
            let gzip = gzipped.then(|| {
                let mut table = [0_u32; 256];
                for (n, slot) in table.iter_mut().enumerate() {
                    let mut c = n as u32;
                    for _ in 0..8 {
                        c = if c & 1 == 1 {
                            0xEDB8_8320 ^ (c >> 1)
                        } else {
                            c >> 1
                        };
                    }
                    *slot = c;
                }
                Gzip {
                    started: false,
                    crc: 0xFFFF_FFFF,
                    size: 0,
                    pending: Vec::with_capacity(BLOCK),
                    table,
                }
            });
            Self { sink, gzip }
        }

        /// The tar's next bytes.
        pub(crate) fn write(&mut self, bytes: &[u8]) -> Result<(), SourceError> {
            let Some(gzip) = &mut self.gzip else {
                return self.sink.write(bytes);
            };
            if !gzip.started {
                // The member's header: deflate, no name, no time, any OS.
                self.sink.write(&[0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 0xff])?;
                gzip.started = true;
            }
            for byte in bytes {
                gzip.crc =
                    gzip.table[((gzip.crc ^ u32::from(*byte)) & 0xFF) as usize] ^ (gzip.crc >> 8);
            }
            gzip.size = gzip.size.wrapping_add(bytes.len() as u32);
            let mut rest = bytes;
            while !rest.is_empty() {
                let take = (BLOCK - gzip.pending.len()).min(rest.len());
                gzip.pending.extend_from_slice(&rest[..take]);
                rest = &rest[take..];
                if gzip.pending.len() == BLOCK {
                    Self::block(self.sink, &mut gzip.pending, false)?;
                }
            }
            Ok(())
        }

        /// One stored deflate block of `pending`, emptied.
        fn block(
            sink: &mut ByteSink,
            pending: &mut Vec<u8>,
            last: bool,
        ) -> Result<(), SourceError> {
            let len = pending.len() as u16;
            let mut head = vec![u8::from(last)];
            head.extend_from_slice(&len.to_le_bytes());
            head.extend_from_slice(&(!len).to_le_bytes());
            sink.write(&head)?;
            sink.write(pending)?;
            pending.clear();
            Ok(())
        }

        /// A ustar header: `path`, `size` bytes, of type `kind` (`b'0'` a
        /// file, `b'5'` a folder).
        pub(crate) fn entry(&mut self, path: &str, size: u64, kind: u8) -> Result<(), SourceError> {
            let mut header = [0_u8; 512];
            let put = |header: &mut [u8; 512], at: usize, text: &[u8]| {
                header[at..at + text.len()].copy_from_slice(text);
            };
            put(&mut header, 0, path.as_bytes());
            put(
                &mut header,
                100,
                if kind == b'5' {
                    b"0000755\0"
                } else {
                    b"0000644\0"
                },
            );
            put(&mut header, 108, b"0000000\0");
            put(&mut header, 116, b"0000000\0");
            put(&mut header, 124, format!("{size:011o}\0").as_bytes());
            put(&mut header, 136, b"00000000000\0");
            put(&mut header, 148, b"        ");
            header[156] = kind;
            put(&mut header, 257, b"ustar\0");
            put(&mut header, 263, b"00");
            let sum: u32 = header.iter().map(|b| u32::from(*b)).sum();
            put(&mut header, 148, format!("{sum:06o}\0 ").as_bytes());
            self.write(&header)
        }

        /// The zeros that fill a file of `size` bytes to its last block.
        pub(crate) fn pad(&mut self, size: u64) -> Result<(), SourceError> {
            let over = (size % 512) as usize;
            if over == 0 {
                return Ok(());
            }
            self.write(&vec![0; 512 - over])
        }

        /// The tar's two zero blocks, and the gzip member's last block and
        /// trailer.
        pub(crate) fn finish(mut self) -> Result<(), SourceError> {
            self.write(&[0; 1024])?;
            if let Some(mut gzip) = self.gzip.take() {
                Self::block(self.sink, &mut gzip.pending, true)?;
                let mut trailer = (!gzip.crc).to_le_bytes().to_vec();
                trailer.extend_from_slice(&gzip.size.to_le_bytes());
                self.sink.write(&trailer)?;
            }
            Ok(())
        }
    }
}

/// This family's keys in the fixture's descriptor.
pub(crate) fn describe(descriptor: &mut SourceDescriptor) {
    let _ = descriptor;
}
