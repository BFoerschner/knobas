//! How a source's server wants its credential spelled (spec #2638, #2662).
//!
//! The host attaches a token credential as `Authorization: Bearer <secret>`
//! unless the descriptor says otherwise in
//! [`SourceDescriptor::credential_spelling`](crate::SourceDescriptor::credential_spelling):
//!
//! - [`Spelling::Scheme`]: `Authorization: <word> <secret>`, another scheme
//!   word (`Token`, `GenieKey`);
//! - [`Spelling::Basic`]: `Authorization: Basic base64(<username>:<secret>)`,
//!   with the username given, or empty (`""`);
//! - [`Spelling::Header`]: `<name>: <secret>`, a header of the server's own
//!   name (`X-Api-Key`, `PRIVATE-TOKEN`);
//! - [`Spelling::Query`]: `?<name>=<secret>` on the request's address.
//!
//! The spelling applies to a token method (`Pat`, `ApiToken`). `UserPassword`
//! is always `Basic` with the config's `username`, as before. Whatever the
//! spelling, the component never sees the secret, the credential goes only
//! to the source's own origin, and every spelling of the secret is redacted
//! from what the instance answers. [`check`] holds a declaration to its rules
//! (contract battery clause 19); install refuses one that breaks them.
//!
//! JSON: `{"scheme": "Token"}`, `{"basic": ""}`, `{"header": "X-Api-Key"}`,
//! `{"query": "api_key"}`.

/// Where and how the credential goes on a request for the instance.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export_to = "sources.ts")]
pub enum Spelling {
    /// `Authorization: <word> <secret>`.
    Scheme(String),
    /// `Authorization: Basic base64(<username>:<secret>)`; `""` is the empty
    /// username.
    Basic(String),
    /// `<name>: <secret>`.
    Header(String),
    /// `<name>=<secret>` in the request's query, in place of any parameter
    /// of that name the component set.
    Query(String),
}

/// Headers the host itself sets or the transport owns: a credential there
/// would be overwritten, or would break the request.
const HOST_HEADERS: [&str; 7] = [
    "host",
    "content-length",
    "content-type",
    "transfer-encoding",
    "connection",
    "user-agent",
    "accept-encoding",
];

/// An HTTP token (RFC 9110 `tchar`): what a scheme word and a header name
/// are made of.
fn is_token(text: &str) -> bool {
    !text.is_empty()
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
}

/// Whether `spelling` keeps its rules, and if not, which one it breaks.
///
/// - a scheme word is an HTTP token and not `Basic` (which takes a username:
///   declare `basic`);
/// - a Basic username holds no `:` and no control character;
/// - a header name is an HTTP token and none the host or the transport owns
///   (`Host`, `Content-Length`, `Content-Type`, `Transfer-Encoding`,
///   `Connection`, `User-Agent`, `Accept-Encoding`);
/// - a query parameter's name is non-empty and only unreserved characters
///   (`A-Z a-z 0-9 - . _ ~`).
///
/// # Errors
///
/// The rule broken, as a sentence.
pub fn check(spelling: &Spelling) -> Result<(), String> {
    match spelling {
        Spelling::Scheme(word) if !is_token(word) => Err(format!(
            "the scheme word {word:?} is not an HTTP token (letters, digits and !#$%&'*+-.^_`|~)"
        )),
        Spelling::Scheme(word) if word.eq_ignore_ascii_case("basic") => Err(
            "the scheme word \"Basic\" needs a username: declare {\"basic\": \"<username>\"}"
                .to_owned(),
        ),
        Spelling::Basic(username) if username.contains(':') => Err(format!(
            "the Basic username {username:?} holds a \":\", which ends a username"
        )),
        Spelling::Basic(username) if username.chars().any(char::is_control) => Err(format!(
            "the Basic username {username:?} holds a control character"
        )),
        Spelling::Header(name) if !is_token(name) => Err(format!(
            "the header name {name:?} is not an HTTP token (letters, digits and !#$%&'*+-.^_`|~)"
        )),
        Spelling::Header(name) if HOST_HEADERS.contains(&name.to_ascii_lowercase().as_str()) => {
            Err(format!(
                "the header {name:?} is one the host or the transport sets, so a credential \
                 there would not arrive"
            ))
        }
        Spelling::Query(name)
            if name.is_empty()
                || !name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-._~".contains(&b)) =>
        {
            Err(format!(
                "the query parameter {name:?} is not a non-empty name of letters, digits and -._~"
            ))
        }
        _ => Ok(()),
    }
}

/// [`check`] over a descriptor: its spelling, if any, keeps its rules, and a
/// descriptor that declares one offers a token method it applies to.
///
/// # Errors
///
/// The rule broken, as a sentence.
pub fn check_descriptor(descriptor: &crate::SourceDescriptor) -> Result<(), String> {
    let Some(spelling) = &descriptor.credential_spelling else {
        return Ok(());
    };
    check(spelling)?;
    if !descriptor
        .auth_methods
        .iter()
        .any(|m| matches!(m, crate::AuthMethod::Pat | crate::AuthMethod::ApiToken))
    {
        return Err(
            "a spelling applies to a token, and auth_methods offers neither Pat nor ApiToken"
                .to_owned(),
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_spelling_reads_from_its_json() {
        for (json, spelling) in [
            (r#"{"scheme":"Token"}"#, Spelling::Scheme("Token".into())),
            (r#"{"basic":""}"#, Spelling::Basic(String::new())),
            (
                r#"{"header":"X-Api-Key"}"#,
                Spelling::Header("X-Api-Key".into()),
            ),
            (r#"{"query":"api_key"}"#, Spelling::Query("api_key".into())),
        ] {
            assert_eq!(serde_json::from_str::<Spelling>(json).unwrap(), spelling);
            assert_eq!(serde_json::to_string(&spelling).unwrap(), json);
        }
    }

    #[test]
    fn a_well_formed_spelling_passes() {
        for spelling in [
            Spelling::Scheme("Token".into()),
            Spelling::Scheme("Bearer".into()),
            Spelling::Basic(String::new()),
            Spelling::Basic("api".into()),
            Spelling::Header("X-Api-Key".into()),
            Spelling::Header("Authorization".into()),
            Spelling::Query("private_token".into()),
        ] {
            assert_eq!(check(&spelling), Ok(()), "{spelling:?}");
        }
    }

    #[test]
    fn a_malformed_spelling_is_refused_naming_its_rule() {
        for (spelling, says) in [
            (Spelling::Scheme(String::new()), "not an HTTP token"),
            (Spelling::Scheme("Two words".into()), "not an HTTP token"),
            (Spelling::Scheme("basic".into()), "needs a username"),
            (Spelling::Basic("a:b".into()), "holds a \":\""),
            (Spelling::Basic("a\nb".into()), "control character"),
            (Spelling::Header("X Key".into()), "not an HTTP token"),
            (
                Spelling::Header("User-Agent".into()),
                "the host or the transport sets",
            ),
            (
                Spelling::Header("host".into()),
                "the host or the transport sets",
            ),
            (Spelling::Query(String::new()), "not a non-empty name"),
            (Spelling::Query("a&b".into()), "not a non-empty name"),
            (Spelling::Query("k=v".into()), "not a non-empty name"),
        ] {
            let refused = check(&spelling).expect_err(&format!("{spelling:?}"));
            assert!(refused.contains(says), "{spelling:?}: {refused}");
        }
    }
}
