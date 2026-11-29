//! Sink notes, a family of `knobas:adapter@1.8.0` (spec #2638): what a sync tells the host beside its items: a kind walked whole, what the source left out, a one-time-code key.
//!
//! The SDK's glue for `wit/sink-notes.wit`, compiled only against the current
//! world. A function of this family puts here: the generated `Guest` impl
//! of its export, which calls the [`Adapter`](crate::Adapter) method, as
//! `glue.rs` does for `tickets`; and the safe wrapper of an import, as
//! [`Sink`](crate::Sink) wraps `sink`. The `Adapter` method itself goes
//! under this family's line in the trait, with a default.

/// `sink.walked-whole` and `sink.left-out` (#2653).
impl crate::Sink {
    /// Say that this run handed every item of `kind` the source's current
    /// scope holds, as a run handed no cursor would: `Sink::walked_whole`.
    /// For a run handed a cursor that walked the kind whole anyway (its
    /// scope changed, so the position no longer applied); knobas then
    /// retires what the run did not hand of that kind. Call it once the
    /// walk has ended, and only on a run that returns `Ok`: said of a walk
    /// that stopped early, it retires what the walk never reached. It
    /// cannot fail the sync.
    pub fn walked_whole(&mut self, kind: &str) {
        crate::bindings::knobas::adapter::sink::walked_whole(kind);
    }

    /// Say that this run left part of the source out because the source
    /// would not serve it, and why, in one line the source's row shows
    /// beside its last sync: `Sink::left_out`. For an optional read the
    /// source's licence or the account's access does not cover; a refused
    /// credential is still [`SourceError::Unauthorized`](crate::SourceError::Unauthorized).
    /// The last line a run says wins, and a run that says none clears the
    /// line. It cannot fail the sync.
    pub fn left_out(&mut self, why: &str) {
        crate::bindings::knobas::adapter::sink::left_out(why);
    }
}
