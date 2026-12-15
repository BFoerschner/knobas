//! Keeping the credential out of what the instance answers (#1203).
//!
//! The host attaches the credential to a request for the instance, and a
//! server can echo a request's headers back: in a body (an echo endpoint,
//! an error page that quotes the request) or in a header. So every response
//! from the instance reaches the component with each spelling of the
//! secret the host sent replaced by [`REDACTED`], in the body as it streams
//! and in the headers, and a header holding one dropped whole.

use std::pin::Pin;
use std::task::{Context, Poll};

use bytes::Bytes;
use http_body::{Body, Frame};

/// What a spelling of the secret becomes.
pub const REDACTED: &[u8] = b"[redacted]";

/// The spellings of a secret to take out, longest first.
#[derive(Debug, Clone, Default)]
pub struct Needles(Vec<Vec<u8>>);

impl Needles {
    /// Every non-empty spelling in `spellings`, without repeats.
    #[must_use]
    pub fn new(spellings: impl IntoIterator<Item = String>) -> Self {
        let mut needles: Vec<Vec<u8>> = spellings
            .into_iter()
            .filter(|s| !s.is_empty())
            .map(String::into_bytes)
            .collect();
        needles.sort_by_key(|n| std::cmp::Reverse(n.len()));
        needles.dedup();
        Self(needles)
    }

    fn longest(&self) -> usize {
        self.0.first().map_or(0, Vec::len)
    }

    /// Whether `bytes` holds any spelling.
    #[must_use]
    pub fn found_in(&self, bytes: &[u8]) -> bool {
        self.0
            .iter()
            .any(|n| bytes.windows(n.len()).any(|w| w == n.as_slice()))
    }

    /// `text` with every spelling replaced by [`REDACTED`]: words the host
    /// makes of a call, such as an error, before they reach a log, and a
    /// component's log line, which a component that holds the `credential`
    /// permission could write the secret into (#2664).
    #[must_use]
    pub fn redact_text(&self, text: &str) -> String {
        if !self.found_in(text.as_bytes()) {
            return text.to_owned();
        }
        let mut out = Vec::with_capacity(text.len());
        self.redact(text.as_bytes(), &mut out, true);
        String::from_utf8_lossy(&out).into_owned()
    }

    /// `error` with every spelling taken out of its words, variant for
    /// variant ([`Self::redact_text`]); a status and a moved revision carry
    /// none. Every way a component's error reaches the host's log goes
    /// through here: [`crate::convert::error_from`] for the source's secret,
    /// and the passwords family for the values a secret call carried.
    #[must_use]
    pub fn redact_error(&self, error: knobas_source::SourceError) -> knobas_source::SourceError {
        map_error_words(error, |words| self.redact_text(words))
    }

    /// Redact `buf` into `out`. Unless `last`, stop where fewer bytes are
    /// left than the longest spelling, and answer where: those bytes may be
    /// the start of a spelling that the next chunk completes.
    fn redact(&self, buf: &[u8], out: &mut Vec<u8>, last: bool) -> usize {
        let keep = self.longest().saturating_sub(1);
        let mut at = 0;
        while at < buf.len() {
            if !last && buf.len() - at <= keep {
                return at;
            }
            if let Some(needle) = self.0.iter().find(|n| buf[at..].starts_with(n)) {
                out.extend_from_slice(REDACTED);
                at += needle.len();
            } else {
                out.push(buf[at]);
                at += 1;
            }
        }
        at
    }
}

/// A response body with every spelling of the secret replaced, across
/// chunk boundaries. Trailers are dropped: nothing knobas hosts reads them,
/// and a trailer could carry the secret as a header does.
pub struct RedactedBody<B> {
    inner: B,
    needles: Needles,
    /// Bytes held back from the last chunk.
    carry: Vec<u8>,
    done: bool,
}

impl<B> RedactedBody<B> {
    pub fn new(inner: B, needles: Needles) -> Self {
        Self {
            inner,
            needles,
            carry: Vec::new(),
            done: false,
        }
    }
}

