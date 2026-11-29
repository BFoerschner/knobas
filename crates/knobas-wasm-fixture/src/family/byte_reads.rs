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
pub(crate) use current::{artifact_bytes, attachment_bytes, download_attachment, file_bytes};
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
    fn ask(fixture: &Fixture, url: &str, once: bool) -> Result<(), SourceError> {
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
        ask(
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
            ask(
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
        ask(fixture, &asked, false)?;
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

/// This family's keys in the fixture's descriptor.
pub(crate) fn describe(descriptor: &mut SourceDescriptor) {
    let _ = descriptor;
}
