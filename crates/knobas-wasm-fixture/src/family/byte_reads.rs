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
pub(crate) use current::file_bytes;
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

    use crate::{Fixture, code, fetch};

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
            fetch::send(&wasip2::http::types::Method::Get, &url, b"")
                .map_err(SourceError::Unreachable)?;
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
}

/// This family's keys in the fixture's descriptor.
pub(crate) fn describe(descriptor: &mut SourceDescriptor) {
    let _ = descriptor;
}
