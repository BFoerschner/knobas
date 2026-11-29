//! Follow-up calls, a family of `knobas:adapter@1.8.0` (spec #2638): work that outlives a call: the follow-up export, called with each note the component left during a call.
//!
//! What the fixture does for this family (#2666). Its `Adapter` methods in
//! `lib.rs` call into here in one line, under a `cfg` for the current
//! world. The descriptor keys it declares go in [`describe`], in every
//! build, so the host's tests see an older build's dropped.
//!
//! * **`"behind": true`** makes a survey's view read its body from the
//!   listener, `GET <base_url>/surveys/<key>`, unless the kept memory holds
//!   it under `got:surveys/<key>`, and leave each note of `"notes"` (a list
//!   of strings) once it has answered.
//! * **The follow-up** reads a note as `get:<path>` (`GET <base_url>/<path>`,
//!   the body kept under `got:<path>`, unless it is kept already), `chain:<n>` (`GET
//!   <base_url>/chain/<n>`, then a note `chain:<n + 1>` of its own), `fan:<n>`
//!   (`n` notes `get:fan/<i>` of its own), `spin` (runs until the deadline
//!   stops it), `hog` (allocates until the memory cap stops it) or `fail` (a
//!   protocol error).

use knobas_adapter_sdk::SourceDescriptor;

/// This family's keys in the fixture's descriptor.
pub(crate) fn describe(descriptor: &mut SourceDescriptor) {
    let _ = descriptor;
}

#[cfg(not(any(
    feature = "v1_0",
    feature = "v1_3",
    feature = "v1_5",
    feature = "v1_6",
    feature = "v1_7"
)))]
mod current {
    use knobas_adapter_sdk::{SourceError, follow_up, memory};

    /// A survey's body under `"behind"`: kept, or read from the listener;
    /// then `notes` are left.
    pub(crate) fn survey_body(
        base_url: &str,
        key: &str,
        notes: &[String],
    ) -> Result<String, SourceError> {
        let path = format!("surveys/{key}");
        let body = match memory::get_text(&format!("got:{path}")) {
            Some(body) => body,
            None => crate::family::memory::answer(&format!("{base_url}/{path}"))?,
        };
        for note in notes {
            follow_up::leave(note);
        }
        Ok(body)
    }

    /// The follow-up (the module's notes).
    pub(crate) fn follow_up(base_url: &str, note: &str) -> Result<(), SourceError> {
        if let Some(path) = note.strip_prefix("get:") {
            if memory::get(&format!("got:{path}")).is_some() {
                return Ok(());
            }
            let body = crate::family::memory::answer(&format!("{base_url}/{path}"))?;
            return memory::set_text(&format!("got:{path}"), &body).map_err(SourceError::protocol);
        }
        if let Some(n) = note
            .strip_prefix("chain:")
            .and_then(|n| n.parse::<u32>().ok())
        {
            crate::family::memory::answer(&format!("{base_url}/chain/{n}"))?;
            follow_up::leave(&format!("chain:{}", n + 1));
            return Ok(());
        }
        if let Some(n) = note
            .strip_prefix("fan:")
            .and_then(|n| n.parse::<u32>().ok())
        {
            for i in 0..n {
                follow_up::leave(&format!("get:fan/{i}"));
            }
            return Ok(());
        }
        match note {
            "spin" => crate::spin(),
            "hog" => crate::hog(),
            _ => {}
        }
        Err(SourceError::protocol(format!(
            "the fixture was told to fail its follow-up {note:?}"
        )))
    }
}

#[cfg(not(any(
    feature = "v1_0",
    feature = "v1_3",
    feature = "v1_5",
    feature = "v1_6",
    feature = "v1_7"
)))]
pub(crate) use current::{follow_up, survey_body};