impl<B> Body for RedactedBody<B>
where
    B: Body<Data = Bytes> + Unpin,
{
    type Data = Bytes;
    type Error = B::Error;

    fn poll_frame(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, Self::Error>>> {
        let this = self.get_mut();
        loop {
            if this.done {
                return Poll::Ready(None);
            }
            match Pin::new(&mut this.inner).poll_frame(cx) {
                Poll::Pending => return Poll::Pending,
                Poll::Ready(Some(Err(error))) => return Poll::Ready(Some(Err(error))),
                Poll::Ready(Some(Ok(frame))) => {
                    let Ok(data) = frame.into_data() else {
                        continue;
                    };
                    this.carry.extend_from_slice(&data);
                    let mut out = Vec::with_capacity(this.carry.len());
                    let used = this.needles.redact(&this.carry, &mut out, false);
                    this.carry.drain(..used);
                    if !out.is_empty() {
                        return Poll::Ready(Some(Ok(Frame::data(Bytes::from(out)))));
                    }
                }
                Poll::Ready(None) => {
                    this.done = true;
                    let mut out = Vec::with_capacity(this.carry.len());
                    this.needles.redact(&this.carry, &mut out, true);
                    this.carry.clear();
                    if !out.is_empty() {
                        return Poll::Ready(Some(Ok(Frame::data(Bytes::from(out)))));
                    }
                }
            }
        }
    }
}

/// `error` with `clean` applied to its words, variant for variant; a status
/// and a moved revision carry none.
pub fn map_error_words(
    error: knobas_source::SourceError,
    clean: impl Fn(&str) -> String,
) -> knobas_source::SourceError {
    use knobas_source::SourceError;
    match error {
        SourceError::Unreachable(detail) => SourceError::Unreachable(clean(&detail)),
        SourceError::Unconfirmed { status, message } => SourceError::Unconfirmed {
            status,
            message: clean(&message),
        },
        SourceError::Protocol { status, message } => SourceError::Protocol {
            status,
            message: clean(&message),
        },
        SourceError::Sink(detail) => SourceError::Sink(clean(&detail)),
        other @ (SourceError::Unauthorized { .. } | SourceError::Moved { .. }) => other,
    }
}

/// The shortest run of a loose file's text that [`Quoted`] takes out of the
/// host's words: a shorter one is a word such as `UNA` or `}`, which an
/// error says for itself.
pub const QUOTED_AT_LEAST: usize = 8;

/// The loose files a direct action hands over (#2883), kept out of what the
/// host answers of it: every run of at least [`QUOTED_AT_LEAST`] bytes of
/// the words that one of them holds, read as UTF-8 or, where it isn't, as
/// Windows-1252 (`knobas_core::code_text::decode`), becomes [`REDACTED`].
/// So a component that quotes a message, a segment of a one-line EDIFACT
/// interchange or a part of a line, decoded as its own reader decodes it,
/// leaks none of it. A quote shorter than that, or one the component
/// escaped or encoded first, gets through.
pub struct Quoted<'a>(Vec<&'a [u8]>);

impl<'a> Quoted<'a> {
    /// The files' bytes as handed over.
    #[must_use]
    pub fn new(files: impl IntoIterator<Item = &'a [u8]>) -> Self {
        Self(files.into_iter().collect())
    }

    /// `words` with every run a file holds replaced by [`REDACTED`].
    #[must_use]
    pub fn redact_text(&self, words: &str) -> String {
        let bytes = words.as_bytes();
        if self.0.is_empty() || bytes.len() < QUOTED_AT_LEAST {
            return words.to_owned();
        }
        // Each window of the words, to where it starts; a file is walked
        // once, its windows looked up only where their first two bytes are
        // those of a window of the words.
        let mut wanted: std::collections::HashMap<&[u8], Vec<usize>> =
            std::collections::HashMap::new();
        let mut leads = vec![false; 1 << 16];
        for (at, window) in bytes.windows(QUOTED_AT_LEAST).enumerate() {
            wanted.entry(window).or_default().push(at);
            leads[usize::from(window[0]) << 8 | usize::from(window[1])] = true;
        }
        let mut covered = vec![false; bytes.len()];
        for file in &self.0 {
            let utf8 = String::from_utf8_lossy(file);
            let windows_1252 = match &utf8 {
                std::borrow::Cow::Borrowed(_) => None,
                std::borrow::Cow::Owned(_) => knobas_core::code_text::decode(file),
            };
            for text in std::iter::once(utf8.as_ref()).chain(windows_1252.as_deref()) {
                for window in text.as_bytes().windows(QUOTED_AT_LEAST) {
                    if wanted.is_empty() {
                        break;
                    }
                    if !leads[usize::from(window[0]) << 8 | usize::from(window[1])] {
                        continue;
                    }
                    if let Some(starts) = wanted.remove(window) {
                        for at in starts {
                            covered[at..at + QUOTED_AT_LEAST].fill(true);
                        }
                    }
                }
            }
        }
        if !covered.contains(&true) {
            return words.to_owned();
        }
        let mut out = String::with_capacity(words.len());
        let mut in_run = false;
        for (at, c) in words.char_indices() {
            if covered[at..at + c.len_utf8()].contains(&true) {
                if !in_run {
                    out.push_str(std::str::from_utf8(REDACTED).unwrap_or("[redacted]"));
                }
                in_run = true;
            } else {
                out.push(c);
                in_run = false;
            }
        }
        out
    }

