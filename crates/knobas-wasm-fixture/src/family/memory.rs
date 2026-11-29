//! Memory, a family of `knobas:adapter@1.8.0` (spec #2638): the store of named values kept per built source between calls.
//!
//! What the fixture does for this family (#2665). Its `Adapter` methods in
//! `lib.rs` call into here in one line, under a `cfg` for the current
//! world. The descriptor keys it declares go in [`describe`], in every
//! build, so the host's tests see an older build's dropped.
//!
//! * **`"who_am_i": true`** makes `sync`, `write` and `refresh` ask
//!   `GET <base_url>/whoami` who the login is, unless the kept memory holds
//!   the answer under [`WHO`]; the answer is kept there once checked, as
//!   `docs/adapters/memory.md` teaches: held to `"login"` where the config
//!   names one, and otherwise refused when it is a guest's or an anonymous
//!   one ([`is_guest`]), as unauthorized and unkept. The kept login is
//!   what answers are compared with, never proof of who answered (#2703,
//!   `docs/adapters/memory.md`): a sync also lists `GET <base_url>/surveys`
//!   and diffs it for deletions, and that listing must name the kept login
//!   in its `x-served-as` header, as the XWiki adapter v0.2.1 holds every
//!   listing to `XWiki-User`. Served as anyone else, the run fails as
//!   unauthorized before it hands anything, and the kept login is
//!   forgotten ([`listing`]).
//! * **`"kept_script": true`** makes `reachable_transitions` of an entity
//!   `kept:<script>` run the script against the kept memory and answer one
//!   line per step: steps split on `;`, each `set <name> <value>`,
//!   `fill <name> <bytes>` (that many `x`), `get <name>`, `remove <name>`,
//!   or `hold <ms>` (`GET <base_url>/hold/<ms>`, a request the listener
//!   holds). `set` and `fill` answer `ok` or `refused: <why>`, `get` the
//!   value or `none`.

use knobas_adapter_sdk::SourceDescriptor;

/// The name the login's account is kept under.
#[cfg_attr(
    any(
        feature = "v1_0",
        feature = "v1_3",
        feature = "v1_5",
        feature = "v1_6",
        feature = "v1_7"
    ),
    allow(dead_code)
)]
pub(crate) const WHO: &str = "who-am-i";

/// This family's keys in the fixture's descriptor.
pub(crate) fn describe(descriptor: &mut SourceDescriptor) {
    let _ = descriptor;
}

/// Who the login is: the kept answer, or `GET <base_url>/whoami`'s body,
/// which is kept once checked. Held to `login` where the config names one;
/// otherwise a guest's or an anonymous answer is refused, since a kept
/// guest name would match every later guest listing (#2703).
#[cfg(not(any(
    feature = "v1_0",
    feature = "v1_3",
    feature = "v1_5",
    feature = "v1_6",
    feature = "v1_7"
)))]
pub(crate) fn who_am_i(
    base_url: &str,
    login: Option<&str>,
) -> Result<String, knobas_adapter_sdk::SourceError> {
    use knobas_adapter_sdk::{SourceError, memory};
    if let Some(who) = memory::get_text(WHO) {
        return Ok(who);
    }
    let body = answer(&format!("{base_url}/whoami"))?;
    let who = body.trim();
    let refused = match login {
        Some(login) => who != login.trim(),
        None => is_guest(who),
    };
    if refused {
        return Err(SourceError::Unauthorized { status: None });
    }
    memory::set_text(WHO, who).map_err(SourceError::protocol)?;
    Ok(who.to_owned())
}

/// Whether a who-am-I answer names no login at all: empty, `anonymous`, or
/// a guest (`guest`, XWiki's `XWikiGuest`).
#[cfg(not(any(
    feature = "v1_0",
    feature = "v1_3",
    feature = "v1_5",
    feature = "v1_6",
    feature = "v1_7"
)))]
fn is_guest(who: &str) -> bool {
    let who = who.to_ascii_lowercase();
    who.is_empty() || who == "anonymous" || who.ends_with("guest")
}

/// The survey keys `GET <base_url>/surveys` lists, one per line, held to
/// the login it was served as: an answer whose `x-served-as` header is
/// missing or names anyone but `who` (a guest's `200` after the password
/// changed in the product) is the credential's fault, and forgets the kept
/// login so the next call asks again.
#[cfg(not(any(
    feature = "v1_0",
    feature = "v1_3",
    feature = "v1_5",
    feature = "v1_6",
    feature = "v1_7"
)))]
pub(crate) fn listing(
    base_url: &str,
    who: &str,
) -> Result<Vec<String>, knobas_adapter_sdk::SourceError> {
    use knobas_adapter_sdk::{SourceError, memory};
    let url = format!("{base_url}/surveys");
    let hop = crate::fetch::get_one(&url)?;
    if hop.status != 200 {
        return Err(SourceError::protocol(format!(
            "{url} answered {}",
            hop.status
        )));
    }
    let served_as = hop
        .headers
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("x-served-as"))
        .map(|(_, value)| value.trim());
    if served_as != Some(who.trim()) {
        memory::remove(WHO);
        return Err(SourceError::Unauthorized { status: None });
    }
    Ok(hop
        .body
        .lines()
        .map(str::trim)
        .filter(|key| !key.is_empty())
        .map(str::to_owned)
        .collect())
}

/// The body `GET url` answered with 200.
#[cfg(not(any(
    feature = "v1_0",
    feature = "v1_3",
    feature = "v1_5",
    feature = "v1_6",
    feature = "v1_7"
)))]
pub(crate) fn answer(url: &str) -> Result<String, knobas_adapter_sdk::SourceError> {
    use knobas_adapter_sdk::SourceError;
    let trace = crate::fetch::get(url, &crate::fetch::Options::default());
    match (trace.hops.last(), trace.error) {
        (_, Some(error)) => Err(SourceError::Unreachable(error)),
        (Some(hop), None) if hop.status == 200 => Ok(hop.body.clone()),
        (Some(hop), None) => Err(SourceError::protocol(format!(
            "{url} answered {}",
            hop.status
        ))),
        (None, None) => Err(SourceError::protocol(format!("{url} answered nothing"))),
    }
}

/// One line per step of `script` (the module's `"kept_script"`).
#[cfg(not(any(
    feature = "v1_0",
    feature = "v1_3",
    feature = "v1_5",
    feature = "v1_6",
    feature = "v1_7"
)))]
pub(crate) fn script(base_url: &str, script: &str) -> Vec<String> {
    use knobas_adapter_sdk::memory;
    let kept = |result: Result<(), String>| match result {
        Ok(()) => "ok".to_owned(),
        Err(why) => format!("refused: {why}"),
    };
    script
        .split(';')
        .map(|step| {
            let mut words = step.trim().splitn(3, ' ');
            match (words.next(), words.next(), words.next()) {
                (Some("set"), Some(name), Some(value)) => kept(memory::set_text(name, value)),
                (Some("fill"), Some(name), Some(bytes)) => {
                    let bytes = bytes.parse().unwrap_or(0);
                    kept(memory::set(name, &vec![b'x'; bytes]))
                }
                (Some("get"), Some(name), None) => {
                    memory::get_text(name).unwrap_or_else(|| "none".to_owned())
                }
                (Some("remove"), Some(name), None) => {
                    memory::remove(name);
                    "ok".to_owned()
                }
                (Some("hold"), Some(ms), None) => answer(&format!("{base_url}/hold/{ms}"))
                    .unwrap_or_else(|error| format!("failed: {error}")),
                _ => format!("not a step: {step:?}"),
            }
        })
        .collect()
}