    /// [`Self::redact_text`] over `error`'s words.
    #[must_use]
    pub fn redact_error(&self, error: knobas_source::SourceError) -> knobas_source::SourceError {
        map_error_words(error, |words| self.redact_text(words))
    }
}

/// Take every header holding a spelling out of `headers`.
pub fn headers(headers: &mut http::HeaderMap, needles: &Needles) {
    let leaking: Vec<http::HeaderName> = headers
        .iter()
        .filter(|(_, value)| needles.found_in(value.as_bytes()))
        .map(|(name, _)| name.clone())
        .collect();
    for name in leaking {
        headers.remove(name);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use http_body_util::BodyExt;

    fn needles() -> Needles {
        Needles::new(["s3cret-token".to_owned(), "c2VjcmV0".to_owned()])
    }

    /// A body that answers `chunks`, one frame each.
    struct Chunks(std::vec::IntoIter<Bytes>);

    impl Body for Chunks {
        type Data = Bytes;
        type Error = std::convert::Infallible;

        fn poll_frame(
            mut self: Pin<&mut Self>,
            _: &mut Context<'_>,
        ) -> Poll<Option<Result<Frame<Bytes>, Self::Error>>> {
            Poll::Ready(self.0.next().map(|c| Ok(Frame::data(c))))
        }
    }

    async fn through(chunks: &[&str]) -> String {
        let chunks: Vec<Bytes> = chunks.iter().map(|c| Bytes::from(c.to_string())).collect();
        let body = RedactedBody::new(Chunks(chunks.into_iter()), needles());
        let bytes = body.collect().await.unwrap().to_bytes();
        String::from_utf8(bytes.to_vec()).unwrap()
    }

    /// #2883: a loose file's text is kept out of the host's words wherever a
    /// run of 8 bytes of it stands: a segment of a one-line EDIFACT
    /// interchange in ISO 8859-1, quoted as Windows-1252 reads it, and a part
    /// of a line of a UTF-8 file. Words it doesn't hold, and a quote shorter
    /// than 8 bytes, stay.
    #[test]
    fn a_loose_file_quoted_in_part_is_redacted_in_either_set() {
        let edifact: &[u8] = b"UNA:+.? 'UNB+UNOC:3+4012345000009:14'NAD+BY+++M\xfcller GmbH+Hafenstra\xdfe 12+Bremen'UNZ+1+42'";
        let utf8 = "Kunde: Jürgen Kőszeg\nLieferung 7\n".as_bytes();
        let quoted = Quoted::new([edifact, utf8]);
        assert_eq!(
            quoted.redact_text("segment NAD+BY+++Müller GmbH+Hafenstraße 12 refused"),
            "segment [redacted] refused"
        );
        assert_eq!(
            quoted.redact_text("buyer Müller GmbH unknown"),
            "buyer [redacted] unknown"
        );
        assert_eq!(
            quoted.redact_text("no Jürgen Kőszeg here"),
            "no[redacted] here",
            "the space before the name is the file's own"
        );
        assert_eq!(quoted.redact_text("UNA and Müller"), "UNA and Müller");
        assert_eq!(quoted.redact_text("short"), "short");
        assert_eq!(
            Quoted::new([]).redact_text("NAD+BY+++Müller GmbH"),
            "NAD+BY+++Müller GmbH"
        );
    }

    #[tokio::test]
    async fn a_spelling_split_across_chunks_is_redacted() {
        assert_eq!(
            through(&["auth: Bearer s3cr", "et-tok", "en; basic c2Vj", "cmV0."]).await,
            "auth: Bearer [redacted]; basic [redacted]."
        );
    }

    #[test]
    fn a_header_holding_the_secret_is_dropped() {
        let mut map = http::HeaderMap::new();
        map.insert("x-echo", "Bearer s3cret-token".parse().unwrap());
        map.insert("content-type", "text/plain".parse().unwrap());
        headers(&mut map, &needles());
        assert!(map.get("x-echo").is_none());
        assert_eq!(map.get("content-type").unwrap(), "text/plain");
    }
}
