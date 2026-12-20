//! The contract battery: the shared test suite every adapter must pass.

use knobas_spi_types::entity::EntityRef;

/// Which failure an adapter under test should simulate.
///
/// The battery builds a fresh adapter per case, so a factory can honour this by
/// storing it and branching on it. A faulted adapter must report the mapped
/// error from **both** [`test_connection`](crate::Source::test_connection) and
/// [`sync`](crate::Source::sync): credentials are validated once when the
/// source is added and expire later, so the classification that actually
/// reaches the user is usually the one raised mid-sync.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    None,
    Unauthorized,
    Unreachable,
}

/// An in-memory [`Sink`](crate::Sink) that keeps everything it is handed.
pub struct VecSink(pub Vec<crate::SyncItem>);

#[async_trait::async_trait]
impl crate::Sink for VecSink {
    async fn item(&mut self, item: crate::SyncItem) -> Result<(), crate::SourceError> {
        self.0.push(item);
        Ok(())
    }
}

/// An in-memory [`Sink`](crate::Sink) that keeps the items and every
/// [`walked`](crate::Sink::walked) reading, in the order they arrived, and
/// every kind the run said it [walked whole](crate::Sink::walked_whole).
///
/// `readings_before_item[i]` is how many readings had arrived when item `i`
/// did, so a test can say where in the walk an item came, not only that it did.
#[derive(Default)]
pub struct Walking {
    pub items: Vec<crate::SyncItem>,
    pub readings: Vec<(u64, Option<u64>, String)>,
    pub readings_before_item: Vec<usize>,
    pub whole: Vec<String>,
}

#[async_trait::async_trait]
impl crate::Sink for Walking {
    async fn item(&mut self, item: crate::SyncItem) -> Result<(), crate::SourceError> {
        self.readings_before_item.push(self.readings.len());
        self.items.push(item);
        Ok(())
    }

    async fn walked(&mut self, done: u64, of: Option<u64>, unit: &str) {
        self.readings.push((done, of, unit.to_owned()));
    }

    async fn walked_whole(&mut self, kind: &str) {
        self.whole.push(kind.to_owned());
    }
}

/// An in-memory [`Sink`](crate::Sink) that keeps the items and every
/// one-time-code key handed to [`otp_key`](crate::Sink::otp_key) (ADR-0056):
/// what clause 17 scans for a key that leaked into the mirror.
#[derive(Default)]
pub struct KeySink {
    pub items: Vec<crate::SyncItem>,
    pub keys: Vec<(String, crate::passwords::OtpKey)>,
    /// The kinds the run said it walked whole (`Sink::walked_whole`).
    pub whole: Vec<String>,
}

#[async_trait::async_trait]
impl crate::Sink for KeySink {
    async fn item(&mut self, item: crate::SyncItem) -> Result<(), crate::SourceError> {
        self.items.push(item);
        Ok(())
    }

    async fn walked_whole(&mut self, kind: &str) {
        self.whole.push(kind.to_owned());
    }

    async fn otp_key(&mut self, entity: &EntityRef, key: crate::passwords::OtpKey) {
        self.keys.push((entity.to_string(), key));
    }
}

/// A sink that rejects the very first item, so the battery can check that an
/// adapter propagates the failure instead of syncing on regardless.
struct FailingSink;

#[async_trait::async_trait]
impl crate::Sink for FailingSink {
    async fn item(&mut self, _item: crate::SyncItem) -> Result<(), crate::SourceError> {
        Err(crate::SourceError::Sink("sink is down".into()))
    }
}

/// One probe value per [`WriteOp`](crate::WriteOp) variant, each paired with
/// its own [`WriteOp::identifier`](crate::WriteOp::identifier) -- so the two
/// can never disagree.
///
/// This is what lets the battery call `write` with an op the adapter did not
/// declare, and what makes a typo'd identifier in a descriptor a test failure
/// rather than an action the UI silently never renders.
///
/// The list is exhaustive by construction: a new `WriteOp` variant stops
/// `WriteOp::identifier` compiling, and adding it there is the moment to add
/// its probe value here.
fn known_write_ops(src_id: &str) -> Vec<(&'static str, crate::WriteOp)> {
    // Every target is namespaced to the source under test and named after this
    // battery, so an adapter that (wrongly) attempted one would 404 rather than
    // touch anything real.
    let target = format!("{src_id}:contract-battery");
    [
        crate::WriteOp::Comment {
            entity: target.clone(),
            body: "contract battery probe".into(),
        },
        crate::WriteOp::Transition {
            entity: target.clone(),
            status: "contract-battery".into(),
        },
        crate::WriteOp::CreateTicket {
            entity: target.clone(),
            title: "contract battery probe".into(),
            body: "contract battery probe".into(),
            ticket_type: "contract-battery".into(),
        },
        crate::WriteOp::CreateBranch {
            entity: target.clone(),
            name: "contract-battery".into(),
            from_ref: "contract-battery".into(),
        },
        crate::WriteOp::CreatePullRequest {
            entity: target.clone(),
            title: "contract battery probe".into(),
            body: "contract battery probe".into(),
            head: "contract-battery".into(),
            base: "contract-battery".into(),
        },
        crate::WriteOp::Approve {
            entity: target.clone(),
            body: "contract battery probe".into(),
        },
        crate::WriteOp::TriggerBuild {
            entity: target.clone(),
        },
        crate::WriteOp::RerunBuild {
            entity: target.clone(),
        },
        crate::WriteOp::LogWork {
            entity: target.clone(),
            // A fixed instant, not `Utc::now()`: an adapter that (wrongly)
            // attempted this probe would otherwise write a different worklog
            // on every run, and a battery whose payload moves is one whose
            // failures cannot be compared between runs.
            started: chrono::DateTime::from_timestamp(1_788_000_000, 0).expect("a fixed instant"),
            seconds: 60,
            comment: "contract battery probe".into(),
        },
        crate::WriteOp::CreatePage {
            // The parent is the probe target like every other container here,
            // so an adapter that (wrongly) attempted this would 404 on a page
            // id that does not exist rather than create a page in somebody's
            // wiki. The space key is the battery's own name for the same
            // reason: no instance has a space called this.
            parent: target.clone(),
            space: "CONTRACTBATTERY".into(),
            title: "contract battery probe".into(),
            body: "<p>contract battery probe</p>".into(),
        },
        crate::WriteOp::UpdatePage {
            entity: target.clone(),
            // Version 0 exists on no Confluence page -- the first version is
            // 1 -- so an adapter that attempted this probe would be refused by
            // the server rather than overwrite a real page's body.
            base_version: 0,
            body: "<p>contract battery probe</p>".into(),
        },
        // The battery's own target is not a monitor id -- Uptime Kuma's are
        // integers -- so an adapter that attempted either of these against a
        // real instance is refused before anything is silenced. That matters
        // more here than elsewhere in this list: pausing a monitor is the one
        // probe whose success would be *invisible*, since a paused monitor
        // simply stops being published.
        crate::WriteOp::PauseMonitor {
            entity: target.clone(),
        },
        crate::WriteOp::ResumeMonitor {
            entity: target.clone(),
        },
        // Not a **create target** either, for the same reason and one more:
        // `create_monitor` addresses the source itself
        // (`crate::monitor_target`), and this is deliberately not that string.
        // A create is the one probe here whose success would leave something
        // behind -- a monitor knobas then reports and nobody asked for -- so
        // the battery aims it at a container no source has.
        crate::WriteOp::CreateMonitor {
            entity: target.clone(),
            name: "contract battery probe".into(),
            url: "http://127.0.0.1:1/contract-battery".into(),
            kind: crate::MonitorKind::Http,
        },
        // A merge is the probe whose success could not be taken back: a merge
        // commit on somebody's base branch. The target is no pull request's
        // address -- it has no `#<number>` -- so an adapter that attempted it
        // anyway is refused on the id's shape before a request leaves.
        crate::WriteOp::MergePullRequest {
            entity: target.clone(),
            style: crate::MergeStyle::Merge,
            delete_branch: false,
            message: None,
        },
        // An update rewrites or extends somebody's head branch. Aimed, as the
        // merge is, at no pull request's address, so it is refused on the
        // id's shape before a request leaves.
        crate::WriteOp::UpdatePullRequestBranch {
            entity: target.clone(),
            style: crate::UpdateStyle::Merge,
        },
        // A parameter set on a real configuration would change what its next
        // build runs with. The target is no build configuration's address, so
        // an adapter that attempted it anyway is refused on the id's shape.
        crate::WriteOp::SetParameter {
            entity: target.clone(),
            name: "contract.battery.probe".into(),
            value: "contract battery probe".into(),
            base: None,
        },
        // A review would be a verdict on somebody's pull request. The target
        // is no pull request's address -- it has no `#<number>` -- so an
        // adapter that attempted it anyway is refused on the id's shape.
        crate::WriteOp::SubmitReview {
            entity: target.clone(),
            verdict: crate::ReviewVerdict::Comment,
            body: "contract battery probe".into(),
            comments: vec![],
        },
        // An edit would rename somebody's pull request. The target is no pull
        // request's address -- it has no `#<number>` -- so an adapter that
        // attempted it anyway is refused on the id's shape; and it changes
        // only a title, never a state, so even that would close nothing.
        crate::WriteOp::EditPullRequest {
            entity: target.clone(),
            title: Some("contract battery probe".into()),
            body: None,
            state: None,
        },
        // A run would be a real build on somebody's agent. The target is no
        // build configuration's address, so an adapter that attempted it
        // anyway is refused on the id's shape before a request leaves.
        crate::WriteOp::RunBuild {
            entity: target.clone(),
            branch: Some("contract-battery".into()),
            parameters: vec![crate::BuildParameter {
                name: "contract.battery.probe".into(),
                value: "contract battery probe".into(),
            }],
            clean_checkout: false,
            first_in_queue: false,
        },
        // A commit would put a file on somebody's branch. The target is no
        // repository's address -- it has no `owner/` -- so an adapter that
        // attempted it anyway is refused on the id's shape; and its base is no
        // blob's, so even a request that left would not land.
        crate::WriteOp::CommitFile {
            repo: target.clone(),
            branch: "contract-battery".into(),
            new_branch: None,
            path: "contract-battery.txt".into(),
            content: "contract battery probe".into(),
            message: "contract battery probe".into(),
            base_sha: "contract-battery".into(),
        },
        // A source action (#1194) under an id this battery names, which no
        // adapter declares, aimed at no entity: refused by its id.
        crate::WriteOp::SourceAction {
            entity: target.clone(),
            id: UNDECLARED_SOURCE_ACTION.into(),
            fields: std::collections::BTreeMap::new(),
        },
        // A reply, a resolve and a review request (#2277, #2303) would each
        // speak on somebody's pull request. The target is no pull request's
        // address -- it has no `#<number>` -- so an adapter that attempted one
        // anyway is refused on the id's shape before a request leaves.
        crate::WriteOp::ReplyToThread {
            entity: target.clone(),
            thread: "contract-battery".into(),
            comment: crate::ReviewComment {
                path: "contract-battery.txt".into(),
                line: 1,
                side: crate::ReviewSide::New,
                body: "contract battery probe".into(),
            },
        },
        crate::WriteOp::ResolveThread {
            entity: target.clone(),
            thread: "contract-battery".into(),
            resolved: true,
        },
        crate::WriteOp::RequestReviewers {
            entity: target.clone(),
            reviewers: vec!["contract-battery".into()],
        },
        // A delete could not be taken back. The target is no branch's
        // address -- it has no `@refs/heads/` -- so an adapter that attempted
        // it anyway is refused on the id's shape before a request leaves.
        // An edit would rename somebody's ticket. The target is no ticket's
        // address, so an adapter that attempted it anyway is refused on the
        // id's shape before a request leaves; and it carries only a title.
        crate::WriteOp::EditTicket {
            entity: target.clone(),
            title: Some("contract battery probe".into()),
            assignee: None,
            priority: None,
            labels: None,
            fields: std::collections::BTreeMap::new(),
        },
        crate::WriteOp::DeleteBranch { entity: target },
    ]
    .into_iter()
    .map(|op| (op.identifier(), op))
    .collect()
}

/// Clause 5's static half: every declared write op is a [`WriteOp`]
/// identifier the SPI knows, and `Capability::Write` is declared exactly
/// when `write_ops` lists one. Install holds an external adapter to it
/// (#2658), and the battery panics with its sentence.
///
/// [`WriteOp`]: crate::WriteOp
///
/// # Errors
///
/// A sentence naming `descriptor.write_ops` and what is wrong with it.
pub fn check_write_ops(d: &crate::SourceDescriptor) -> Result<(), String> {
    let known = known_write_ops(&d.id);
    if let Some(id) = d
        .write_ops
        .iter()
        .find(|id| !known.iter().any(|(k, _)| *k == id.as_str()))
    {
        return Err(format!(
            "descriptor.write_ops declares {id:?}, which is not a WriteOp identifier the SPI \
             knows -- the UI renders its action bar from these, so a typo here is an action that \
             silently never appears"
        ));
    }
    // `Capability::Write` and `write_ops` are two signals for one fact. Left
    // unchecked they drift, and neither of the two ways they can disagree is a
    // valid state: a source that advertises writing with nothing to offer, or
    // one whose actions the UI renders while the source reads as read-only.
    let declares_write = d.capabilities.contains(&crate::Capability::Write);
    if declares_write && d.write_ops.is_empty() {
        return Err(
            "descriptor declares Capability::Write but lists no write_ops -- there is \
                    no action for the UI to offer"
                .to_owned(),
        );
    }
    if !declares_write && !d.write_ops.is_empty() {
        return Err(format!(
            "descriptor lists write_ops {:?} but does not declare Capability::Write -- the source \
             reads as read-only while advertising actions",
            d.write_ops
        ));
    }
    Ok(())
}

/// Clause 11's static half: `source_actions` is declared exactly when
/// `write_ops` lists [`SOURCE_ACTION`](crate::SOURCE_ACTION), and each id is
/// there once and not blank. Install holds an external adapter to it
/// (#2658), and the battery panics with its sentence.
///
/// # Errors
///
/// A sentence naming `descriptor.source_actions` and what is wrong with it.
pub fn check_source_action_ids(d: &crate::SourceDescriptor) -> Result<(), String> {
    let declares_op = d.write_ops.iter().any(|w| w == crate::SOURCE_ACTION);
    if !declares_op && !d.source_actions.is_empty() {
        return Err(format!(
            "descriptor.source_actions declares {:?} but write_ops does not list {:?} -- the \
             shell draws no source action for a source that does not offer the op",
            d.source_actions,
            crate::SOURCE_ACTION
        ));
    }
    if declares_op && d.source_actions.is_empty() {
        return Err(format!(
            "write_ops lists {:?} but descriptor.source_actions declares none -- there is no \
             action for it to perform",
            crate::SOURCE_ACTION
        ));
    }
    let mut seen = std::collections::HashSet::new();
    if let Some(id) = d
        .source_actions
        .iter()
        .find(|id| id.trim().is_empty() || !seen.insert(id.as_str()))
    {
        return Err(format!(
            "descriptor.source_actions has a blank or repeated id {id:?} -- a view's action and \
             the queued write name the action by it"
        ));
    }
    Ok(())
}

/// Clause 59 (#2966): each action `compares_read` names is a source action the
/// descriptor declares, named once. Install holds an external adapter to it,
/// and the battery panics with its sentence. That the adapter does compare is
/// [`refuses_a_moved_save`]'s to show, since the battery performs no write.
///
/// # Errors
///
/// A sentence naming the action and what is wrong with it.
pub fn check_compares_read(d: &crate::SourceDescriptor) -> Result<(), String> {
    let mut seen = std::collections::HashSet::new();
    for id in &d.compares_read {
        if !d.source_actions.contains(id) {
            return Err(format!(
                "`compares_read` names {id:?}, which is no source action the descriptor declares \
                 in `source_actions` ({:?})",
                d.source_actions
            ));
        }
        if !seen.insert(id) {
            return Err(format!("`compares_read` names {id:?} twice"));
        }
    }
    Ok(())
}

/// Clause 20's static half (#2663): each op `undeclared_reasons` names is a
/// [`WriteOp`] identifier the SPI knows and one `write_ops` does not
/// declare, and each reason is non-blank. Install holds an external adapter
/// to it, and the battery panics with its sentence.
///
/// [`WriteOp`]: crate::WriteOp
///
/// # Errors
///
/// A sentence naming `descriptor.undeclared_reasons` and what is wrong.
pub fn check_undeclared_reasons(d: &crate::SourceDescriptor) -> Result<(), String> {
    let known = known_write_ops(&d.id);
    for (op, reason) in &d.undeclared_reasons {
        if !known.iter().any(|(k, _)| *k == op.as_str()) {
            return Err(format!(
                "descriptor.undeclared_reasons names {op:?}, which is not a WriteOp identifier \
                 the SPI knows"
            ));
        }
        if d.write_ops.iter().any(|w| w == op) {
            return Err(format!(
                "descriptor.undeclared_reasons gives a reason for {op:?}, which write_ops \
                 declares -- a reason is for a write the source does not offer"
            ));
        }
        if reason.trim().is_empty() {
            return Err(format!(
                "descriptor.undeclared_reasons gives {op:?} a blank reason -- it is what the \
                 person reads on the disabled write"
            ));
        }
    }
    Ok(())
}

/// Clause 32 (#2741, spec #2719): the tones a kind counts on the nav are
/// tones its state map draws, each named once, on a kind the descriptor
/// declares. A tone no value of the map has would count nothing, ever, and
/// say so to nobody.
///
/// # Errors
///
/// A sentence naming the kind and the tone.
pub fn check_nav_counts(d: &crate::SourceDescriptor) -> Result<(), String> {
    for paths in d.payload_paths.iter().filter(|p| !p.nav_counts.is_empty()) {
        let kind = paths.kind.as_str();
        if !d.entity_kinds.iter().any(|k| k.id == kind) {
            return Err(format!(
                "kind {kind:?} counts on the nav, and the descriptor declares no such kind"
            ));
        }
        for (n, tone) in paths.nav_counts.iter().enumerate() {
            let word = tone_word(*tone);
            if paths.nav_counts[..n].contains(tone) {
                return Err(format!(
                    "kind {kind:?} counts the tone {word:?} on the nav twice"
                ));
            }
            if !draws_tone(paths, *tone) {
                return Err(format!(
                    "kind {kind:?} counts the tone {word:?} on the nav, which its state map does not draw"
                ));
            }
        }
    }
    Ok(())
}

/// `tone` as a declaration spells it.
pub(crate) fn tone_word(tone: crate::Tone) -> String {
    serde_json::to_value(tone)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_default()
}

/// Whether a value of `paths`' state map draws `tone`.
fn draws_tone(paths: &crate::KindPaths, tone: crate::Tone) -> bool {
    paths
        .state
        .iter()
        .flat_map(|candidate| &candidate.values)
        .any(|value| value.tone == Some(tone))
}

/// Clause 58's half on the descriptor (#3020, ADR-0073): the tones whose
/// items of a kind can be read are tones its state map draws, each named
/// once, on a kind the descriptor declares. Static: install holds it as its
/// *unread* rule. A rail's half is
/// [`PageRail::check_unread`](crate::page::PageRail::check_unread).
///
/// # Errors
///
/// A sentence naming the kind and the tone.
pub fn check_unread(d: &crate::SourceDescriptor) -> Result<(), String> {
    for paths in d.payload_paths.iter().filter(|p| !p.unread.is_empty()) {
        let kind = paths.kind.as_str();
        if !d.entity_kinds.iter().any(|k| k.id == kind) {
            return Err(format!(
                "kind {kind:?} has items that can be read, and the descriptor declares no such \
                 kind"
            ));
        }
        for (n, tone) in paths.unread.iter().enumerate() {
            let word = tone_word(*tone);
            if paths.unread[..n].contains(tone) {
                return Err(format!(
                    "kind {kind:?} says twice that its items in the tone {word:?} can be read"
                ));
            }
            if !draws_tone(paths, *tone) {
                return Err(format!(
                    "kind {kind:?} says its items in the tone {word:?} can be read, which its \
                     state map does not draw"
                ));
            }
        }
    }
    Ok(())
}

/// Clause 27 (#2686): each kind's `config_projects` names a property of
/// `config_schema` typed as an array (the project keys a saved view's
/// warning counts against), and only a saved-view kind declares it. A typo
/// would otherwise find no projects, and every view would warn of none.
///
/// # Errors
///
/// A sentence naming the kind, the key and what is wrong with it.
pub fn check_config_projects(d: &crate::SourceDescriptor) -> Result<(), String> {
    for paths in &d.payload_paths {
        let Some(key) = &paths.config_projects else {
            continue;
        };
        let kind = &paths.kind;
        if paths.frame != Some(knobas_spi_types::payload::Frame::SavedView) {
            return Err(format!(
                "kind {kind:?} declares config_projects {key:?}, which only a saved_view kind \
                 declares"
            ));
        }
        let Some(property) = d.config_schema.get("properties").and_then(|p| p.get(key)) else {
            return Err(format!(
                "kind {kind:?} declares config_projects {key:?}, which is not a property of \
                 config_schema"
            ));
        };
        let typed = |t: &serde_json::Value| t.as_str() == Some("array");
        let array = property
            .get("type")
            .is_some_and(|t| typed(t) || t.as_array().is_some_and(|types| types.iter().any(typed)));
        if !array {
            return Err(format!(
                "kind {kind:?} declares config_projects {key:?}, which config_schema does not \
                 type as an array"
            ));
        }
    }
    Ok(())
}

/// Clause 28 (#2709): each kind's saved-view paths (`view_kind`, `view_id`,
/// `view_query`, `view_columns`, `view_keys`) are declared only on a
/// saved-view kind (`frame: Some(Frame::SavedView)`), and every path names at
/// least one key with none blank (except `view_keys`'s `entry`, which may be
/// empty when the array holds strings directly, and must still carry no blank
/// segment when non-empty).
///
/// # Errors
///
/// A sentence naming the kind, the field and what is wrong with it.
pub fn check_saved_view_paths(d: &crate::SourceDescriptor) -> Result<(), String> {
    use knobas_spi_types::payload::{Frame, PayloadPath, field};
    for paths in &d.payload_paths {
        let scalar_fields: [(&str, &[PayloadPath]); 4] = [
            (field::VIEW_KIND, &paths.view_kind),
            (field::VIEW_ID, &paths.view_id),
            (field::VIEW_QUERY, &paths.view_query),
            (field::VIEW_COLUMNS, &paths.view_columns),
        ];
        let any_declared =
            scalar_fields.iter().any(|(_, c)| !c.is_empty()) || !paths.view_keys.is_empty();
        if !any_declared {
            continue;
        }
        let kind = &paths.kind;
        if paths.frame != Some(Frame::SavedView) {
            let field = scalar_fields
                .iter()
                .find(|(_, c)| !c.is_empty())
                .map_or(field::VIEW_KEYS, |(name, _)| *name);
            return Err(format!(
                "kind {kind:?} declares {field}, which only a saved_view kind declares"
            ));
        }
        for (field, candidates) in scalar_fields {
            for path in candidates {
                let segs = path.segments();
                if segs.is_empty() || segs.iter().any(|s| s.trim().is_empty()) {
                    return Err(format!(
                        "kind {kind:?} declares {field} {segs:?}, which must name at least one \
                         key, none of them blank"
                    ));
                }
            }
        }
        for list in &paths.view_keys {
            let at = list.at.segments();
            if at.is_empty() || at.iter().any(|s| s.trim().is_empty()) {
                return Err(format!(
                    "kind {kind:?} declares {} at {at:?}, which must name at least one key, none \
                     of them blank",
                    field::VIEW_KEYS
                ));
            }
            let entry = list.entry.segments();
            if entry.iter().any(|s| s.trim().is_empty()) {
                return Err(format!(
                    "kind {kind:?} declares {} entry {entry:?}, which must not contain a blank key",
                    field::VIEW_KEYS
                ));
            }
        }
    }
    Ok(())
}

/// Clause 20's other half: for each op the descriptor gives a reason for,
/// [`crate::Source::undeclared_reason`] answers that reason, so the drawn
/// write and the write queue's refusal say the same.
fn check_undeclared_answers(source: &dyn crate::Source, d: &crate::SourceDescriptor) {
    for (id, op) in known_write_ops(&d.id) {
        if let Some(reason) = d.undeclared_reasons.get(id) {
            let answered = source.undeclared_reason(&op);
            assert_eq!(
                answered.as_deref(),
                Some(reason.as_str()),
                "undeclared_reason for {id:?} must answer what descriptor.undeclared_reasons \
                 says, {reason:?}"
            );
        }
    }
}

/// The id clause 11 asks an adapter to perform as a source action, which it
/// must not declare. Named after the battery, so no adapter's real action
/// is called this.
const UNDECLARED_SOURCE_ACTION: &str = "contract_battery_probe";

/// Every adapter must pass. Panics with a descriptive message on violation.
///
/// `make` builds a fresh adapter simulating the requested [`Fault`]; the
/// battery calls it once per case rather than mutating one instance.
pub async fn battery<F>(make: F)
where
    F: Fn(Fault) -> Box<dyn crate::Source>,
{
    // 1. Full sync yields at least one item, all ids well-formed and namespaced to the source.
    let s = make(Fault::None);
    let d = s.descriptor();
    let src_id = d.id.clone();
    assert!(
        !src_id.trim().is_empty(),
        "descriptor.id must not be blank -- it is the namespace of every item this source emits"
    );
    assert!(
        !knobas_spi_types::entity::is_reserved_namespace(&src_id),
        "descriptor.id {src_id:?} is a namespace knobas keeps for its own entities \
         ({:?}) -- the sync engine refuses such a source outright, so an adapter named this \
         certifies here and then fails every real run",
        knobas_spi_types::entity::RESERVED_NAMESPACES
    );
    // §4.1: the id is the entity namespace, immutable once chosen, and typed
    // by a human into the Add-source form -- so it is a slug, not free text.
    // Certifying here is the difference between a red test in the adapter's
    // own suite and a source that installs and can never be renamed out of
    // its mistake.
    if let Err(error) = crate::instance::validate_instance_id(&src_id) {
        panic!("descriptor.id {src_id:?} is not a usable instance id: {error}");
    }
    let mut keyed = KeySink::default();
    let cursor = s
        .sync(None, &mut keyed)
        .await
        .expect("full sync must succeed");
    let otp_keys = keyed.keys;
    let sink = VecSink(keyed.items);
    assert!(!sink.0.is_empty(), "full sync yielded no items");
    let declared: std::collections::HashSet<String> =
        d.entity_kinds.iter().map(|k| k.id.clone()).collect();
    for it in &sink.0 {
        assert_eq!(
            it.entity.namespace, src_id,
            "item {} not namespaced to source",
            it.entity
        );
        // `EntityRef::new` does not validate, so an adapter can hand out an id
        // that no longer parses -- and Task 8 stores ids as text and reads them
        // back through `EntityRef::parse`. Round-tripping through the parser is
        // the check that matches how the id is actually used downstream.
        let id = it.entity.to_string();
        assert!(
            EntityRef::parse(&id).ok().as_ref() == Some(&it.entity),
            "item id {id:?} does not survive a round trip through EntityRef::parse: \
             namespace {:?} and key {:?} must both be non-blank, and the namespace must not \
             contain ':'",
            it.entity.namespace,
            it.entity.key
        );
        assert!(
            declared.contains(&it.kind),
            "item {} has kind {:?} not declared in descriptor.entity_kinds",
            it.entity,
            it.kind
        );
    }
    // 2. Incremental sync from the returned cursor yields no items when nothing
    //    changed, and hands the same cursor straight back.
    let mut sink2 = VecSink(Vec::new());
    let idle = s
        .sync(Some(cursor.clone()), &mut sink2)
        .await
        .expect("incremental sync must succeed");
    assert!(
        sink2.0.is_empty(),
        "incremental sync after no changes must be empty"
    );
    // The engine decides whether a run is worth an activity line by comparing
    // the cursor it handed in with the one that comes back. An adapter that
    // returns a fresh cursor for a run that fetched nothing -- a timestamp of
    // "now", say -- makes every idle poll look like a change, and a
    // five-minute scheduler then writes 288 "synced nothing" lines a day per
    // source.
    assert_eq!(
        idle, cursor,
        "an incremental sync that emitted nothing must return the cursor it was given, not a \
         new one"
    );
    // 3. A healthy adapter connects, and says what it reached. Everything the
    //    Add-source flow renders comes from here (P4), and an adapter that
    //    fails its own happy path would otherwise only be caught by `sync`.
    let healthy = s.test_connection().await;
    assert!(
        healthy.is_ok(),
        "a healthy adapter's test_connection must succeed, got {healthy:?}"
    );
    //    Auth failure maps to Unauthorized, connectivity failure to Unreachable.
    let unauthorized = make(Fault::Unauthorized).test_connection().await;
    assert!(
        matches!(unauthorized, Err(crate::SourceError::Unauthorized { .. })),
        "test_connection must map an auth failure to SourceError::Unauthorized, got \
         {unauthorized:?}"
    );
    let unreachable = make(Fault::Unreachable).test_connection().await;
    assert!(
        matches!(unreachable, Err(crate::SourceError::Unreachable(_))),
        "test_connection must map a connectivity failure to SourceError::Unreachable, got \
         {unreachable:?}"
    );
    // 4. The same mapping applies mid-sync, which is where an expired credential
    //    actually surfaces -- test_connection ran once, when the source was added.
    let unauthorized = make(Fault::Unauthorized)
        .sync(None, &mut VecSink(Vec::new()))
        .await;
    assert!(
        matches!(unauthorized, Err(crate::SourceError::Unauthorized { .. })),
        "sync must map an auth failure to SourceError::Unauthorized, got {unauthorized:?}"
    );
    let unreachable = make(Fault::Unreachable)
        .sync(None, &mut VecSink(Vec::new()))
        .await;
    assert!(
        matches!(unreachable, Err(crate::SourceError::Unreachable(_))),
        "sync must map a connectivity failure to SourceError::Unreachable, got {unreachable:?}"
    );
    // 5. Write ops the descriptor does not declare are refused, not attempted.
    //    The write queue's flush and the WASM host refuse one before it
    //    reaches any adapter (`SourceDescriptor::declares`, #1950). Over a
    //    compiled-in adapter this holds it to its own refusal, the defence
    //    behind the flush's; over a WASM guest it is the host's refusal it
    //    sees.
    if let Err(error) = check_write_ops(&d) {
        panic!("{error}");
    }
    let known = known_write_ops(&src_id);
    for (id, op) in known {
        if d.write_ops.iter().any(|w| w.as_str() == id) {
            // Declared: an adapter runs this battery against its real backend,
            // so performing the op would post an actual comment on a live
            // system. Covering a declared op is the adapter's own job.
            //
            // This branch is a safety property, not an assertion, so the
            // mutation sweep cannot see it -- `accepts_a_declared_write_op_without_calling_write`
            // pins it instead, with an adapter whose `write` panics if reached.
            continue;
        }
        let refused = s.write(op).await;
        assert!(
            matches!(refused, Err(crate::SourceError::Protocol { .. })),
            "write of {id:?}, which descriptor.write_ops does not declare, must be refused with \
             SourceError::Protocol, got {refused:?}"
        );
    }
    // 6. Declared payload paths (#277): the adapter says where its status,
    //    priority, assignee, reviewers, merged flag and project live, and this
    //    is what holds the declaration to the adapter's own corpus.
    check_payload_paths(&d, &sink.0);
    //    And where its config keeps its host's other clone addresses (#683):
    //    a schema that names the key declares it as an array of strings, or
    //    the app would read a shape the adapter never promised.
    assert!(
        d.config_schema
            .pointer(&format!("/properties/{}", crate::clone_urls::CONFIG_KEY))
            .is_none()
            || crate::clone_urls::declared(&d.config_schema),
        "config_schema property {:?} must be an array of strings",
        crate::clone_urls::CONFIG_KEY
    );
    // 7. A sink failure aborts the sync instead of being swallowed.
    let aborted = s.sync(None, &mut FailingSink).await;
    assert!(
        matches!(aborted, Err(crate::SourceError::Sink(_))),
        "a sink error must be propagated out of sync as SourceError::Sink, got {aborted:?}"
    );
    // 8. The reachable-transition read (#498): a source with no workflow
    //    refuses it **by name**, the way clause 5's undeclared write is
    //    refused.
    check_reachable_transitions(&*s, &d).await;
    // 9. The source view (#661, ADR-0020): every entity this adapter emitted
    //    answers the read without failing -- with a view, or with `None`.
    check_views(&*s, &sink.0, &d.direct_actions).await;
    // 10. Role claims (#1193, ADR-0029): every role the descriptor claims is
    //     filled to its minimum -- its kinds declared, their paths declared
    //     (and, by clause 6, held to the records above), its reads claimed,
    //     and a code host's clone URLs answered from a typed address (#1197).
    if let Err(error) = crate::role::check(&d) {
        panic!("descriptor.roles: {error}");
    }
    // 11. Source actions (#1194, ADR-0029): declared exactly when
    //     `source_action` is, each id once, and one not declared is refused.
    check_source_actions(&*s, &d).await;
    // 47. Direct actions (spec #2870, #2874, interface 1.15.0): each one the
    //     descriptor declares direct is a source action it declares, named
    //     once -- see `direct::check`; and `direct_action` refuses by name,
    //     with nothing sent (`SourceError::Protocol` with no status), every
    //     declared source action not declared direct and one nobody declares.
    //     A declared one is never sent: a direct write would change the
    //     source.
    check_direct_actions(&*s, &d).await;
    // 59. The saves whose values as read the adapter compares (#2966,
    //     interface 1.21.0): each a source action it declares, named once --
    //     see `check_compares_read`. The comparison itself is a write, which
    //     the battery never performs: `refuses_a_moved_save` holds it,
    //     against a test instance.
    if let Err(error) = check_compares_read(&d) {
        panic!("descriptor.compares_read: clause 59: {error}");
    }
    // 12. Web-address forms (#1475): each names a declared kind and reads as
    //     the paste resolver needs it to -- see `url_forms::check`.
    if let Err(error) = crate::url_forms::check(&d) {
        panic!("descriptor.url_forms: {error}");
    }
    // 13. The refresh (ADR-0031): declared exactly when it answers, kind by
    //     kind (#2146), and each kind it answers for read back as the sync
    //     emitted it; a kind read with what stands under it (ADR-0047)
    //     walked from the position the idle run of clause 2 kept.
    check_refresh(&*s, &d, &sink.0, Some(&cursor)).await;
    // 14. Code pages (#2274): each template starts with `/` and carries only
    //     its page's placeholders -- see `code_pages::check`.
    if let Some(pages) = &d.code_pages
        && let Err(error) = crate::code_pages::check(pages)
    {
        panic!("descriptor.code_pages: {error}");
    }
    // 15. A ticket's fields (ADR-0054): answered exactly when `edit_ticket`
    //     is declared, each answer in the vocabulary's rules, an empty edit
    //     and an edit of a field the answer does not offer refused before
    //     anything is sent, and every searched field's list answered.
    check_ticket_fields(&*s, &d, &sink.0).await;
    // 16. The web sign-in's pages (ADR-0050): paths after the base URL, each
    //     starting with `/` -- see `web_sign_in::check`.
    if let Some(pages) = &d.web_sign_in
        && let Err(error) = crate::web_sign_in::check(pages)
    {
        panic!("descriptor.web_sign_in: {error}");
    }
    // 17. Passwords (ADR-0056): the records are the role's and nothing else,
    //     no code key reached an item, a secret read answers for an entry and
    //     only for one, a write the source does not perform is refused
    //     before anything is sent, and a code key's format is one the
    //     descriptor declares.
    check_passwords(&*s, &d, &sink.0, &otp_keys).await;
    // The declared kind ids, which clauses 18, 21 to 23 and 26 check names
    // against.
    let kinds: Vec<&str> = d.entity_kinds.iter().map(|k| k.id.as_str()).collect();
    // 18. The web links (ux30): each template after the base URL, one per
    //     declared kind with `{key}` once -- see `web_links::check`.
    if let Some(links) = &d.web_links
        && let Err(error) = crate::web_links::check(links, &kinds)
    {
        panic!("descriptor.web_links: {error}");
    }
    // 19. The credential's spelling (#2662): a scheme word, a Basic
    //     username, a header or a query parameter the host can attach, for
    //     a token method -- see `credential::check_descriptor`.
    if let Err(error) = crate::credential::check_descriptor(&d) {
        panic!("descriptor.credential_spelling: {error}");
    }
    // 20. The reasons for writes not declared (#2663): each a known op
    //     `write_ops` leaves out, non-blank, and what `undeclared_reason`
    //     answers for it.
    if let Err(error) = check_undeclared_reasons(&d) {
        panic!("{error}");
    }
    check_undeclared_answers(&*s, &d);
    // 21. The mirror listings (#2677): their kinds declared, no section
    //     holding two kinds, and what `mirror_listing_kind` answers for each
    //     record of a declared kind -- see `check_mirror_listings`.
    if !d.mirror_listings.is_empty()
        && let Err(error) =
            check_mirror_listings(&d.mirror_listings, &kinds, &sink.0, &|entity, section| {
                s.mirror_listing_kind(entity, section)
            })
    {
        panic!("descriptor.mirror_listings: {error}");
    }
    // 22. The tree shape (#2675): its kinds declared and its paths keys,
    //     what `tree_shape` answers, and each path landing on a string or on
    //     nothing on the records above -- see `check_tree_shape`.
    if let Some(declared) = &d.tree_shape
        && let Err(error) = crate::tree::check(declared, &kinds)
            .and_then(|()| check_tree_shape(declared, s.tree_shape(), &sink.0))
    {
        panic!("descriptor.tree_shape: {error}");
    }
    // 23. The tree sections (#2676): their kinds declared, `dir` and `file`
    //     distinct, and a deep link by each spelling opens a file and a
    //     folder of each kind's tree -- see `check_tree_sections`.
    if let Some(declared) = &d.tree_sections {
        if let Err(error) = crate::view::check_tree_sections(declared, &kinds) {
            panic!("descriptor.tree_sections: {error}");
        }
        if let Err(error) = check_tree_sections(&*s, declared, &sink.0).await {
            panic!("descriptor.tree_sections: {error}");
        }
    }
    // 24. The editor's name (#2654): declared on the `page` kind alone and
    //     never at the record itself -- see `docs::check_editor_name`. Where
    //     it lands on the pages above is clause 6's.
    if let Err(error) = crate::docs::check_editor_name(&d) {
        panic!("descriptor.payload_paths: {error}");
    }
    // 25. Search aliases (#2654): each spelled as an instance id is, listed
    //     once -- see `search_aliases::check`.
    if let Err(error) = crate::search_aliases::check(&d) {
        panic!("descriptor.search_aliases: {error}");
    }
    // 26. The held shape (#2679): its kind declared and its paths keys,
    //     what `held_shape` answers, and each path landing where the
    //     held-sections pass reads it on the records above -- see
    //     `check_held_shape`.
    if let Some(declared) = &d.held_shape
        && let Err(error) = crate::held::check(declared, &kinds)
            .and_then(|()| check_held_shape(declared, s.held_shape(), &sink.0))
    {
        panic!("descriptor.held_shape: {error}");
    }
    // 27. The projects key (#2686): `config_projects` names an array
    //     property of `config_schema`, on a saved-view kind -- see
    //     `check_config_projects`.
    if let Err(error) = check_config_projects(&d) {
        panic!("descriptor.payload_paths: {error}");
    }
    // 28. Saved-view paths (#2709): `view_kind`, `view_id`, `view_query`,
    //     `view_columns` and `view_keys` sit only on a saved-view kind, and
    //     every path names non-blank keys -- see `check_saved_view_paths`.
    if let Err(error) = check_saved_view_paths(&d) {
        panic!("descriptor.payload_paths: {error}");
    }
    // 29. A custom role's page (#2725, ADR-0066): each page is a custom
    //     role's of this adapter, one per role, named in at most 32
    //     characters, none blank, and drawn from declared kinds (#2738)
    //     -- see `role::check_pages`.
    if let Err(error) = crate::role::check_pages(&d) {
        panic!("descriptor.roles: {error}");
    }
    // 30. A kind whose items expire (#2751, ADR-0068): it declares where its
    //     finished instant is and which states of its map rest, and the
    //     records above resolve the finished instant and the group -- see
    //     `expiry::check` and `expiry::ExpiryCheck`.
    if let Err(error) = crate::expiry::check(&d) {
        panic!("descriptor.payload_paths: {error}");
    }
    let mut expiry = crate::expiry::ExpiryCheck::new(&d);
    for item in &sink.0 {
        expiry.observe(&item.kind, &item.payload);
    }
    for verdict in expiry.finish() {
        if let Some(miss) = verdict.miss {
            panic!(
                "descriptor.payload_paths: kind {:?} expires, and no record resolves its {} at {}",
                verdict.kind, miss.field, miss.path
            );
        }
    }
    // 31. Where a kind's items open (#2740): a page this adapter brings and
    //     a path holding `{key}` once -- see `page::check_opens_at` -- and
    //     the address of the first record of each such kind above is a page
    //     the source answers, never no page.
    if let Err(error) = crate::page::check_opens_at(&d) {
        panic!("descriptor.payload_paths: {error}");
    }
    for paths in &d.payload_paths {
        let Some(opens) = &paths.opens_at else {
            continue;
        };
        let Some(item) = sink.0.iter().find(|item| item.kind == paths.kind) else {
            continue;
        };
        let path = opens
            .path_of(&item.entity.key)
            .expect("a well-formed path holds `{key}`, and a key is not blank");
        let address = crate::page::PageAddress::new(opens.page.clone(), path);
        match s.page_view(&address).await {
            Ok(Some(_)) => {}
            Ok(None) => panic!(
                "descriptor.payload_paths: kind {:?} opens at {address:?}, and page_view answers \
                 no page there for {}",
                paths.kind, item.entity
            ),
            Err(error) => panic!(
                "descriptor.payload_paths: kind {:?} opens at {address:?}, and page_view fails \
                 there for {}: {error}",
                paths.kind, item.entity
            ),
        }
    }
    // 32. The tones a kind counts on the nav (#2741): each is drawn by the
    //     kind's state map, named once -- see `check_nav_counts`.
    if let Err(error) = check_nav_counts(&d) {
        panic!("descriptor.payload_paths: {error}");
    }
    // 33, 35 to 39, 41 and 43 to 46. The views a walk of the pages reads
    //     keep the view clauses -- see `walk_page_views`, which the local
    //     check runs too (`knobas-adapter-check --views`).
    if let Some(fault) = walk_page_views(&*s, &d, &sink.0)
        .await
        .faults
        .into_iter()
        .next()
    {
        panic!("{fault}");
    }
    // 34. The views handed the payload (#2808): what knobas asks once the
    //     mirror holds an item live. Handed the payload the sync emitted,
    //     every live item's view, with and without its standing, and the
    //     address clause 31 opens for it answer without failing and draw
    //     what the source still has as the reads without the payload draw
    //     it: a view where they draw one, with the same sections, and the
    //     same standing.
    check_payload_views(&*s, &d, &sink.0).await;
    // 35. Only a table row's action is bulk-able (spec #2784, #2799): a
    //     bulk-able action makes its table draw a box on every row, so on
    //     the toolbar, an actions block, a page head, a note or a problem
    //     block (#2793) it means nothing -- see `SourceView::check_bulk`. Held on the addresses
    //     `walk_page_views` reads, and on every item's detail
    //     (`check_views`).
    // 39. An action that names its items is no row action (spec #2784,
    //     #2801): pressed, it writes once to each item it names, so it stands
    //     off a table row, is not bulk-able, names no `entity`, and names
    //     each item once, none blank -- see `SourceView::check_named_items`.
    //     Held where 35 is: in `walk_page_views`, the tabs it reads
    //     included, and on every item's detail (`check_views`).
    // 40. The backfill's walk (#2821): what a backfill asks once a position
    //     is stored. Handed the position the full sync returned, on a source
    //     nothing changed, `sync_anew` succeeds and hands again every item
    //     the full sync emitted live, none of them tombstoned: it is a walk
    //     from the top, not a run from the position. A run from the position
    //     it returns then hands nothing, as clause 2's does.
    check_sync_anew(&*s, &sink.0, &cursor).await;
    // 41. A search's choice of field works (#2824, interface 1.12.0): on a
    //     key the page names in `state_keys`, not the search's own, with at
    //     least one option, each worded, no two setting the same value and
    //     none a blank one -- see `SourceView::check_search_fields`. Held in
    //     `walk_page_views`, the tabs it reads included. Not on a
    //     detail: a detail has no view state, and its filters draw nothing.
    // 42. The rail drawn handed the mirror's counts (#2826, interface
    //     1.12.0): for each page that `draws` kinds, handed the full sync's
    //     live records of them and the counts of exactly those records
    //     (`RecordCount::of`), `rail_draw_with_counts` draws what
    //     `rail_draw` draws from the records alone. The counts add only what
    //     the records cannot say: every item past the newest 1,000 of a kind.
    check_rail_counts(&*s, &d, &sink.0);
    // 55. A list drawn handed the mirror's counts (#3060, interface 1.20.0):
    //     for each page that `draws` kinds, its list address (the page's
    //     own, no path, no view state), handed the same records and counts
    //     as clause 42, `page_draw_with_counts` draws what `page_draw` draws
    //     from the records alone.
    check_page_counts(&*s, &d, &sink.0);
    // 56. A kind whose items leave with their parent (#2855, ADR-0068,
    //     interface 1.21.0): a declared kind with a path to its parent's key
    //     -- see `expiry::check_leaves_with_parent`.
    if let Err(error) = crate::expiry::check_leaves_with_parent(&d) {
        panic!("descriptor.payload_paths: {error}");
    }
    // 58. What the reader can read (#3020, ADR-0073, interface 1.21.0): the
    //     tones a kind says its items can be read in are drawn by its state
    //     map, each named once -- see `check_unread` -- and each count of a
    //     page's rail that names what can be read names a kind the page
    //     draws and a tone that kind declares so -- see
    //     `PageRail::check_unread`. Held on the rail drawn from the mirror
    //     here, and on the one the source answers in `walk_page_views`.
    if let Err(error) = check_unread(&d) {
        panic!("descriptor.payload_paths: {error}");
    }
    check_drawn_unread(&*s, &d, &sink.0);
    // 60. A position it cannot go on from is said (#3145, interface 1.22.0):
    //     handed one it did not write, `sync` succeeds, walking without it,
    //     or says `Sink::position_refused`, worded, before it fails. Unsaid,
    //     a source whose removal is held back on such a position can neither
    //     carry the removal out nor be read again.
    check_unknown_position(&*s).await;
}

/// A position no adapter wrote, for clause 60.
const NO_POSITION: &str = "knobas-battery: no position";

/// Clause 60: `sync` goes on without a position it did not write, or says
/// that it cannot.
async fn check_unknown_position(s: &dyn crate::Source) {
    /// Keeps the line said of the position.
    #[derive(Default)]
    struct Refused(Option<String>);

    #[async_trait::async_trait]
    impl crate::Sink for Refused {
        async fn item(&mut self, _item: crate::SyncItem) -> Result<(), crate::SourceError> {
            Ok(())
        }

        async fn position_refused(&mut self, why: &str) {
            self.0 = Some(why.to_owned());
        }
    }

    let mut sink = Refused::default();
    if let Err(error) = s.sync(Some(NO_POSITION.to_owned()), &mut sink).await {
        assert!(
            sink.0.is_some_and(|why| !why.trim().is_empty()),
            "clause 60: sync, handed a position it did not write, fails ({error}) and does not \
             say Sink::position_refused first, with a line for the reader"
        );
    }
}

/// What a walk of a source's pages read ([`walk_page_views`]): every address
/// whose view it read, and each way a view it read broke a view clause, in
/// the battery's words, in the order the walk met them. A read that failed
/// is a fault too.
#[derive(Debug, Default)]
pub struct ViewWalk {
    pub read: Vec<crate::page::PageAddress>,
    pub faults: Vec<String>,
}

/// Walk `s`'s pages as the battery reads them and hold each view to the
/// view clauses (33, 35 to 39, 41, 43 to 46, 48 to 53 and 57), and each
/// page's rail to clause 58: the first address of each page `d` declares, the
/// address each row of its rail opens, every tab a page head of those names,
/// and, for each kind that opens at an address, that address for the first of
/// `items` of it (clause 31). The battery
/// hands its full sync's items and fails on the first fault; the local
/// check (`knobas-adapter-check --views`) runs no sync, hands none, and
/// names every fault (spec #2870, Björn's ruling of 2026-12-12).
pub async fn walk_page_views(
    s: &dyn crate::Source,
    d: &crate::SourceDescriptor,
    items: &[crate::SyncItem],
) -> ViewWalk {
    let mut read = Vec::new();
    let mut faults = Vec::new();
    // 33. The tables of a page's view name themselves apart (#2773): a read
    //     by key or past the mirror names the table it is of, so at most one
    //     table of a view names no `id` and no two share one -- see
    //     `SourceView::check_tables`. Held on the first address of each page
    //     and on the addresses clause 31 opens, wherever the source answers,
    //     and, from #2872 on, on the address each row of a page's rail opens.
    //     The external host refuses such a view as a failed read
    //     (`family::pages::page_view`), and that is how the battery sees an
    //     external adapter's, so a page's first address whose read fails
    //     fails here too.
    let mut addresses: Vec<crate::page::PageAddress> = d
        .roles
        .iter()
        .filter(|claim| claim.page.is_some())
        .map(|claim| crate::page::PageAddress::new(claim.role.clone(), ""))
        .collect();
    for paths in &d.payload_paths {
        let (Some(opens), Some(item)) = (
            &paths.opens_at,
            items.iter().find(|item| item.kind == paths.kind),
        ) else {
            continue;
        };
        if let Some(path) = opens.path_of(&item.entity.key) {
            addresses.push(crate::page::PageAddress::new(opens.page.clone(), path));
        }
    }
    // And the address each row of a page's rail opens (#2872): a lane's
    // *Settings* tab stands only on the lane's own address.
    for claim in d.roles.iter().filter(|claim| claim.page.is_some()) {
        let Ok(Some(rail)) = s.page_rail(&claim.role).await else {
            continue;
        };
        // 58. A count of the rail that can be read names what the page can
        //     count unread (#3020).
        if let Err(error) = rail.check_unread(drawn_kinds(d, &claim.role), &d.payload_paths) {
            faults.push(format!(
                "page_rail of page {:?}: clause 58: {error}",
                claim.role
            ));
        }
        let mut rows: Vec<&crate::page::RailRow> = rail.rows.iter().collect();
        while let Some(row) = rows.pop() {
            let mut address = crate::page::PageAddress::new(claim.role.clone(), row.path.clone());
            address.state = row.state.clone();
            addresses.push(address);
            rows.extend(&row.rows);
        }
    }
    // 36. A step of a steps block names only keys its page names (#2792): a
    //     press goes to the view state the step names, and a key the page
    //     does not name is dropped, so the press would lead nowhere new --
    //     see `SourceView::check_steps`, which also holds a loop's passes
    //     (spec #2857, #2865, interface 1.14.0) labelled and on those keys,
    //     from 1.16.0 (#2962) a pass left unnamed handing its `number`
    //     instead, never both, never neither, never a blank one,
    //     and the window a bar is
    //     drawn from (spec #2857, #2861, interface 1.14.0) a part of its
    //     whole. Held on the same addresses as 33,
    //     and on every item's detail (`check_views`), which names no keys.
    // 37. A problem block names what stopped (#2793): its heading is not
    //     blank -- see `SourceView::check_problems`. Its links (spec #2838,
    //     #2847, interface 1.13.0), and a table row's (#2869), are worded
    //     and name only keys its page names -- see
    //     `SourceView::check_problem_links`. From 1.17.0 (#2972) a table
    //     row's own view state stands beside its `path` and names only those
    //     keys too. On the same addresses, and on every item's detail, which
    //     names no keys.
    // 38. A timeline keeps its shape (#2794): at most `TIMELINE_ENTRIES`
    //     entries, a `total` only past what it sent, a `focus` only on an
    //     entry it sent (#2810), instants RFC 3339 and oldest first, chips
    //     worded and naming only keys its page names, a `start` (spec #2857,
    //     #2861, interface 1.14.0) only beside a `total` the entries end
    //     within, an `earlier` link only where entries stand before the
    //     first and a `later` one only where some stand after the last,
    //     each worded and on those keys, an `earlier` one naming at least
    //     one, and an entry's changes
    //     (spec #2857, #2860, interface 1.14.0) named, a local one's line
    //     not blank, each with a value before or after that keeps its
    //     shape -- see `SourceView::check_timelines`. On the same addresses and on every
    //     item's detail, which names no keys. 33 and 35 to 39 hold on every
    //     tab a page head of those addresses names too (a trace stands on its
    //     item's *Trace* tab).
    // 43. A file list keeps its shape (spec #2838, #2842, interface
    //     1.13.0): each loose file's key and path not empty, no two keys
    //     alike in a view, a `follows` naming a loose file of the same view
    //     (#2848), its pick a key the page names, a short list's
    //     `opens` (#2847) naming only keys the page names, a `total` only
    //     past the files it sent (#2869), and a `window` (spec #2857, #2861,
    //     interface 1.14.0) that is a part of its whole -- see
    //     `SourceView::check_file_lists`; and an item a loose file names
    //     of one of the source's `entity_kinds` (#2843) -- see
    //     `SourceView::check_loose_items`. Held in this loop, the tabs it
    //     reads included (a transfer's messages stand on its *Messages*
    //     tab).
    // 44. A values by step block keeps its shape (spec #2857, #2862,
    //     interface 1.14.0): its columns in order, apart and inside its
    //     window; its labels and names not blank; a name with its line once
    //     among the values before the first column; its writes in order, by
    //     entry and instant, each with a value before or after and in a
    //     column's range or before the first one; its focus in a
    //     column; where the item stands in one too, or among the entries its
    //     window leaves out; a value's text at most `VALUE_TEXT` bytes; and
    //     only keys its page names opened; from 1.16.0 (spec #2939, #2942)
    //     its `view` one of `step_by_step` and `changes`, its `pick` a key
    //     its page names, a parameter (a write with a `side`) with an
    //     `after`, an `expression` at most `EXPRESSION` bytes, and
    //     (#2946) a loop's `loop` line not blank and its nested `passes`
    //     inside it, apart and in order, labelled or (#2962) left unnamed
    //     with their `number`, never both, never neither, never a blank
    //     one, while every step is labelled, on its page's keys and
    //     with no passes, `loop` or `keeps` of their own, (#2947) a
    //     column's `keeps` only on one with passes, each name once and
    //     none blank, (#2944) its `keys`
    //     and `unset` each naming a name once, none blank, and (#2945) on
    //     every step and pass a `lines` tone `err` or `warn` with words, and
    //     every chip it `called` or a line names worded and on its page's
    //     keys, a gone one leading nowhere (`Chip::check`); from 1.17.0
    //     (#2959) its `earlier` and `later` held as 38 holds a timeline's:
    //     each beside a `window`, worded and on its page's keys, no
    //     `earlier` at the first entry or with no view state, no `later` at
    //     the last -- see
    //     `SourceView::check_values_by_step`. On the same addresses,
    //     the tabs among them, and on every item's detail, which names no
    //     keys. An item a held loose file names falls under 43.
    // 45. A picture can be drawn with its marks on it (spec #2857, #2866,
    //     interface 1.14.0): its loose file's key and path not empty, one
    //     that never changes, of a type knobas draws; a width and a height,
    //     both or neither, not 0; and each mark labelled, its tip, where
    //     given, not blank, its count, where given, not 0, its box not
    //     empty and within the width and the height given, its radius, where
    //     given, on a box only and from 0 to half its smaller side (#2902),
    //     opening only keys the page names -- see
    //     `SourceView::check_pictures`. A picture drawn as a dialog (spec
    //     #2939, #2949, interface 1.16.0) has words for its button, and a
    //     mark's detail has something in it, each fact labelled and each
    //     chip it called worded and on the page's keys, as clause 48 holds
    //     a chip. An item its loose file names is held by 43. Held in this
    //     loop, the tabs it reads included.
    // 46. A form keeps its shape (spec #2870, #2872, interface 1.15.0): each
    //     field labelled, its id not blank and apart from the form's others,
    //     a choice holding a value among its options, a number holding a
    //     number or nothing, and its *Save* and *Test* source actions the
    //     descriptor declares, *Test* a direct check and, where the form
    //     holds a secret, *Save* a direct write (#2875) -- see
    //     `SourceView::check_forms`. Held in this
    //     loop, the tabs it reads included, and on the addresses a page's
    //     rail opens, which this loop reads too (a lane's *Settings* tab).
    // 48. A table's chip and span cells keep their shape (spec #2939, #2941,
    //     interface 1.16.0): a chip worded, setting only keys the page
    //     names, a gone one leading nowhere; a span whose `to` is not before
    //     its `from`, instants in RFC 3339, its pieces inside it and in
    //     order; from 1.21.0 (#3014) a column's `align` the word `end`, on a
    //     `text` or a `mono` column -- see `SourceView::check_table_cells`. On the same
    //     addresses, the tabs among them, and on every item's detail, which
    //     names no keys.
    // 49. Direct only, the ask and the address after (spec #2879, #2882,
    //     interface 1.16.0): a direct-only action is declared as one sent
    //     directly, and as a write, never a check -- see
    //     `direct::check_only`, held where clause 47 is; no button the shell
    //     queues offers it, a form's ask has words and its address after
    //     sets only keys its page names -- see
    //     `SourceView::check_direct_only`. Held in this loop, the tabs it
    //     reads included, and on every item's detail, which names no keys
    //     and where no form is saved by a direct-only action, since a detail
    //     sends nothing directly.
    // 50. A form's loose-file field (spec #2879, #2883, interface 1.16.0)
    //     names a loose file by a key and a path that are not blank, and a
    //     form that holds one is saved by a direct write, never queued --
    //     see `SourceView::check_loose_fields`. Its item, where it names one,
    //     is held by 43. Held in this loop, the tabs it reads included, and
    //     on every item's detail.
    // 51. A call tree keeps its shape (#2982, interface 1.17.0): at most one
    //     a view; its rows keyed apart, each a chip worded and on the page's
    //     keys or a line with words and nothing else; a state worded; at
    //     most two quiet values, of the kinds a row draws, from 1.21.0
    //     (#3014) a `length` among them, its `since` RFC 3339; children sent or
    //     unsent, never both, an unsent count not 0; and exactly one row
    //     `here` -- see `SourceView::check_call_trees` and
    //     `call_tree::check_rows`. Each row's children that were not sent
    //     are read once (`Source::page_branch`), a tree the rules refuse
    //     aside, and the answer is held to the same rules with no row
    //     `here`, its keys apart from the tree's; it may be no row, but not
    //     none, which would leave the row's children unread. Held in this loop, the
    //     tabs it reads included, and on every item's detail, which names no
    //     keys.
    // 52. A panel, a lead, a links block and a page head's keys keep their
    //     shape (#2972, interface 1.17.0): a panel headed and worded, its
    //     link on the page's keys, holding no panel or page head at any
    //     depth; a lead worded and short; one to eight links, each worded
    //     and on the page's keys; a head's keys named and apart -- see
    //     `SourceView::check_page_parts`. Held in this loop, the tabs it
    //     reads included, and on every item's detail, which names no keys.
    // 53. A form's proposed values and its proposal keep their shape (#3019,
    //     interface 1.18.0): a field with `proposed` is editable, belongs to
    //     a form carrying `proposal`, and its proposed value obeys the kind's
    //     rule (choice among options, number finite or empty); `proposal.from`
    //     is not blank; `proposal.dismiss` sets only keys the page names; and
    //     every id in `proposal.unchanged_secrets` names a `secret` field of
    //     the form, once -- see `SourceView::check_form_proposals`. Held in
    //     this loop, the tabs it reads included, and on every item's detail,
    //     which names no keys.
    // 57. A view's `zone` is one the shell can say its times in (#3002,
    //     interface 1.21.0): not blank, and `UTC` or a place of the IANA
    //     database by its name, no offset and no abbreviation -- see
    //     `SourceView::check_zone`. Held in this loop, the tabs it reads
    //     included, and on every answer of an item's detail.
    let mut seen: Vec<crate::page::PageAddress> = Vec::new();
    while let Some(address) = addresses.pop() {
        if seen.contains(&address) {
            continue;
        }
        seen.push(address.clone());
        match s.page_view(&address).await {
            Ok(Some(view)) => {
                read.push(address.clone());
                for block in view.every_block() {
                    let crate::view::Block::PageHead { tabs, .. } = block else {
                        continue;
                    };
                    // A tab opens on the address it stands on, its state
                    // kept and the tab's key set, or dropped for the tab
                    // that sets none, as the shell's tab does: a lane's
                    // *Settings* stands on the address its rail row opens.
                    for tab in tabs {
                        let mut open = address.clone();
                        match &tab.value {
                            Some(value) => {
                                open.state.insert(tab.key.clone(), vec![value.clone()]);
                            }
                            None => {
                                open.state.remove(&tab.key);
                            }
                        }
                        addresses.push(open);
                    }
                }
                if let Err(error) = view.check_tables() {
                    faults.push(format!("page_view of {address:?}: clause 33: {error}"));
                }
                let keys = d
                    .roles
                    .iter()
                    .find(|claim| claim.role == address.page)
                    .and_then(|claim| claim.page.as_ref())
                    .map(|page| page.state_keys.as_slice())
                    .unwrap_or_default();
                if let Err(error) = view.check_steps(keys) {
                    faults.push(format!("page_view of {address:?}: clause 36: {error}"));
                }
                if let Err(error) = view.check_problems() {
                    faults.push(format!("page_view of {address:?}: clause 37: {error}"));
                }
                if let Err(error) = view.check_problem_links(keys) {
                    faults.push(format!("page_view of {address:?}: clause 37: {error}"));
                }
                if let Err(error) = view.check_bulk() {
                    faults.push(format!("page_view of {address:?}: clause 35: {error}"));
                }
                if let Err(error) = view.check_timelines(keys) {
                    faults.push(format!("page_view of {address:?}: clause 38: {error}"));
                }
                if let Err(error) = view.check_named_items() {
                    faults.push(format!("page_view of {address:?}: clause 39: {error}"));
                }
                if let Err(error) = view.check_search_fields(keys) {
                    faults.push(format!("page_view of {address:?}: clause 41: {error}"));
                }
                if let Err(error) = view.check_file_lists(keys) {
                    faults.push(format!("page_view of {address:?}: clause 43: {error}"));
                }
                if let Err(error) = view.check_values_by_step(keys) {
                    faults.push(format!("page_view of {address:?}: clause 44: {error}"));
                }
                if let Err(error) = view.check_pictures(keys) {
                    faults.push(format!("page_view of {address:?}: clause 45: {error}"));
                }
                if let Err(error) = view.check_forms(&d.source_actions, &d.direct_actions) {
                    faults.push(format!("page_view of {address:?}: clause 46: {error}"));
                }
                if let Err(error) = view.check_table_cells(keys) {
                    faults.push(format!("page_view of {address:?}: clause 48: {error}"));
                }
                if let Err(error) = view.check_direct_only(&d.direct_actions, keys) {
                    faults.push(format!("page_view of {address:?}: clause 49: {error}"));
                }
                if let Err(error) = view.check_loose_fields(&d.direct_actions) {
                    faults.push(format!("page_view of {address:?}: clause 50: {error}"));
                }
                // A tree refused is not read further: one past 2,000 rows
                // would cost a branch read for each of them.
                if let Err(error) = view.check_call_trees(keys) {
                    faults.push(format!("page_view of {address:?}: clause 51: {error}"));
                } else {
                    faults.extend(
                        check_branches(s, &address, &view, keys)
                            .await
                            .into_iter()
                            .map(|error| format!("page_view of {address:?}: clause 51: {error}")),
                    );
                }
                if let Err(error) = view.check_page_parts(keys) {
                    faults.push(format!("page_view of {address:?}: clause 52: {error}"));
                }
                if let Err(error) = view.check_form_proposals(keys) {
                    faults.push(format!("page_view of {address:?}: clause 53: {error}"));
                }
                if let Err(error) = view.check_zone() {
                    faults.push(format!("page_view of {address:?}: clause 57: {error}"));
                }
                let kinds: Vec<&str> = d.entity_kinds.iter().map(|k| k.id.as_str()).collect();
                if let Err(error) = view.check_loose_items(&kinds) {
                    faults.push(format!("page_view of {address:?}: clause 43: {error}"));
                }
            }
            Ok(None) => {}
            Err(error) => faults.push(format!("page_view of {address:?} fails: {error}")),
        }
    }
    ViewWalk { read, faults }
}

/// Clause 51: each row of `view`'s call tree whose children were not sent,
/// read once by its key, answers rows as the tree's are, none `here`, keyed
/// apart from the tree's and from each other branch's. No rows is an answer
/// (the children went since the tree was sent); no branch read (`Ok(None)`)
/// is a fault, as is a failed read: the reader could never open the row.
async fn check_branches(
    s: &dyn crate::Source,
    address: &crate::page::PageAddress,
    view: &crate::view::SourceView,
    keys: &[String],
) -> Vec<String> {
    let mut faults = Vec::new();
    for block in view.every_block() {
        let crate::view::Block::CallTree { rows } = block else {
            continue;
        };
        let mut seen: std::collections::HashSet<String> = rows
            .iter()
            .flat_map(crate::call_tree::CallRow::every_row)
            .map(|row| row.key.clone())
            .collect();
        let unsent: Vec<&str> = rows
            .iter()
            .flat_map(crate::call_tree::CallRow::every_row)
            .filter(|row| row.unsent.is_some())
            .map(|row| row.key.as_str())
            .collect();
        for key in unsent {
            let on = format!("the branch read of row {key:?}");
            match s.page_branch(address, key).await {
                Ok(None) => faults.push(format!(
                    "{on} answers none: a row sent `unsent` is read by `page_branch` when the \
                     reader opens it, so answer its children there, or send them in `rows`"
                )),
                Ok(Some(branch)) => {
                    if let Err(error) = crate::call_tree::check_rows(&on, &branch, keys, false) {
                        faults.push(error);
                    }
                    for row in branch.iter().flat_map(crate::call_tree::CallRow::every_row) {
                        if !seen.insert(row.key.clone()) {
                            faults.push(format!(
                                "{on} answers a row keyed {:?}, which the tree or another branch \
                                 already holds: each row of a tree is keyed apart from every other",
                                row.key
                            ));
                        }
                    }
                }
                Err(error) => faults.push(format!("{on} fails: {error}")),
            }
        }
    }
    faults
}

/// Clause 42: handed the counts of the records it is handed, the rail drawn
/// with counts is the rail drawn from the records alone.
fn check_rail_counts(
    s: &dyn crate::Source,
    d: &crate::SourceDescriptor,
    items: &[crate::SyncItem],
) {
    for (role, records, counts) in drawn_pages(d, items) {
        assert_eq!(
            s.rail_draw_with_counts(role, &records, &counts),
            s.rail_draw(role, &records),
            "clause 42: rail_draw_with_counts of page {role:?}, handed the counts of the records \
             it is handed, must draw what rail_draw draws from those records",
        );
    }
}

/// Clause 58 on the rail each page draws from the mirror.
fn check_drawn_unread(
    s: &dyn crate::Source,
    d: &crate::SourceDescriptor,
    items: &[crate::SyncItem],
) {
    for (role, records, counts) in drawn_pages(d, items) {
        let Some(rail) = s.rail_draw_with_counts(role, &records, &counts) else {
            continue;
        };
        if let Err(error) = rail.check_unread(drawn_kinds(d, role), &d.payload_paths) {
            panic!("rail_draw_with_counts of page {role:?}: clause 58: {error}");
        }
    }
}

/// The kinds the page `role` of `d` draws from.
fn drawn_kinds<'d>(d: &'d crate::SourceDescriptor, role: &str) -> &'d [String] {
    d.roles
        .iter()
        .find(|claim| claim.role == role)
        .and_then(|claim| claim.page.as_ref())
        .map(|page| page.draws.as_slice())
        .unwrap_or_default()
}

/// Each page of `d` drawn from the mirror, by its role: the live items of
/// the kinds it draws, as records, and their counts
/// ([`RecordCount::of`](crate::page::RecordCount::of)). What clauses 42
/// and 55 hand a draw with counts and one without, and what clause 58 draws a
/// rail from.
fn drawn_pages<'d>(
    d: &'d crate::SourceDescriptor,
    items: &[crate::SyncItem],
) -> Vec<(
    &'d str,
    Vec<crate::page::PageRecord>,
    Vec<crate::page::RecordCount>,
)> {
    d.roles
        .iter()
        .filter_map(|claim| {
            let page = claim.page.as_ref().filter(|page| !page.draws.is_empty())?;
            let records: Vec<crate::page::PageRecord> = items
                .iter()
                .filter(|item| !item.deleted && page.draws.contains(&item.kind))
                .map(|item| crate::page::PageRecord {
                    id: item.entity.to_string(),
                    kind: item.kind.clone(),
                    payload: item.payload.clone(),
                })
                .collect();
            let counts =
                crate::page::RecordCount::of(&d.id, &page.draws, &records, &d.payload_paths);
            Some((claim.role.as_str(), records, counts))
        })
        .collect()
}

/// Clause 55: handed the counts of the records it is handed, a page's list
/// drawn with counts is the list drawn from the records alone.
fn check_page_counts(
    s: &dyn crate::Source,
    d: &crate::SourceDescriptor,
    items: &[crate::SyncItem],
) {
    for (role, records, counts) in drawn_pages(d, items) {
        let address = crate::page::PageAddress::new(role, "");
        assert_eq!(
            s.page_draw_with_counts(&address, &records, &counts),
            s.page_draw(&address, &records),
            "clause 55: page_draw_with_counts of page {role:?}'s list, handed the counts of the \
             records it is handed, must draw what page_draw draws from those records",
        );
    }
}

/// Clause 40: a backfill handed the position it discards walks from the top.
async fn check_sync_anew(s: &dyn crate::Source, items: &[crate::SyncItem], cursor: &str) {
    let mut walked = VecSink(Vec::new());
    let next = s
        .sync_anew(cursor.to_owned(), &mut walked)
        .await
        .unwrap_or_else(|error| {
            panic!("sync_anew, handed the position the full sync returned, fails: {error}")
        });
    for item in items.iter().filter(|item| !item.deleted) {
        let again = walked.0.iter().find(|w| w.entity == item.entity);
        assert!(
            again.is_some_and(|again| !again.deleted),
            "sync_anew, handed the position the full sync returned, must hand {} again, live: \
             a backfill walks from the top, whatever position it is handed",
            item.entity
        );
    }
    let mut idle = VecSink(Vec::new());
    s.sync(Some(next), &mut idle)
        .await
        .expect("a run from the position sync_anew returned must succeed");
    assert!(
        idle.0.is_empty(),
        "a run from the position sync_anew returned, on a source nothing changed, must hand \
         nothing"
    );
}

/// Clause 34: the reads handed the payload agree with the reads without it
/// for every item the sync emitted live, which the source still has.
async fn check_payload_views(
    s: &dyn crate::Source,
    d: &crate::SourceDescriptor,
    items: &[crate::SyncItem],
) {
    fn sections(view: Option<&crate::view::SourceView>) -> Option<Vec<(&str, bool)>> {
        view.map(|view| {
            view.sections
                .iter()
                .map(|section| (section.id.as_str(), section.deferred))
                .collect()
        })
    }
    for item in items.iter().filter(|item| !item.deleted) {
        let id = item.entity.to_string();
        let plain = s
            .view(&id, None)
            .await
            .unwrap_or_else(|error| panic!("the source view of {id} fails: {error}"));
        let with = s
            .view_with_payload(&id, None, &item.payload)
            .await
            .unwrap_or_else(|error| {
                panic!(
                    "view_with_payload of {id}, handed the payload the sync emitted, fails: {error}"
                )
            });
        assert_eq!(
            sections(with.as_ref()),
            sections(plain.as_ref()),
            "view_with_payload of {id}, an item the source still has, must draw the sections \
             view draws"
        );
        let standing = s
            .view_with_standing(&id, None)
            .await
            .unwrap_or_else(|error| panic!("view_with_standing of {id} fails: {error}"));
        let both = s
            .view_with_standing_and_payload(&id, None, &item.payload)
            .await
            .unwrap_or_else(|error| {
                panic!(
                    "view_with_standing_and_payload of {id}, handed the payload the sync \
                     emitted, fails: {error}"
                )
            });
        assert_eq!(
            (sections(both.answer.as_ref()), both.standing),
            (sections(standing.answer.as_ref()), standing.standing),
            "view_with_standing_and_payload of {id}, an item the source still has, must draw \
             the sections and say the standing view_with_standing does"
        );
    }
    for paths in &d.payload_paths {
        let (Some(opens), Some(item)) = (
            &paths.opens_at,
            items
                .iter()
                .find(|item| item.kind == paths.kind && !item.deleted),
        ) else {
            continue;
        };
        let Some(path) = opens.path_of(&item.entity.key) else {
            continue;
        };
        let address = crate::page::PageAddress::new(opens.page.clone(), path);
        let plain = s
            .page_view(&address)
            .await
            .unwrap_or_else(|error| panic!("page_view of {address:?} fails: {error}"));
        let with = s
            .page_view_with_payload(&address, &item.payload)
            .await
            .unwrap_or_else(|error| {
                panic!(
                    "page_view_with_payload of {address:?}, handed the payload the sync emitted \
                     for {}, fails: {error}",
                    item.entity
                )
            });
        if let Some(view) = &with
            && let Err(error) = view.check_tables()
        {
            panic!("page_view_with_payload of {address:?}: {error}");
        }
        assert_eq!(
            sections(with.as_ref()),
            sections(plain.as_ref()),
            "page_view_with_payload of {address:?}, the address of {}, which the source still \
             has, must draw the sections page_view draws",
            item.entity
        );
    }
}

/// Clause 26 past [`crate::held::check`]'s rules: `answered`, what the
/// source's `held_shape` answers, is the declared shape (the WASM host
/// answers the method with it, so a source that answers another one holds
/// sections its descriptor never named), and on `items` each declared path
/// of the kind lands on nothing or on what the held-sections pass reads as
/// text (`payload #>> path`), and on that on at least one record of the
/// kind the corpus holds: the state, the two commits and, where declared,
/// the count. The state and the commits are strings; the count a string or
/// a number (a pull request's `review_comments`).
///
/// # Errors
///
/// The first rule broken, in words.
pub fn check_held_shape(
    declared: &crate::held::DeclaredHeldShape,
    answered: Option<crate::held::HeldShape>,
    items: &[crate::SyncItem],
) -> Result<(), String> {
    let answered = answered.map(|shape| shape.declared());
    if answered.as_ref() != Some(declared) {
        return Err(format!(
            "the source's held_shape answers {answered:?}, not the declared {declared:?}"
        ));
    }
    let mut paths: Vec<(&str, &[String], bool)> = vec![
        ("state", &declared.state, false),
        ("base", &declared.base, false),
        ("head", &declared.head, false),
    ];
    if let Some(count) = &declared.count {
        paths.push(("count", count, true));
    }
    let records: Vec<&crate::SyncItem> = items
        .iter()
        .filter(|item| item.kind == declared.kind && !item.deleted)
        .collect();
    for (what, path, numbers) in paths {
        let mut landed = false;
        for item in &records {
            let value = path
                .iter()
                .try_fold(&item.payload, |at, key| at.get(key.as_str()));
            match value {
                None | Some(serde_json::Value::Null) => {}
                Some(serde_json::Value::String(_)) => landed = true,
                Some(serde_json::Value::Number(_)) if numbers => landed = true,
                Some(other) => {
                    return Err(format!(
                        "{what} {path:?} lands on {other} on {}, not on {}",
                        item.entity,
                        if numbers {
                            "a string or a number"
                        } else {
                            "a string"
                        }
                    ));
                }
            }
        }
        if !records.is_empty() && !landed {
            return Err(format!(
                "{what} {path:?} lands on nothing on any {:?} record the sync emitted",
                declared.kind
            ));
        }
    }
    Ok(())
}

/// Clause 23 past [`crate::view::check_tree_sections`]'s rules: for the first
/// record of each declared kind whose view draws its tree's top, the first
/// file and the first folder of that top open by the declared spellings,
/// `file` and `dir` followed by the name, as a deep link builds them before
/// any listing named their sections: a `File` block of that path, and a
/// `Tree` block. A kind whose view draws no top here is not weighed.
///
/// # Errors
///
/// The first section that did not open as its spelling says, in words.
pub async fn check_tree_sections(
    s: &dyn crate::Source,
    declared: &crate::view::DeclaredTreeSections,
    items: &[crate::SyncItem],
) -> Result<(), String> {
    use crate::view::{Block, EntryKind};
    for kind in &declared.kinds {
        let Some(item) = items.iter().find(|i| &i.kind == kind && !i.deleted) else {
            continue;
        };
        let entity = item.entity.to_string();
        let Ok(Some(view)) = s.view(&entity, None).await else {
            continue;
        };
        let top = view
            .sections
            .iter()
            .flat_map(|s| &s.blocks)
            .find_map(|b| match b {
                Block::Tree { trail, entries, .. } if trail.len() <= 1 => Some(entries.clone()),
                _ => None,
            });
        let Some(entries) = top else { continue };
        let first = |wanted: EntryKind| entries.iter().find(|e| e.kind == wanted);
        let entity = entity.as_str();
        let blocks = |section: String| async move {
            match s.view(entity, Some(&section)).await {
                Ok(Some(view)) => Ok(view
                    .sections
                    .into_iter()
                    .flat_map(|s| s.blocks)
                    .collect::<Vec<_>>()),
                other => Err(format!("{section:?} of {entity} answers {other:?}")),
            }
        };
        if let Some(file) = first(EntryKind::File) {
            let section = format!("{}{}", declared.sections.file, file.name);
            let found = blocks(section.clone()).await?;
            if !found
                .iter()
                .any(|b| matches!(b, Block::File { path, .. } if *path == file.name))
            {
                return Err(format!(
                    "{section:?} of {} opens no file {:?}",
                    item.entity, file.name
                ));
            }
        }
        if let Some(dir) = first(EntryKind::Dir) {
            let section = format!("{}{}", declared.sections.dir, dir.name);
            let found = blocks(section.clone()).await?;
            if !found.iter().any(|b| matches!(b, Block::Tree { .. })) {
                return Err(format!(
                    "{section:?} of {} opens no folder {:?}",
                    item.entity, dir.name
                ));
            }
        }
    }
    Ok(())
}

/// Clause 22 past [`crate::tree::check`]'s rules: `answered`, what the
/// source's `tree_shape` answers, is the declared shape (the WASM host
/// answers the method with it, so a source that answers another one plans
/// its tree pass from records it never said it keeps), and on `items`
/// each declared path of a kind lands on a string or on nothing, and on a
/// string on at least one record of each kind the corpus holds, as clause
/// 6 weighs a declared path. The tree pass reads them as text
/// (`payload #>> path`): a path into a number or an object plans nothing.
///
/// # Errors
///
/// The first rule broken, in words.
pub fn check_tree_shape(
    declared: &crate::tree::DeclaredTreeShape,
    answered: Option<crate::tree::TreeShape>,
    items: &[crate::SyncItem],
) -> Result<(), String> {
    let answered = answered.map(|shape| shape.declared());
    if answered.as_ref() != Some(declared) {
        return Err(format!(
            "the source's tree_shape answers {answered:?}, not the declared {declared:?}"
        ));
    }
    let mut paths: Vec<(&str, &str, &[String])> = vec![
        (
            &declared.repository,
            "default_branch",
            &declared.default_branch,
        ),
        (&declared.branch, "branch_name", &declared.branch_name),
        (&declared.branch, "branch_commit", &declared.branch_commit),
    ];
    if let Some(pull) = &declared.pull {
        paths.push((&pull.kind, "pull.head", &pull.head));
        paths.push((&pull.kind, "pull.state", &pull.state));
    }
    for (kind, what, path) in paths {
        let mut landed = false;
        let mut seen = false;
        for item in items
            .iter()
            .filter(|item| item.kind == kind && !item.deleted)
        {
            seen = true;
            let value = path
                .iter()
                .try_fold(&item.payload, |at, key| at.get(key.as_str()));
            match value {
                None | Some(serde_json::Value::Null) => {}
                Some(serde_json::Value::String(_)) => landed = true,
                Some(other) => {
                    return Err(format!(
                        "{what} {path:?} lands on {other} on {}, not on a string",
                        item.entity
                    ));
                }
            }
        }
        if seen && !landed {
            return Err(format!(
                "{what} {path:?} lands on no string on any {kind:?} record the sync emitted"
            ));
        }
    }
    Ok(())
}

/// Clause 21: `listings` in [`crate::mirror::check`]'s rules against the
/// descriptor's `kinds`, and `answered`, what the source's
/// `mirror_listing_kind` answers, naming the declared held kind for each
/// section of each record in `items` of the listing's kind: the WASM host
/// answers the method with the declaration, so a source that answers
/// otherwise draws a page from records it never said it lists.
///
/// # Errors
///
/// The first rule broken, in words.
pub fn check_mirror_listings(
    listings: &[crate::mirror::MirrorListing],
    kinds: &[&str],
    items: &[crate::SyncItem],
    answered: &dyn Fn(&str, Option<&str>) -> Option<&'static str>,
) -> Result<(), String> {
    crate::mirror::check(listings, kinds)?;
    for listing in listings {
        let section = listing.section.as_deref();
        for item in items
            .iter()
            .filter(|item| item.kind == listing.kind && !item.deleted)
        {
            let entity = item.entity.to_string();
            let answer = answered(&entity, section);
            if answer != Some(listing.holds.as_str()) {
                return Err(format!(
                    "mirror_listing_kind({entity}, {section:?}) answers {answer:?}, not the \
                     declared {:?}",
                    listing.holds
                ));
            }
        }
    }
    Ok(())
}

/// Clause 17 rule 2: the first code key handed over that appears in an
/// item's title, body text or payload, in any case, with the item. A key
/// under four characters is not looked for: it would be found by chance.
fn leaked_key<'a>(
    keys: &'a [(String, crate::passwords::OtpKey)],
    items: &'a [crate::SyncItem],
) -> Option<(&'a str, &'a crate::SyncItem)> {
    keys.iter().find_map(|(entity, key)| {
        let secret = key.secret.expose();
        if secret.len() < 4 {
            return None;
        }
        let needle = secret.to_ascii_lowercase();
        items
            .iter()
            .find(|item| {
                format!("{}\n{}\n{}", item.title, item.body_text, item.payload)
                    .to_ascii_lowercase()
                    .contains(&needle)
            })
            .map(|item| (entity.as_str(), item))
    })
}

/// Clause 17: the Passwords role (ADR-0056), over what the adapter's own
/// full sync emitted and the code keys it handed the sink. Each rule panics
/// with its number, so a fake that breaks one names it.
///
/// Rule 5 reads one password: on a real password manager that is one line
/// in its audit log, and only one.
pub async fn check_passwords(
    s: &dyn crate::Source,
    d: &crate::SourceDescriptor,
    items: &[crate::SyncItem],
    keys: &[(String, crate::passwords::OtpKey)],
) {
    use crate::passwords::{
        ENTRY_KIND, EntryRecord, FOLDER_KIND, OTP_UNREADABLE, SecretAnswer, SecretAsk, SecretRef,
        SecretText, Write, WriteKind,
    };
    let claims = d.roles.iter().any(|c| c.role == crate::role::PASSWORDS);
    if !claims {
        // Rule 7: a source that is no password manager answers no secret and
        // performs no password write.
        if let Some(first) = items.first() {
            let answer = s
                .read_secret(&SecretAsk {
                    entity: first.entity.to_string(),
                    which: SecretRef::Password,
                    comment: None,
                    folder: None,
                })
                .await;
            assert!(
                matches!(answer, Ok(SecretAnswer::NotOffered)),
                "clause 17 rule 7: a source with no passwords claim must answer read_secret with \
                 NotOffered, got {answer:?}"
            );
        }
        let refused = s
            .passwords_write(Write::RequestAccess {
                entity: format!("{}:contract-battery-probe", d.id),
                comment: "contract battery".into(),
            })
            .await;
        assert!(
            matches!(
                refused,
                Err(crate::SourceError::Protocol { status: None, .. })
            ),
            "clause 17 rule 7: a source with no passwords claim must refuse passwords_write by \
             name with no status, got {:?}",
            refused.map(|_| ())
        );
        assert!(
            keys.is_empty(),
            "clause 17 rule 7: a source with no passwords claim handed {} code keys to the sink",
            keys.len()
        );
        return;
    }
    let offers = d
        .passwords
        .as_ref()
        .expect("clause 10 holds a passwords claim to descriptor.passwords");

    // Rule 1: every record decodes as its kind's.
    let mut entries: Vec<(&crate::SyncItem, EntryRecord)> = Vec::new();
    for item in items {
        if let Err(why) = crate::passwords::check_payload(&item.kind, &item.payload) {
            panic!(
                "clause 17 rule 1: {} of kind {:?} carries a payload that is not its record: {why}",
                item.entity, item.kind
            );
        }
        if item.kind == ENTRY_KIND {
            let record: EntryRecord = serde_json::from_value(item.payload.clone())
                .expect("rule 1 decoded it a line above");
            entries.push((item, record));
        }
    }

    // Rule 2: no key handed over appears in any title, body text or payload
    // string, in any case.
    if let Some((entity, item)) = leaked_key(keys, items) {
        panic!(
            "clause 17 rule 2: the code key handed over for {entity} appears in {}'s title, \
             body text or payload",
            item.entity
        );
    }

    // Rule 3: an entry says it has a readable code key exactly when one was
    // handed over for it.
    let keyed: std::collections::HashSet<&str> = keys.iter().map(|(e, _)| e.as_str()).collect();
    for (item, record) in &entries {
        let id = item.entity.to_string();
        let says = record
            .otp
            .as_ref()
            .is_some_and(|otp| otp.format != OTP_UNREADABLE);
        assert_eq!(
            says,
            keyed.contains(id.as_str()),
            "clause 17 rule 3: {id}'s record says otp {:?}, and the sink {} a key for it",
            record.otp.as_ref().map(|o| o.format.as_str()),
            if keyed.contains(id.as_str()) {
                "was handed"
            } else {
                "was not handed"
            }
        );
    }
    for (entity, _) in keys {
        assert!(
            entries
                .iter()
                .any(|(item, _)| item.entity.to_string() == *entity),
            "clause 17 rule 3: a code key was handed over for {entity}, which the sync emitted \
             no entry for"
        );
    }

    // Rule 9 (#2670): an entry's code key was found in a format the
    // descriptor declares, the one Settings' table lists it under, or it is
    // a key knobas could not read.
    for (item, record) in &entries {
        if let Some(otp) = &record.otp {
            assert!(
                otp.format == OTP_UNREADABLE
                    || offers.otp_formats.iter().any(|f| f.id == otp.format),
                "clause 17 rule 9: {}'s record says its code key is in format {:?}, which \
                 descriptor.passwords.otp_formats does not declare ({:?})",
                item.entity,
                otp.format,
                offers
                    .otp_formats
                    .iter()
                    .map(|f| f.id.as_str())
                    .collect::<Vec<_>>()
            );
        }
    }

    // Rule 4: an entry is found by its open text and nothing else: the body
    // text is the role's own (`passwords::entry_body_text`).
    for (item, record) in &entries {
        assert_eq!(
            item.body_text,
            crate::passwords::entry_body_text(record),
            "clause 17 rule 4: {}'s body text is not the role's (username, address, notes and \
             the custom fields the listing sent)",
            item.entity
        );
    }

    // Rule 5: the password of the first readable entry is answered, asked
    // for, or gated, and never "not offered". One read only.
    if let Some((item, _)) = entries.iter().find(|(_, r)| r.can_read) {
        let answer = s
            .read_secret(&SecretAsk {
                entity: item.entity.to_string(),
                which: SecretRef::Password,
                comment: None,
                folder: None,
            })
            .await;
        assert!(
            matches!(
                answer,
                Ok(SecretAnswer::Value(_)
                    | SecretAnswer::CommentRequired { .. }
                    | SecretAnswer::ApprovalRequired { .. })
            ),
            "clause 17 rule 5: read_secret for the password of {} must answer a value, a \
             comment or an approval to ask for, got {:?}",
            item.entity,
            answer.as_ref().map(|_| "an answer")
        );
    }

    // Rule 6: an entity that is no entry answers NotOffered.
    let not_an_entry = items.iter().find(|i| i.kind == FOLDER_KIND).map_or_else(
        || format!("{}:contract-battery-probe", d.id),
        |i| i.entity.to_string(),
    );
    let answer = s
        .read_secret(&SecretAsk {
            entity: not_an_entry.clone(),
            which: SecretRef::Password,
            comment: None,
            folder: None,
        })
        .await;
    assert!(
        matches!(answer, Ok(SecretAnswer::NotOffered)),
        "clause 17 rule 6: read_secret for {not_an_entry}, which is no entry, must answer \
         NotOffered"
    );

    // Rule 8: a write the source does not perform is refused, nothing sent.
    let entity = entries.first().map_or_else(
        || format!("{}:contract-battery-probe", d.id),
        |(i, _)| i.entity.to_string(),
    );
    let probes = [
        Write::CreateEntry {
            source: d.id.clone(),
            folder: None,
            title: "contract battery probe".into(),
            username: None,
            address: None,
            notes: None,
            expires: None,
            password: SecretText::new("contract-battery-probe"),
            otp_key: None,
            comment: None,
        },
        Write::EditEntry {
            entity: entity.clone(),
            title: Some("contract battery probe".into()),
            username: None,
            address: None,
            notes: None,
            expires: None,
            folder: None,
            otp_key: None,
            comment: None,
            listed_in: None,
        },
        Write::SetPassword {
            entity: entity.clone(),
            password: SecretText::new("contract-battery-probe"),
            comment: None,
            listed_in: None,
        },
        Write::RequestAccess {
            entity,
            comment: "contract battery probe".into(),
        },
    ];
    for probe in probes {
        let kind: WriteKind = probe.kind();
        if offers.writes(kind) {
            // Declared: performing it would change a live password manager.
            continue;
        }
        let refused = s.passwords_write(probe).await;
        assert!(
            matches!(
                refused,
                Err(crate::SourceError::Protocol { status: None, .. })
            ),
            "clause 17 rule 8: passwords_write of {kind:?}, which descriptor.passwords.writes \
             does not list, must be refused with SourceError::Protocol and no status, got {:?}",
            refused.map(|_| ())
        );
    }
}

/// The most tickets clause 15 asks about: its reads are safe against a live
/// instance, but a corpus of thousands would be thousands of requests.
const TICKET_FIELDS_ASKED: usize = 10;

/// The id clause 15 names as a source's own field, which no answer lists.
const UNLISTED_FIELD: &str = "contract_battery_probe";

/// Clause 15: [`crate::Source::ticket_fields`] and
/// [`crate::Source::field_options`] over the tickets (kind `ticket`, the
/// ticket-system role's) the adapter's own sync emitted, the first
/// [`TICKET_FIELDS_ASKED`] of them.
///
/// 1. An adapter that does not declare `edit_ticket` answers `None` for
///    each (clause 5 already holds its refusal of the op).
/// 2. One that declares it answers `Some` for each ticket, and `None` for
///    an entity of another kind.
/// 3. Each answer keeps the vocabulary's rules ([`crate::ticket::fault`]).
/// 4. An `edit_ticket` carrying nothing is refused with
///    [`SourceError::Protocol`](crate::SourceError::Protocol) and no status:
///    nothing was sent.
/// 5. An `edit_ticket` naming a source's own field the answer did not list
///    is refused by name. One naming a field the answer lists `readonly` is
///    refused too; it carries the value the answer says the source holds,
///    so an adapter that wrongly sent it sets what is already set.
/// 6. `field_options` answers `Some` for each `search` field, and each
///    `labels` field with a scope, the answers named.
///
/// The edits of 4 and 5 are the only writes this battery makes on a
/// declared op, and each is one a conforming adapter refuses before a
/// request leaves.
async fn check_ticket_fields(
    s: &dyn crate::Source,
    d: &crate::SourceDescriptor,
    items: &[crate::SyncItem],
) {
    let edits = d.write_ops.iter().any(|w| w == "edit_ticket");
    let tickets = items
        .iter()
        .filter(|i| i.kind == "ticket" && !i.deleted)
        .take(TICKET_FIELDS_ASKED);
    for item in tickets {
        let entity = item.entity.to_string();
        let answer = s.ticket_fields(&entity).await;
        let answer = match answer {
            Ok(answer) => answer,
            Err(error) => panic!("ticket_fields of {entity} failed: {error:?}"),
        };
        let Some(answer) = answer else {
            assert!(
                !edits,
                "an adapter that declares \"edit_ticket\" must answer ticket_fields with Some for \
                 every ticket it emits, and answered None for {entity}"
            );
            continue;
        };
        assert!(
            edits,
            "an adapter that does not declare \"edit_ticket\" must answer ticket_fields with \
             None, and answered Some for {entity}: its fields would be offered with no write to \
             send"
        );
        if let Some(fault) = crate::ticket::fault(&answer) {
            panic!("ticket_fields of {entity}: {fault}");
        }
        let empty = s
            .write(crate::WriteOp::EditTicket {
                entity: entity.clone(),
                title: None,
                assignee: None,
                priority: None,
                labels: None,
                fields: std::collections::BTreeMap::new(),
            })
            .await;
        assert!(
            matches!(
                &empty,
                Err(crate::SourceError::Protocol { status: None, .. })
            ),
            "an edit_ticket carrying nothing must be refused with SourceError::Protocol and no \
             status, before a request leaves; got {empty:?}"
        );
        let unlisted = s
            .write(crate::WriteOp::EditTicket {
                entity: entity.clone(),
                title: None,
                assignee: None,
                priority: None,
                labels: None,
                fields: [(
                    UNLISTED_FIELD.to_owned(),
                    serde_json::json!("contract battery probe"),
                )]
                .into(),
            })
            .await;
        match &unlisted {
            Err(crate::SourceError::Protocol { message, .. })
                if message.contains(UNLISTED_FIELD) => {}
            other => panic!(
                "an edit_ticket naming a field ticket_fields did not list ({UNLISTED_FIELD:?}) must \
                 be refused by name with SourceError::Protocol; got {other:?}"
            ),
        }
        for field in answer.fields.iter().filter(|f| f.readonly.is_some()) {
            let op = repeat_of(&entity, field);
            let refused = s.write(op).await;
            assert!(
                matches!(&refused, Err(crate::SourceError::Protocol { .. })),
                "an edit_ticket of {:?}, which ticket_fields of {entity} lists read only, must be \
                 refused with SourceError::Protocol; got {refused:?}",
                field.id
            );
        }
        for field in answer.fields.iter().filter(|f| f.kind.has_options()) {
            let options = s.field_options(&entity, &field.id, "").await;
            assert!(
                matches!(options, Ok(Some(_))),
                "field {:?} of {entity} is of kind {:?} and so has a list: field_options must \
                 answer it with Some, got {options:?}",
                field.id,
                field.kind.word()
            );
        }
    }
    if edits && let Some(other) = items.iter().find(|i| i.kind != "ticket" && !i.deleted) {
        let entity = other.entity.to_string();
        let answer = s.ticket_fields(&entity).await;
        assert!(
            matches!(answer, Ok(None)),
            "ticket_fields of {entity}, of kind {:?} and so not a ticket, must be None; got \
             {answer:?}",
            other.kind
        );
    }
}

/// An `edit_ticket` of `field` setting the value the answer says the source
/// holds: what clause 15 probes a read-only field with, so even a wrong
/// adapter that sent it would change nothing.
fn repeat_of(entity: &str, field: &crate::ticket::TicketField) -> crate::WriteOp {
    use crate::ticket::{ASSIGNEE, LABELS, PRIORITY, TITLE};
    let text = || field.value.as_str().unwrap_or_default().to_owned();
    let mut op = crate::WriteOp::EditTicket {
        entity: entity.to_owned(),
        title: None,
        assignee: None,
        priority: None,
        labels: None,
        fields: std::collections::BTreeMap::new(),
    };
    if let crate::WriteOp::EditTicket {
        title,
        assignee,
        priority,
        labels,
        fields,
        ..
    } = &mut op
    {
        match field.id.as_str() {
            TITLE => *title = Some(text()),
            ASSIGNEE => {
                *assignee = Some(match field.value.as_str() {
                    Some(a) => crate::Assignee::Account(a.to_owned()),
                    None => crate::Assignee::Nobody,
                });
            }
            PRIORITY => *priority = Some(text()),
            LABELS => {
                let first = field
                    .value
                    .as_array()
                    .and_then(|a| a.first())
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_owned);
                // Adding a label already there changes nothing; with none,
                // removing the battery's own name changes nothing either.
                *labels = Some(match first {
                    Some(name) => crate::LabelChange {
                        add: vec![name],
                        remove: vec![],
                    },
                    None => crate::LabelChange {
                        add: vec![],
                        remove: vec![UNLISTED_FIELD.to_owned()],
                    },
                });
            }
            own => {
                fields.insert(own.to_owned(), field.value.clone());
            }
        }
    }
    op
}

/// Clause 13: the read of one item by id ([`crate::Source::refresh`]).
///
/// Asked of **one item per kind** the sync emitted, the first of each, and of
/// the first item it emitted deleted: a refresh is a read, safe against a
/// live instance, but a corpus of thousands would be thousands of requests.
///
/// * A kind answered [`NotOffered`](crate::RefreshAnswer::NotOffered) is a
///   kind this adapter does not refresh, and is skipped, but only for a kind
///   whose [`KindInfo::refreshes`](crate::KindInfo::refreshes) says so: the
///   app reads that flag to draw *Refresh* or *Sync now* on the item's
///   detail, so a kind declared refreshed and answered `NotOffered` labels a
///   press as something it does not do (#2146). A kind declared not
///   refreshed and answered otherwise fails the same way round.
/// * A kind answered otherwise is held to the sync: the same entity, kind and
///   title, and the same value at every path the descriptor declares for the
///   kind (its parent among them). A live item answered *gone* fails, and a
///   deleted one must be *gone*. A live item is also asked
///   [`refresh_with_payload`](crate::Source::refresh_with_payload), handed the
///   payload the sync emitted, as the engine asks once the mirror holds it
///   (#2778), and held to the sync the same way.
/// * `Capability::Refresh` and the answers are two signals for one fact, held
///   to each other as `Capability::Write` is to `write_ops`: an adapter that
///   answers for a kind declares it, and one that declares it answers for at
///   least one kind its sync emitted.
/// * A kind `refresh` does not read may be read with what stands under it
///   ([`crate::Source::refresh_under`], ADR-0047), and counts as refreshed
///   then. Walked from `cursor`, the position a run just left on a source
///   nothing changed since, it emits nothing and leaves the position as it
///   is: the walk's analog of clause 2, without which every press would
///   rewrite rows and move a position nothing moved.
async fn check_refresh(
    s: &dyn crate::Source,
    d: &crate::SourceDescriptor,
    items: &[crate::SyncItem],
    cursor: Option<&str>,
) {
    let mut kinds = std::collections::HashSet::new();
    let mut asked: Vec<&crate::SyncItem> = items
        .iter()
        .filter(|item| !item.deleted && kinds.insert(item.kind.as_str()))
        .collect();
    asked.extend(items.iter().find(|item| item.deleted));
    let declares = d.refreshes();
    let mut answered = false;
    for item in asked {
        let id = item.entity.to_string();
        let answer = s.refresh(&id).await.unwrap_or_else(|error| {
            panic!("refresh of {id}, which the sync emitted, failed: {error}")
        });
        let kind = item.kind.as_str();
        if matches!(answer, crate::RefreshAnswer::NotOffered) {
            let under = s.refresh_under(&id, cursor).await.unwrap_or_else(|error| {
                panic!("refresh_under of {id}, which the sync emitted, failed: {error}")
            });
            if let crate::UnderAnswer::Walked {
                items: walked,
                cursor: moved,
            } = under
            {
                assert!(
                    declares && d.refreshes_kind(kind),
                    "refresh_under walks {id} but the descriptor does not declare kind {kind:?} \
                     refreshed (and Capability::Refresh) -- its detail would draw Sync now for a \
                     press the walk answers"
                );
                if cursor.is_some() && !item.deleted {
                    assert!(
                        walked.is_empty(),
                        "refresh_under of {id} on a source nothing changed since the run emitted \
                         {} items -- a walk from the run's own position must find nothing",
                        walked.len()
                    );
                    assert!(
                        moved.is_none(),
                        "refresh_under of {id} emitted nothing but moved the position -- a walk \
                         that found nothing must leave it as it was"
                    );
                }
                answered = true;
                continue;
            }
            assert!(
                !d.refreshes_kind(kind),
                "the descriptor declares kind {kind:?} refreshed but refresh answered NotOffered \
                 for {id} -- its detail would draw Refresh for a press that runs the source"
            );
            continue;
        }
        assert!(
            declares,
            "refresh answers for {id} but the descriptor does not declare Capability::Refresh -- \
             the app reads that declaration to decide whether to ask"
        );
        assert!(
            d.refreshes_kind(kind),
            "refresh answers for {id} but the descriptor declares kind {kind:?} not refreshed -- \
             its detail would draw Sync now for an item the refresh reads"
        );
        answered = true;
        match answer {
            crate::RefreshAnswer::NotOffered => unreachable!("skipped above"),
            crate::RefreshAnswer::Gone => assert!(
                item.deleted,
                "refresh answered {id} gone, but the sync emitted it live"
            ),
            crate::RefreshAnswer::Item(read) => {
                assert!(
                    !item.deleted && !read.deleted,
                    "refresh of {id}, which the sync emitted deleted, must answer it gone, not \
                     as an item"
                );
                agrees_with_sync(d, item, &read, "refresh");
                // What the engine asks once the mirror holds the item
                // (#2778): handed the payload the sync emitted, the answer is
                // what the sync emitted.
                let with_payload = s
                    .refresh_with_payload(&id, &item.payload)
                    .await
                    .unwrap_or_else(|error| {
                        panic!(
                            "refresh_with_payload of {id}, which the sync emitted, failed: {error}"
                        )
                    });
                let crate::RefreshAnswer::Item(read) = with_payload else {
                    panic!(
                        "refresh_with_payload of {id}, handed the payload the sync emitted, \
                         answered {with_payload:?} where refresh answered the item"
                    );
                };
                assert!(
                    !read.deleted,
                    "refresh_with_payload of {id}, which the sync emitted live, answered it deleted"
                );
                agrees_with_sync(d, item, &read, "refresh_with_payload");
            }
        }
    }
    assert!(
        !declares || answered,
        "the descriptor declares Capability::Refresh but refresh answered NotOffered for every \
         kind the sync emitted"
    );
}

/// Clause 13's hold of a read item to the item the sync emitted: the same
/// entity, kind and title, and the same value at every path the descriptor
/// declares for the kind. `read_by` names the read in the message.
fn agrees_with_sync(
    d: &crate::SourceDescriptor,
    item: &crate::SyncItem,
    read: &crate::SyncItem,
    read_by: &str,
) {
    let id = item.entity.to_string();
    assert_eq!(
        read.entity, item.entity,
        "{read_by} of {id} answered another item"
    );
    assert_eq!(
        read.kind, item.kind,
        "{read_by} of {id} answered another kind"
    );
    assert_eq!(
        read.title, item.title,
        "{read_by} of {id} answered another title than the sync emitted"
    );
    for path in d
        .payload_paths
        .iter()
        .filter(|paths| paths.kind == item.kind)
        .flat_map(declared_paths)
    {
        let at = |payload| knobas_spi_types::payload::at(payload, &path);
        assert_eq!(
            at(&read.payload),
            at(&item.payload),
            "{read_by} of {id} disagrees with the sync at the declared path {:?}",
            path.segments()
        );
    }
}

/// Clause 13 alone, over the items `source`'s own sync emitted (#2100).
///
/// For a live suite whose server moves under the rest of the battery: Uptime
/// Kuma writes a new response time on every heartbeat, so clause 2's idle
/// sync is a coin toss against the real container, and its suite runs the
/// battery against a recording. The refresh is what that recording cannot
/// witness, a monitor paused or deleted on the real server among it, so the
/// suite hands this check the batch one of its runs emitted.
pub async fn refreshes_as_it_syncs(source: &dyn crate::Source, items: &[crate::SyncItem]) {
    check_refresh(source, &source.descriptor(), items, None).await;
}

/// Every payload path a kind's declaration names, read off its serialized
/// form so a path added to [`crate::KindPaths`] is held by clause 13 without
/// a line here: each list of strings in it is a path, but the two lists of
/// status names. A path relative to a parent or list element is compared at
/// the root too, which is harmless: both answers are read the same way.
fn declared_paths(paths: &crate::KindPaths) -> Vec<knobas_spi_types::payload::PayloadPath> {
    fn walk(
        value: &serde_json::Value,
        key: &str,
        out: &mut Vec<knobas_spi_types::payload::PayloadPath>,
    ) {
        match value {
            serde_json::Value::Array(segments)
                if !segments.is_empty() && segments.iter().all(serde_json::Value::is_string) =>
            {
                if key != "blocked_statuses" && key != "done_statuses" {
                    out.push(knobas_spi_types::payload::PayloadPath::of(
                        segments.iter().filter_map(serde_json::Value::as_str),
                    ));
                }
            }
            serde_json::Value::Array(entries) => {
                for entry in entries {
                    walk(entry, key, out);
                }
            }
            serde_json::Value::Object(fields) => {
                for (key, value) in fields {
                    walk(value, key, out);
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    walk(
        &serde_json::to_value(paths).expect("a declaration serializes"),
        "",
        &mut out,
    );
    out
}

/// Clause 11: the source actions an adapter declares are the ones it
/// performs.
///
/// `source_actions` and `write_ops`' [`SOURCE_ACTION`](crate::SOURCE_ACTION)
/// are two signals for one fact, held to each other as `Capability::Write`
/// and `write_ops` are in clause 5. Each id is non-blank and declared once,
/// because a view's action names it and the queue hands it back by it.
///
/// **The undeclared side is probed, the declared side skipped**, for clause
/// 5's reason: the battery runs against a live backend. An adapter that
/// declares `source_action` is asked to perform an id it does not declare and
/// must refuse it with [`SourceError::Protocol`](crate::SourceError); one that
/// does not was already probed by clause 5. The skip is pinned by
/// `accepts_a_declared_source_action_without_performing_it`.
async fn check_source_actions(s: &dyn crate::Source, d: &crate::SourceDescriptor) {
    if let Err(error) = check_source_action_ids(d) {
        panic!("{error}");
    }
    let declares_op = d.write_ops.iter().any(|w| w == crate::SOURCE_ACTION);
    if !declares_op
        || d.source_actions
            .iter()
            .any(|id| id == UNDECLARED_SOURCE_ACTION)
    {
        return;
    }
    let refused = s
        .write(crate::WriteOp::SourceAction {
            entity: format!("{}:contract-battery", d.id),
            id: UNDECLARED_SOURCE_ACTION.into(),
            fields: std::collections::BTreeMap::new(),
        })
        .await;
    assert!(
        matches!(refused, Err(crate::SourceError::Protocol { .. })),
        "{UNDECLARED_SOURCE_ACTION:?}, a source action descriptor.source_actions does not declare \
         must be refused with SourceError::Protocol, got {refused:?}"
    );
}

/// Clause 47: the direct actions declared are source actions, each once, and
/// `direct_action` refuses by name any it does not declare direct.
async fn check_direct_actions(s: &dyn crate::Source, d: &crate::SourceDescriptor) {
    if let Err(error) = crate::direct::check(d) {
        panic!("descriptor.direct_actions: clause 47: {error}");
    }
    if let Err(error) = crate::direct::check_only(d) {
        panic!("descriptor.direct_actions: clause 49: {error}");
    }
    let undeclared = d
        .source_actions
        .iter()
        .map(String::as_str)
        .chain([UNDECLARED_SOURCE_ACTION])
        .filter(|id| !d.direct_actions.iter().any(|decl| decl.id == *id));
    for id in undeclared {
        let refused = s
            .direct_action(crate::direct::DirectAction {
                id: id.to_owned(),
                entity: format!("{}:contract-battery", d.id),
                address: None,
                fields: Vec::new(),
            })
            .await;
        assert!(
            matches!(
                refused,
                Err(crate::SourceError::Protocol { status: None, .. })
            ),
            "clause 47: direct_action of {id:?}, which descriptor.direct_actions does not declare, \
             must be refused by name with nothing sent (SourceError::Protocol with no status), got \
             {refused:?}"
        );
    }
}

/// What an adapter promises for an action in
/// [`compares_read`](crate::SourceDescriptor::compares_read) (#2966), held
/// by writes. `save` is a form's queued *Save* of one such action, made
/// against the values the server holds now. It is sent once for each field it
/// carries, that one field's value as read made up, and each has to come
/// back [`SourceError::Moved`](crate::SourceError::Moved) with `base` the
/// values `save` was read as. One field at a time, so an adapter that checks
/// some fields and not others is caught.
///
/// The value made up is a line of text whatever the field's kind. Compare a
/// value as read as the text it is: an adapter that reads it as a number
/// first, and refuses it as none, fails here.
///
/// [`battery`] never performs a declared write, as it may run against a live
/// server, so this is a call of its own, for a **test instance**: an adapter
/// that breaks the promise stores `save`. Hand it a save that changes every
/// field it carries, since a field already at the value to store is no move.
///
/// # Panics
///
/// When the write queue would still hold `save` on the whole record (the
/// action is not in `compares_read`, or `save` names no value as read for a
/// field it sets), or when the source answers any of them another way.
pub async fn refuses_a_moved_save(source: &dyn crate::Source, save: crate::WriteOp) {
    let d = source.descriptor();
    assert_eq!(
        save.projection(Some(&d)),
        knobas_spi_types::delivery::Projection::Liveness,
        "{save:?} is no save whose values as read the descriptor says it compares ({:?})",
        d.compares_read
    );
    let held = save.values_as_read().unwrap_or_default();
    for field in held.keys() {
        let mut read = held.clone();
        read.insert(field.clone(), "a value the contract check made up".into());
        let mut moved = save.clone();
        if let crate::WriteOp::SourceAction { fields, .. } = &mut moved {
            fields.insert(crate::READ_FIELD.to_owned(), crate::read_field(&read));
        }
        let answered = source.write(moved).await;
        let Err(crate::SourceError::Moved { base, .. }) = answered else {
            panic!(
                "a save whose field {field:?} the source holds as neither the value read nor the \
                 one to store must be refused with SourceError::Moved, as \
                 descriptor.compares_read promises, got {answered:?}"
            );
        };
        let now: std::collections::BTreeMap<String, String> =
            serde_json::from_str(&base).unwrap_or_default();
        assert_eq!(
            now, held,
            "the base of a save refused over {field:?} must hold every changed field's value now"
        );
    }
}

/// The data half of the role check (#1199, ADR-0028), held to a corpus that
/// should hold every kind its roles need: a full sync of `source`, and every
/// built-in role its descriptor claims **filled** on what it emitted, by
/// [`DataCheck`](crate::role::data::DataCheck), the check a source's first
/// sync runs in the engine.
///
/// Stricter than [`battery`] on purpose. The battery runs against any
/// instance and judges only the kinds a corpus populates; this one is for a
/// seeded corpus (the testenv products, an adapter's offline fixture), where
/// a role whose kinds came back empty is a role nothing showed it fills. The
/// live suites call it, which is what witnesses that the built-ins fill
/// every role they claim on real records.
///
/// # Panics
///
/// When the sync fails, a required path misses, or a required kind has no
/// record.
pub async fn fills_its_roles(source: &dyn crate::Source) {
    let d = source.descriptor();
    let mut sink = VecSink(Vec::new());
    if let Err(error) = source.sync(None, &mut sink).await {
        panic!("the full sync the role check reads failed: {error}");
    }
    let mut data = crate::role::data::DataCheck::new(&d);
    for item in &sink.0 {
        data.observe(&item.kind, &item.payload);
    }
    for verdict in data.finish() {
        if let Some(miss) = verdict.miss {
            panic!(
                "role {:?} is not filled: no {:?} record resolves {} at {}",
                miss.role, miss.kind, miss.field, miss.path
            );
        }
        assert!(
            verdict.complete,
            "role {:?} is not shown filled: the corpus holds no record of some kind it needs \
             (seen: {:?})",
            verdict.role, verdict.seen
        );
    }
}

/// Clause 9: the source view of every entity the adapter emitted is an answer,
/// never a failure.
///
/// **Every emitted entity, not a probe**, and that is the difference from
/// clauses 5 and 8: a view is a read of something that exists, so the battery
/// asks about things that do -- the items the full sync just handed over. A
/// view that fails for one of them is a detail that opens on *Showing the
/// mirror* for an entity the adapter itself named, which is the line ADR-0020
/// keeps for a source that could not be reached. `None` passes: it is an
/// adapter drawing nothing for that kind (rule 2).
///
/// Run against a live backend this makes real reads -- one per entity, which
/// is what a reader opening each detail would make -- and no write.
///
/// A drawn view is held to the two things the shell depends on: its section
/// ids are unique (a deferred read names one), and each **deferred** section
/// answers its own read with exactly that section, not deferred -- the read a
/// tab makes when it is first opened. It is held to clauses 35 to 39 and 44 too: no
/// action on it is bulk-able outside a table's row (`SourceView::check_bulk`);
/// its steps and timelines keep their shape and set no key, since a detail
/// names no view state (`check_steps`, `check_timelines`,
/// `check_values_by_step`); its problem blocks
/// are headed (`check_problems`); and an action naming its items is no row
/// action (`SourceView::check_named_items`). It is held to clause 49 as
/// well: no button on it offers a direct-only action, and no form on it is
/// saved by one, since a detail sends nothing directly (#2882). A deferred
/// section's own read is held to them as well.
async fn check_views(
    s: &dyn crate::Source,
    items: &[crate::SyncItem],
    direct: &[crate::direct::DirectDecl],
) {
    for item in items {
        let id = item.entity.to_string();
        let view = match s.view(&id, None).await {
            Ok(view) => view,
            Err(error) => panic!(
                "the source view of {id} (kind {:?}), an entity this adapter emitted, must be \
                 answered with a view or with None, got {error:?}",
                item.kind
            ),
        };
        let Some(view) = view else { continue };
        hold_a_detail(&view, &id, direct);
        let mut seen = std::collections::HashSet::new();
        for section in &view.sections {
            assert!(
                !section.id.trim().is_empty() && seen.insert(section.id.as_str()),
                "the source view of {id} has a blank or repeated section id {:?} -- a deferred \
                 read names its section by id, so ids must be unique",
                section.id
            );
        }
        for section in view.sections.iter().filter(|s| s.deferred) {
            let read = s.view(&id, Some(&section.id)).await;
            let answered = match &read {
                Ok(Some(one)) => {
                    one.sections.len() == 1
                        && one.sections[0].id == section.id
                        && !one.sections[0].deferred
                }
                _ => false,
            };
            assert!(
                answered,
                "the deferred section {:?} of {id}'s source view must answer its own read with \
                 exactly that section, not deferred, got {read:?}",
                section.id
            );
            // The shell draws a deferred section's blocks as it draws the
            // first answer's, so they are held to the same clauses (#2814).
            if let Ok(Some(one)) = &read {
                hold_a_detail(one, &format!("{id} (section {:?})", section.id), direct);
            }
        }
    }
}

/// Clauses 35 to 39, 44, 48 to 53 and 57 on one answer of an item's detail
/// (`check_views`), the first or a deferred section's: `id` names it in the
/// panic, and `direct` is the descriptor's direct actions.
fn hold_a_detail(view: &crate::view::SourceView, id: &str, direct: &[crate::direct::DirectDecl]) {
    if let Err(error) = view.check_bulk() {
        panic!("the source view of {id}: clause 35: {error}");
    }
    // A detail names no view state: the shell draws its steps and chips
    // as no link, so one that sets a key leads nowhere.
    if let Err(error) = view.check_steps(&[]) {
        panic!("the source view of {id}, which names no view state: clause 36: {error}");
    }
    if let Err(error) = view.check_problems() {
        panic!("the source view of {id}: clause 37: {error}");
    }
    if let Err(error) = view.check_problem_links(&[]) {
        panic!("the source view of {id}, which names no view state: clause 37: {error}");
    }
    if let Err(error) = view.check_timelines(&[]) {
        panic!("the source view of {id}, which names no view state: clause 38: {error}");
    }
    if let Err(error) = view.check_values_by_step(&[]) {
        panic!("the source view of {id}, which names no view state: clause 44: {error}");
    }
    if let Err(error) = view.check_named_items() {
        panic!("the source view of {id}: clause 39: {error}");
    }
    if let Err(error) = view.check_table_cells(&[]) {
        panic!("the source view of {id}, which names no view state: clause 48: {error}");
    }
    if let Err(error) = view.check_direct_only(direct, &[]) {
        panic!("the source view of {id}, which names no view state: clause 49: {error}");
    }
    if let Err(error) = view.check_loose_fields(direct) {
        panic!("the source view of {id}: clause 50: {error}");
    }
    if let Err(error) = view.check_call_trees(&[]) {
        panic!("the source view of {id}, which names no view state: clause 51: {error}");
    }
    if let Err(error) = view.check_page_parts(&[]) {
        panic!("the source view of {id}, which names no view state: clause 52: {error}");
    }
    if let Err(error) = view.check_form_proposals(&[]) {
        panic!("the source view of {id}, which names no view state: clause 53: {error}");
    }
    if let Err(error) = view.check_zone() {
        panic!("the source view of {id}: clause 57: {error}");
    }
    // A detail sends nothing directly (`TfForm` on a detail has no `direct`),
    // so a form there saved by a direct-only action could only be queued,
    // which the write queue refuses (#2882).
    for block in view.every_block() {
        if let crate::view::Block::Form { title, save, .. } = block {
            assert!(
                !direct.iter().any(|decl| decl.only && decl.id == save.id),
                "the source view of {id}: clause 49: form {:?} is saved by source action {:?}, which \
                 the descriptor declares direct only: a detail sends nothing directly, so draw the form on \
                 a page",
                title.as_deref().unwrap_or_default(),
                save.id
            );
        }
    }
}

/// Clause 8: an adapter without a workflow refuses the reachable-transition
/// read, and says which adapter that is.
///
/// **`write_ops` is the question this asks**, and it is the only honest one the
/// battery has: a workflow is not something the SPI can see, but an adapter
/// that cannot move a ticket at all is one that does not declare the
/// `"transition"` write op -- and an adapter that *does* declare it has a
/// workflow to read by definition, since `WriteOp::Transition` is resolved
/// against exactly that list at write time. So the two are one fact, and
/// letting them disagree would be a source offering *Move to …* over a read
/// that refuses, or a select that offers nothing on a source whose action bar
/// moves tickets.
///
/// **The declared side is skipped, not asserted**, for clause 5's reason: an
/// adapter runs this battery against its real backend, and the probe target
/// exists on no instance, so the only thing a call could witness is a 404
/// dressed as a refusal. Covering the answering side is the adapter's own job
/// -- `knobas-source-jira`'s mockd suite and the Atlassian live suite are
/// where it is done. The skip is control flow rather than an assertion, so the
/// mutation sweep cannot see it; `accepts_an_adapter_that_answers_the_read`
/// pins it with an adapter whose read panics if reached.
///
/// **A read-only ticket system refuses too** (#1225). The ticket-system
/// minimum requires the `reachable_transitions` read and leaves the
/// `transition` write optional (ADR-0029), so a ticket system without the
/// write claims the read and answers it with this refusal: a source that
/// cannot move a ticket has no moves to offer, and the shell draws *Move to
/// …* absent under ADR-0020's rule. The claim is the read's place in the
/// role's interface; the refusal is the answer a source without the write
/// gives. `accepts_a_read_only_ticket_system_that_refuses_its_transitions_read`
/// and `rejects_a_read_only_ticket_system_that_answers_its_transitions_read`
/// pin the agreement.
///
/// The refusal must name the adapter because a message that did not would
/// leave a reader with "protocol error" and no way to tell which of a
/// four-source room said it -- the same argument clause 5's "it must say which
/// op it refused" makes.
async fn check_reachable_transitions(s: &dyn crate::Source, d: &crate::SourceDescriptor) {
    if d.write_ops.iter().any(|w| w == "transition") {
        return;
    }
    let probe = format!("{}:contract-battery", d.id);
    let refused = s.reachable_transitions(&probe).await;
    let Err(crate::SourceError::Protocol { message, .. }) = &refused else {
        panic!(
            "an adapter that does not declare the \"transition\" write op has no workflow to \
             read, so reachable_transitions must be refused with SourceError::Protocol (a ticket \
             system that does not declare it claims the read and refuses it: #1225), got \
             {refused:?}"
        );
    };
    assert!(
        message
            .to_lowercase()
            .contains(&d.adapter_kind.to_lowercase()),
        "the refusal must name the adapter that has no workflow -- descriptor.adapter_kind is \
         {:?} and the message was {message:?}",
        d.adapter_kind
    );
}

/// Clause 6: an adapter's declared payload paths against its own corpus.
///
/// Four things, and each of them is a way a declaration could be a lie the
/// readers would carry in silence -- a path-driven read that misses looks
/// exactly like a source that says nothing, so nothing downstream can tell the
/// two apart. This is where they are told apart, once, against the items the
/// adapter itself just emitted.
///
/// 1. **Every declared kind is a kind this adapter emits**, and no kind is
///    declared twice. Checked against `entity_kinds` rather than against the
///    corpus: a kind can be legitimately empty in one instance's data, but a
///    kind the descriptor does not name at all is a declaration nothing will
///    ever read.
/// 2. **No declared path leads to a value of the wrong type.** A status
///    declared one segment short reaches the `{"name": …}` object, and `->>`
///    would stringify that into a column headed `{"name":"In Progress"}` --
///    a guess dressed as an observation.
/// 3. **Where nothing of a kind resolved a declared field, no record of that
///    kind may show the path naming a key it does not have.** This is the
///    misspelling check, and it is asked of the corpus rather than of a record
///    on purpose. One record cannot answer it: a key absent from one issue is
///    also what a field the source omits when empty looks like, and an
///    unassigned issue must not fail a declaration -- the property that makes
///    this clause safe to run against a live instance. A corpus can: one item
///    carrying the value settles the question for the whole kind, and where
///    *no* item does, a record whose object simply lacks the key is the
///    adapter having named a key its own records do not have. See
///    [`names_a_missing_key`](knobas_spi_types::payload::names_a_missing_key).
/// 4. **A field a kind does not declare resolves to nothing.** Narrow and
///    worth having: it says nothing about the *declaration*, but it is what a
///    resolver that grew a knobas-side fallback for an undeclared field dies
///    on, and such a resolver would pass every other clause here while quietly
///    putting a value on screen that no source said.
///
/// **The parent declaration (#595, ADR-0018) is held to the same four**, with
/// two things only it can get wrong. Its `kind` must be one of `entity_kinds`
/// (an `under:` suggestion says what a parent is from that word alone, since
/// the parent need not be mirrored), and its `at` must not be the empty path,
/// which is the record itself. Clause 2's type check reads "an object or an
/// array of objects" for `at` and "a string" for each name inside a parent
/// object; clause 3 weighs `at` and the names in separate slots, so a parent
/// that is found cannot excuse a misspelled name inside it. A kind declaring no
/// parent must resolve none, which is clause 4. Ratified by the deputy's ruling
/// of 2026-10-11 on #594 and recorded in §10.8's #595 entry.
///
/// **A parent kind's own records answer to the names declared for it.**
/// `under:` returns a mirrored parent by reading the children's declared
/// `names` off the parent's own record root
/// ([`resolve_names_as_parent`](knobas_spi_types::payload::resolve_names_as_parent)),
/// which works only if a source names a parent in the parent's own shape. So
/// on every record of a declared parent `kind`, each of those names is held to
/// clause 2 (it leads to a string or to nothing) and clause 3 (where none
/// resolved, no record names a key it does not have), in an evidence slot per
/// parent kind of its own, so the children's parent objects resolving a name
/// cannot excuse the parent's own records lacking it. Both tolerances below
/// hold here too: a parent kind the corpus never populates (a Jira epic
/// outside the JQL) is asked nothing, and the names share their slot as a
/// candidate list does. Ratified by the deputy's ruling of 2026-10-11 on #595.
///
/// **The thread (#2682) and the parent's key (#2684) are held to the same
/// four.** A thread's `at` leads to an array of objects or to nothing, and
/// each entry's text, author, name, time and mentions array are weighed in
/// slots of their own; a parent's key is a text inside the direct parent,
/// in a slot apart from its names. A kind declaring no thread reads none.
///
/// **The state declaration (#666) is held to the same four, and to one
/// more.** Clause 2 reads "a string or a boolean" for each candidate's `at`,
/// clause 3 weighs the candidates in one slot, and clause 4 is a kind that
/// declares no state drawing no chip. The one more: a kind that declares a
/// state, and that the corpus populates, must draw a chip on at least one of
/// its items. A value map that names nothing the source writes (`FAILED` for
/// a TeamCity that says `FAILURE`) resolves its path on every record and
/// still shows no chip on any row, which clause 3 cannot see. Recorded in
/// §10.8's #666 entry.
///
/// # What this cannot see, and why neither is fixable here
///
/// A corpus-shaped question is answered by the corpus, so two declarations
/// pass without being asked anything. Both are recorded rather than left for
/// the next reader to discover as a hole, and both are pinned by a test that
/// goes red on a tightening (#301):
/// `accepts_a_wrong_declaration_for_a_kind_the_corpus_never_populates` and
/// `accepts_a_later_candidate_an_earlier_one_resolves_for`.
///
/// * **A kind the corpus never populates.** The evidence below is gathered
///   inside the walk over `items`, so a kind with no items contributes no
///   evidence and clauses 2, 3 and 4 say nothing about it: a wholly wrong
///   declaration for it is silent here. The alternative -- demanding that
///   every declared kind be populated -- would fail a battery run against any
///   instance that happens to have no build configurations, which is the same
///   move clause 3 refuses for an unassigned issue. Clause 1 is what still
///   holds for such a kind: it must at least be one the adapter emits.
/// * **A candidate an earlier candidate resolves for.** The scalars share one
///   evidence slot across a field's candidate list, so `fields.assignee.keyy`
///   after a working `fields.assignee.name` passes. That is the price of a
///   candidate list being a list: two candidates are *one adapter's*
///   alternative spellings, and an instance uses one of them -- per-candidate
///   evidence would fail the second spelling on every instance that does not
///   use it, which is the case the list exists for. So a candidate list is
///   certified as a whole, and the first candidate is the one this clause
///   really pins. `reviewers` is not an exception to that: the array path gets
///   its own slot only so a resolving *array* cannot excuse a wrong key
///   *inside* its elements, which is a different question from one candidate
///   excusing another.
fn check_payload_paths(d: &crate::SourceDescriptor, items: &[crate::SyncItem]) {
    use knobas_spi_types::payload::{
        KindPaths, PayloadPath, at, field, names_a_missing_key, resolve_flag, resolve_list,
        resolve_parents, resolve_state, resolve_string, resolve_trigger,
    };

    let kinds: std::collections::HashSet<&str> =
        d.entity_kinds.iter().map(|k| k.id.as_str()).collect();
    let mut declared_for: std::collections::HashSet<&str> = std::collections::HashSet::new();
    for paths in &d.payload_paths {
        assert!(
            kinds.contains(paths.kind.as_str()),
            "descriptor.payload_paths declares paths for kind {:?}, which is not one of \
             descriptor.entity_kinds {:?} -- nothing will ever read a declaration for a kind \
             this adapter does not emit",
            paths.kind,
            kinds
        );
        // A parent's kind is what an `under:` suggestion says it is, and it is
        // declared rather than looked up because the parent need not be
        // mirrored (ADR-0018) -- so it has to be a kind this adapter emits, or
        // the suggestion names something nothing here can ever open.
        for parent in &paths.parent {
            assert!(
                kinds.contains(parent.kind.as_str()),
                "descriptor.payload_paths declares a parent of kind {:?} for kind {:?}, which is not \
                 one of descriptor.entity_kinds {:?} -- a parent is an entity of this adapter's \
                 own, and `under:` would name a kind nothing here emits",
                parent.kind,
                paths.kind,
                kinds
            );
            assert!(
                !parent.at.segments().is_empty(),
                "descriptor.payload_paths declares a parent for kind {:?} at the empty path, which \
                 is the record itself -- an item is never its own parent",
                paths.kind
            );
        }
        // The Builds frame (ADR-0022, #848): a run is drawn under the
        // pipeline whose declared `pipeline` equals its own, so both kinds
        // must say where that identity is, and a pipeline must say what it is
        // called -- or the frame lists rows it cannot name or join. A saved
        // view (#1207) is no part of it.
        if let Some(frame) = paths
            .frame
            .filter(|f| *f != knobas_spi_types::payload::Frame::SavedView)
        {
            assert!(
                !paths.pipeline.is_empty(),
                "descriptor.payload_paths declares kind {:?} a {frame:?} of the Builds frame but \
                 no `pipeline` path -- a run is joined to its pipeline on that identity, so \
                 without it this kind is a frame row nothing can place",
                paths.kind
            );
            if frame == knobas_spi_types::payload::Frame::Pipeline {
                assert!(
                    !paths.name.is_empty(),
                    "descriptor.payload_paths declares kind {:?} a pipeline but no `name` path -- \
                     the Builds list names every pipeline it draws",
                    paths.kind
                );
            }
        }
        // A ticket system's saved view (#2050): the projection reads a view's
        // query at the declared `source_query` and at no key of its own, so a
        // kind on the frame that declares none is a view that says nothing
        // about which tickets it holds. Claimed or not: the projection keys
        // on the frame, not on the ticket-system claim clause 10 checks.
        if paths.frame == Some(knobas_spi_types::payload::Frame::SavedView) {
            assert!(
                !paths.source_query.is_empty(),
                "descriptor.payload_paths declares kind {:?} a saved view but no `source_query` \
                 path -- the Tickets screen says the view's query decides which tickets it \
                 holds, and reads it there and nowhere else",
                paths.kind
            );
        }
        assert!(
            declared_for.insert(paths.kind.as_str()),
            "descriptor.payload_paths declares kind {:?} twice; readers take the first entry, \
             so the second is a declaration that silently does nothing",
            paths.kind
        );
    }

    /// What a declared field must lead to.
    #[derive(Clone, Copy)]
    enum Wanted {
        /// A status, a priority, an assignee, a project key or name.
        Text,
        /// A merged flag.
        Flag,
        /// The array a list path opens.
        List,
        /// A whole number: an estimate in seconds (#816), a comment count
        /// (#894), a page's place among its siblings (#953), a run's test
        /// counts (#1448).
        Integer,
        /// Any JSON number: a monitor's response time in milliseconds
        /// (#1224), which Uptime Kuma reports with a fraction.
        Number,
        /// An ISO 8601 instant, basic or extended: when a run started or
        /// finished (#848), as `parse_instant` reads one.
        Instant,
        /// A JSON object: a saved view's sprint (#2050).
        Object,
        /// A string or a JSON number: a saved view's id (#2709, Jira boards
        /// emit a number and filters a string).
        TextOrNumber,
    }

    impl Wanted {
        fn matches(self, value: &serde_json::Value) -> bool {
            match self {
                Wanted::Text => value.is_string(),
                Wanted::Flag => value.is_boolean(),
                Wanted::List => value.is_array(),
                // At most 18 digits, as `declared_integer!` reads one: a
                // value the reader would miss is not one the battery passes.
                Wanted::Integer => value
                    .as_i64()
                    .is_some_and(|n| n.unsigned_abs() < 1_000_000_000_000_000_000),
                Wanted::Number => value.is_number(),
                Wanted::Object => value.is_object(),
                Wanted::Instant => value
                    .as_str()
                    .is_some_and(|t| knobas_spi_types::payload::parse_instant(t).is_some()),
                Wanted::TextOrNumber => value.is_string() || value.is_number(),
            }
        }

        fn word(self) -> &'static str {
            match self {
                Wanted::Text => "string",
                Wanted::Flag => "boolean",
                Wanted::List => "array",
                Wanted::Integer => "whole number",
                Wanted::Number => "number",
                Wanted::Instant => "ISO 8601 instant",
                Wanted::Object => "object",
                Wanted::TextOrNumber => "string or number",
            }
        }
    }

    /// What one (kind, field) pair's paths showed across the whole corpus.
    #[derive(Default)]
    struct Evidence {
        /// Some item of this kind resolved the field.
        resolved: bool,
        /// Some item of this kind has an object where the path's next key
        /// would sit, and does not have that key.
        names_a_missing_key: bool,
    }

    // A parent kind -> every `names` path any kind of this adapter declares
    // for it, deduplicated: the names a record of that kind answers to as
    // someone's parent, which is what `resolve_names_as_parent` reads off it.
    let mut names_as_parent: std::collections::BTreeMap<&str, Vec<&PayloadPath>> =
        std::collections::BTreeMap::new();
    for parent in d.payload_paths.iter().flat_map(|p| &p.parent) {
        let names = names_as_parent.entry(parent.kind.as_str()).or_default();
        for name in &parent.names {
            if !names.contains(&name) {
                names.push(name);
            }
        }
    }

    // Kinds declaring a state -> whether some item of that kind drew a chip
    // (#666). Only kinds the corpus populates are judged, as clause 3 judges.
    let mut chips: std::collections::BTreeMap<&str, bool> = std::collections::BTreeMap::new();

    let nothing = KindPaths::default();
    // (kind, field) -> what the corpus showed. Ordered, so a failure names the
    // same field on every run.
    let mut evidence: std::collections::BTreeMap<(&str, &str), Evidence> =
        std::collections::BTreeMap::new();

    for item in items {
        let paths = d
            .payload_paths
            .iter()
            .find(|p| p.kind == item.kind)
            .unwrap_or(&nothing);
        let scalars: [(&str, &Vec<PayloadPath>, Wanted); 47] = [
            (field::STATUS_NAME, &paths.status_name, Wanted::Text),
            (field::PRIORITY, &paths.priority, Wanted::Text),
            (field::ASSIGNEE, &paths.assignee, Wanted::Text),
            (field::PROJECT_KEY, &paths.project_key, Wanted::Text),
            (field::PROJECT_NAME, &paths.project_name, Wanted::Text),
            (field::MERGED, &paths.merged, Wanted::Flag),
            (field::HEAD, &paths.head, Wanted::Text),
            (field::COMMIT, &paths.commit, Wanted::Text),
            (field::HEAD_REPO, &paths.head_repo, Wanted::Text),
            (field::DEFAULT_BRANCH, &paths.default_branch, Wanted::Text),
            (field::ISSUE_TYPE, &paths.issue_type, Wanted::Text),
            (field::ESTIMATE, &paths.estimate, Wanted::Integer),
            (field::COMMENT_COUNT, &paths.comment_count, Wanted::Integer),
            (field::REPORTER, &paths.reporter, Wanted::Text),
            (field::CREATED, &paths.created, Wanted::Instant),
            (field::TIME_SPENT, &paths.time_spent, Wanted::Integer),
            (field::DESCRIPTION, &paths.description, Wanted::Text),
            (field::POSITION, &paths.position, Wanted::Integer),
            (field::NAME, &paths.name, Wanted::Text),
            (field::GROUP, &paths.group, Wanted::Text),
            (field::PIPELINE, &paths.pipeline, Wanted::Text),
            (field::NUMBER, &paths.number, Wanted::Text),
            (field::BRANCH, &paths.branch, Wanted::Text),
            (field::STARTED, &paths.started, Wanted::Instant),
            (field::FINISHED, &paths.finished, Wanted::Instant),
            (field::STARTED_BY, &paths.started_by, Wanted::Text),
            (field::AGENT, &paths.agent, Wanted::Text),
            (field::CURRENT_STEP, &paths.current_step, Wanted::Text),
            (field::TESTS_FAILED, &paths.tests_failed, Wanted::Integer),
            (field::TESTS_PASSED, &paths.tests_passed, Wanted::Integer),
            (field::TESTS_IGNORED, &paths.tests_ignored, Wanted::Integer),
            (field::LANGUAGE, &paths.language, Wanted::Text),
            (field::OWNER, &paths.owner, Wanted::Text),
            (field::MONITOR_TYPE, &paths.monitor_type, Wanted::Text),
            (field::RESPONSE_TIME, &paths.response_time, Wanted::Number),
            (field::BASE, &paths.base, Wanted::Text),
            (field::SOURCE_QUERY, &paths.source_query, Wanted::Text),
            (field::BOARD_TYPE, &paths.board_type, Wanted::Text),
            (field::SUB_QUERY, &paths.sub_query, Wanted::Text),
            (field::SPRINT, &paths.sprint, Wanted::Object),
            (field::EDITOR_NAME, &paths.editor_name, Wanted::Text),
            (field::ADDRESS, &paths.address, Wanted::Text),
            (field::STATUS_TEXT, &paths.status_text, Wanted::Text),
            (field::VIEW_KIND, &paths.view_kind, Wanted::Text),
            (field::VIEW_ID, &paths.view_id, Wanted::TextOrNumber),
            (field::VIEW_QUERY, &paths.view_query, Wanted::Text),
            (field::VIEW_COLUMNS, &paths.view_columns, Wanted::List),
        ];
        // The list fields: who a review is asked of, the commits a build ran
        // on (#710), a ticket's labels and its sprints' states (#811), a
        // pipeline's chain of groups (#849), a repository's teams (#966), the
        // runs a run waits on (#2594), the accounts a record mentions outside
        // its thread (#2683), a saved view's ticket keys (#2709). One rule for
        // all nine.
        let lists: [(&str, &Vec<knobas_spi_types::payload::ListPath>); 9] = [
            (field::REVIEWERS, &paths.reviewers),
            (field::REVISION, &paths.revision),
            (field::LABELS, &paths.labels),
            (field::SPRINT_STATE, &paths.sprint_state),
            (field::GROUP_PATH, &paths.group_path),
            (field::TEAMS, &paths.teams),
            (field::WAITS_ON, &paths.waits_on),
            (field::MENTIONS, &paths.mentions),
            (field::VIEW_KEYS, &paths.view_keys),
        ];

        // Clause 2 for one path on one item, and the evidence clause 3 wants
        // from it.
        let weigh = |seen: &mut Evidence,
                     name: &str,
                     payload: &serde_json::Value,
                     path: &PayloadPath,
                     wanted: Wanted,
                     within: &str| {
            if let Some(value) = at(payload, path) {
                assert!(
                    wanted.matches(value),
                    "descriptor.payload_paths declares {name} of kind {:?} at {:?}, which leads \
                     to {} {within} this adapter's own item {} -- a declared path must lead to a \
                     {} or to nothing at all, or every reader of it gets a value no source meant. \
                     Payload: {}",
                    item.kind,
                    path.segments(),
                    match value {
                        serde_json::Value::Object(_) => "an object",
                        serde_json::Value::Array(_) => "an array",
                        serde_json::Value::Number(_) => "a number",
                        serde_json::Value::Bool(_) => "a boolean",
                        _ => "a string",
                    },
                    item.entity,
                    wanted.word(),
                    item.payload
                );
                seen.resolved = true;
            }
            seen.names_a_missing_key |= names_a_missing_key(payload, path);
        };

        // A run its declared trigger says a change or a schedule started
        // names nobody (#961): TeamCity omits `triggered.user` on every VCS
        // build, so its `started_by` there is the source saying nothing, not
        // a key the declaration invented. Type-checked still, never evidence.
        let nobody_started = matches!(
            resolve_trigger(&item.payload, &paths.trigger),
            Some(
                knobas_spi_types::payload::Trigger::Change
                    | knobas_spi_types::payload::Trigger::Schedule
            )
        );
        // Only a run in flight is doing something now (#1004): its declared
        // `started` reads and its `finished` does not. TeamCity serves
        // `running-info` on a running build alone, so a finished or a queued
        // one is the source saying nothing about `current_step`, and a corpus
        // with no build running at all has no evidence either way.
        let in_flight = resolve_string(&item.payload, &paths.started).is_some()
            && resolve_string(&item.payload, &paths.finished).is_none();
        // A run that ran no tests has no test summary (#1448): TeamCity
        // serves no `testOccurrences` on such a build, so an absent count is
        // the source saying nothing, unless one of the run's other counts
        // reads. Then the summary is there, and a count missing from it is a
        // misspelled path.
        let tests = [
            field::TESTS_FAILED,
            field::TESTS_PASSED,
            field::TESTS_IGNORED,
        ];
        let ran_tests = [
            &paths.tests_failed,
            &paths.tests_passed,
            &paths.tests_ignored,
        ]
        .into_iter()
        .flatten()
        .any(|path| at(&item.payload, path).is_some());
        for (name, candidates, wanted) in scalars {
            let seen = evidence.entry((&item.kind, name)).or_default();
            let judged = seen.names_a_missing_key;
            for path in candidates {
                weigh(seen, name, &item.payload, path, wanted, "on");
            }
            if (name == field::STARTED_BY && nobody_started)
                || (name == field::CURRENT_STEP && !in_flight)
                || (tests.contains(&name) && !ran_tests)
            {
                seen.names_a_missing_key = judged;
            }
        }
        for (name, candidates) in lists {
            for candidate in candidates {
                let seen = evidence.entry((&item.kind, name)).or_default();
                // The array itself is weighed against its own evidence slot, so a
                // list whose array is there and whose entry key is wrong is not
                // excused by the array having resolved.
                let mut array = Evidence::default();
                weigh(
                    &mut array,
                    name,
                    &item.payload,
                    &candidate.at,
                    Wanted::List,
                    "on",
                );
                seen.names_a_missing_key |= array.names_a_missing_key;
                for element in at(&item.payload, &candidate.at)
                    .and_then(serde_json::Value::as_array)
                    .map_or(&[][..], Vec::as_slice)
                {
                    weigh(
                        seen,
                        name,
                        element,
                        &candidate.entry,
                        Wanted::Text,
                        "in an element of",
                    );
                }
            }
        }

        // The parent declaration (#595): clause 2's type check on where the
        // parent is -- one object, or an array of objects -- and on each name
        // inside one, and clause 3's evidence for both. `at` and the names get
        // a slot each, for `reviewers`' reason: a resolving `at` must not
        // excuse a misspelled name inside the parent it found.
        for candidate in &paths.parent {
            let seen = evidence.entry((&item.kind, field::PARENT)).or_default();
            let found = at(&item.payload, &candidate.at);
            if let Some(value) = found {
                let shape = match value {
                    serde_json::Value::Object(_) => None,
                    serde_json::Value::Array(chain)
                        if chain.iter().all(serde_json::Value::is_object) =>
                    {
                        None
                    }
                    serde_json::Value::Array(_) => Some("an array that is not all objects"),
                    serde_json::Value::String(_) => Some("a string"),
                    serde_json::Value::Number(_) => Some("a number"),
                    _ => Some("a boolean"),
                };
                if let Some(shape) = shape {
                    panic!(
                        "descriptor.payload_paths declares parent of kind {:?} at {:?}, which leads \
                         to {shape} on this adapter's own item {} -- a parent must be an object or \
                         an array of objects, or nothing at all, or every `under:` read misses on \
                         it while looking like an item with no parent. Payload: {}",
                        item.kind,
                        candidate.at.segments(),
                        item.entity,
                        item.payload
                    );
                }
                seen.resolved = true;
            }
            seen.names_a_missing_key |= names_a_missing_key(&item.payload, &candidate.at);

            let objects: Vec<&serde_json::Value> = match found {
                Some(serde_json::Value::Array(chain)) => chain.iter().collect(),
                Some(object) => vec![object],
                None => Vec::new(),
            };
            let names = evidence.entry((&item.kind, "parent names")).or_default();
            for object in &objects {
                for name in &candidate.names {
                    weigh(
                        names,
                        "parent names",
                        object,
                        name,
                        Wanted::Text,
                        "in a parent object of",
                    );
                }
            }
            // The parent's key (#2684), what contexts and the reach walk join
            // on: a text inside the direct parent, the last of a chain,
            // weighed in a slot of its own so a resolving name excuses no
            // misnamed key.
            let keys = evidence.entry((&item.kind, "parent keys")).or_default();
            if let Some(direct) = objects.last() {
                for key in &candidate.key {
                    weigh(
                        keys,
                        "parent keys",
                        direct,
                        key,
                        Wanted::Text,
                        "in a parent object of",
                    );
                }
            }
        }
        // The thread (#2682): `at` leads to an array of objects or to
        // nothing, and each entry's text, author, name and time, and the
        // array its mentions are in (#2683), are weighed in slots of their
        // own, so a resolving `at` excuses none of them. A ticket nobody
        // commented on carries an empty array, evidence for `at` alone.
        for candidate in &paths.comments {
            let seen = evidence.entry((&item.kind, field::COMMENTS)).or_default();
            let found = at(&item.payload, &candidate.at);
            if let Some(value) = found {
                assert!(
                    value
                        .as_array()
                        .is_some_and(|entries| entries.iter().all(serde_json::Value::is_object)),
                    "descriptor.payload_paths declares comments of kind {:?} at {:?}, which does \
                     not lead to an array of objects on this adapter's own item {} -- a thread \
                     must be one, or nothing at all. Payload: {}",
                    item.kind,
                    candidate.at.segments(),
                    item.entity,
                    item.payload
                );
                seen.resolved = true;
            }
            seen.names_a_missing_key |= names_a_missing_key(&item.payload, &candidate.at);
            let entries = found
                .and_then(serde_json::Value::as_array)
                .map_or(&[][..], Vec::as_slice);
            let mentions: Vec<PayloadPath> =
                candidate.mentions.iter().map(|l| l.at.clone()).collect();
            for (slot, paths_in, wanted) in [
                ("comment bodies", &candidate.body, Wanted::Text),
                ("comment authors", &candidate.author, Wanted::Text),
                ("comment author names", &candidate.author_name, Wanted::Text),
                ("comment times", &candidate.created, Wanted::Instant),
                ("comment mentions", &mentions, Wanted::List),
            ] {
                let seen = evidence.entry((&item.kind, slot)).or_default();
                for entry in entries {
                    for path in paths_in {
                        weigh(seen, slot, entry, path, wanted, "in a comment of");
                    }
                }
            }
        }
        // The recorded links (#2685): `at` leads to an array of objects or
        // to nothing, and inside each entry the other end (`outward` and
        // `inward` in one slot, since an entry carries one of the two), the
        // relation and the label are weighed in slots of their own, so a
        // resolving `at` excuses none of them. A ticket with no links
        // carries an empty array, evidence for `at` alone.
        for candidate in &paths.links {
            let seen = evidence.entry((&item.kind, field::LINKS)).or_default();
            let found = at(&item.payload, &candidate.at);
            if let Some(value) = found {
                assert!(
                    value
                        .as_array()
                        .is_some_and(|entries| entries.iter().all(serde_json::Value::is_object)),
                    "descriptor.payload_paths declares links of kind {:?} at {:?}, which does \
                     not lead to an array of objects on this adapter's own item {} -- a link \
                     list must be one, or nothing at all. Payload: {}",
                    item.kind,
                    candidate.at.segments(),
                    item.entity,
                    item.payload
                );
                seen.resolved = true;
            }
            seen.names_a_missing_key |= names_a_missing_key(&item.payload, &candidate.at);
            let entries = found
                .and_then(serde_json::Value::as_array)
                .map_or(&[][..], Vec::as_slice);
            let targets: Vec<PayloadPath> = candidate
                .outward
                .iter()
                .chain(&candidate.inward)
                .cloned()
                .collect();
            for (slot, paths_in) in [
                ("link targets", &targets),
                ("link relations", &candidate.relation),
                ("link labels", &candidate.label),
            ] {
                let seen = evidence.entry((&item.kind, slot)).or_default();
                for entry in entries {
                    for path in paths_in {
                        weigh(seen, slot, entry, path, Wanted::Text, "in a link of");
                    }
                }
            }
        }
        if paths.comments.is_empty() {
            assert!(
                knobas_spi_types::payload::resolve_comments(&item.payload, &paths.comments)
                    .is_empty(),
                "kind {:?} declares no comments, so every reader must miss on item {}",
                item.kind,
                item.entity
            );
        }
        // The worklog (#2403): `at` leads to an array of objects or to
        // nothing, and each entry's author (text) and seconds (a whole
        // number) are weighed in slots of their own, so a resolving `at`
        // excuses neither. A ticket nobody logged on carries an empty array,
        // which is evidence for `at` and none for the entries.
        for candidate in &paths.worklog {
            let seen = evidence.entry((&item.kind, field::WORKLOG)).or_default();
            let found = at(&item.payload, &candidate.at);
            if let Some(value) = found {
                assert!(
                    value
                        .as_array()
                        .is_some_and(|entries| entries.iter().all(serde_json::Value::is_object)),
                    "descriptor.payload_paths declares worklog of kind {:?} at {:?}, which does \
                     not lead to an array of objects on this adapter's own item {} -- a worklog \
                     must be one, or nothing at all. Payload: {}",
                    item.kind,
                    candidate.at.segments(),
                    item.entity,
                    item.payload
                );
                seen.resolved = true;
            }
            seen.names_a_missing_key |= names_a_missing_key(&item.payload, &candidate.at);
            let entries = found
                .and_then(serde_json::Value::as_array)
                .map_or(&[][..], Vec::as_slice);
            for (slot, paths_in, wanted) in [
                ("worklog authors", &candidate.author, Wanted::Text),
                ("worklog seconds", &candidate.seconds, Wanted::Integer),
            ] {
                let seen = evidence.entry((&item.kind, slot)).or_default();
                for entry in entries {
                    for path in paths_in {
                        weigh(seen, slot, entry, path, wanted, "in a worklog entry of");
                    }
                }
            }
        }
        // The chain of projects (#1019): `at` leads to an array of objects or
        // to nothing, and each key and name inside an element is a text path,
        // weighed in slots of their own so a resolving `at` excuses neither.
        for candidate in &paths.project_path {
            let seen = evidence
                .entry((&item.kind, field::PROJECT_PATH))
                .or_default();
            let found = at(&item.payload, &candidate.at);
            if let Some(value) = found {
                assert!(
                    value
                        .as_array()
                        .is_some_and(|chain| chain.iter().all(serde_json::Value::is_object)),
                    "descriptor.payload_paths declares project_path of kind {:?} at {:?}, which \
                     does not lead to an array of objects on this adapter's own item {} -- a chain \
                     of projects must be one, or nothing at all. Payload: {}",
                    item.kind,
                    candidate.at.segments(),
                    item.entity,
                    item.payload
                );
                seen.resolved = true;
            }
            seen.names_a_missing_key |= names_a_missing_key(&item.payload, &candidate.at);
            let elements = found
                .and_then(serde_json::Value::as_array)
                .map_or(&[][..], Vec::as_slice);
            for (slot, paths_in) in [
                ("project_path keys", &candidate.key),
                ("project_path names", &candidate.name),
            ] {
                let seen = evidence.entry((&item.kind, slot)).or_default();
                for element in elements {
                    for path in paths_in {
                        weigh(seen, slot, element, path, Wanted::Text, "in a project of");
                    }
                }
            }
        }
        // The attachment list (#2404): `at` leads to an array of objects or
        // to nothing, as a chain of projects does, and each fact inside an
        // element is weighed in a slot of its own.
        for candidate in &paths.attachments {
            let seen = evidence
                .entry((&item.kind, field::ATTACHMENTS))
                .or_default();
            let found = at(&item.payload, &candidate.at);
            if let Some(value) = found {
                assert!(
                    value
                        .as_array()
                        .is_some_and(|files| files.iter().all(serde_json::Value::is_object)),
                    "descriptor.payload_paths declares attachments of kind {:?} at {:?}, which \
                     does not lead to an array of objects on this adapter's own item {} -- an \
                     attachment list must be one, or nothing at all. Payload: {}",
                    item.kind,
                    candidate.at.segments(),
                    item.entity,
                    item.payload
                );
                seen.resolved = true;
            }
            seen.names_a_missing_key |= names_a_missing_key(&item.payload, &candidate.at);
            let elements = found
                .and_then(serde_json::Value::as_array)
                .map_or(&[][..], Vec::as_slice);
            for (slot, paths_in, wanted) in [
                ("attachment ids", &candidate.id, Wanted::Text),
                ("attachment names", &candidate.name, Wanted::Text),
                ("attachment mimes", &candidate.mime, Wanted::Text),
                ("attachment sizes", &candidate.size, Wanted::Integer),
                ("attachment authors", &candidate.author, Wanted::Text),
                ("attachment times", &candidate.created, Wanted::Instant),
                ("attachment contents", &candidate.content, Wanted::Text),
                ("attachment thumbnails", &candidate.thumbnail, Wanted::Text),
            ] {
                let seen = evidence.entry((&item.kind, slot)).or_default();
                for element in elements {
                    for path in paths_in {
                        weigh(seen, slot, element, path, wanted, "in an attachment of");
                    }
                }
            }
        }
        if paths.attachments.is_empty() {
            assert!(
                knobas_spi_types::payload::resolve_attachments(&item.payload, &paths.attachments)
                    .is_empty(),
                "kind {:?} declares no attachments, so every reader must miss on item {}",
                item.kind,
                item.entity
            );
        }
        if paths.project_path.is_empty() {
            assert!(
                knobas_spi_types::payload::resolve_project_path(&item.payload, &paths.project_path)
                    .is_empty(),
                "kind {:?} declares no project_path, so every reader must miss on item {}",
                item.kind,
                item.entity
            );
        }
        // The state declaration (#666): each candidate's `at` leads to a
        // string or a boolean or nothing, and is weighed for clause 3 like
        // any path; and the kind, if it declares a state, must draw a chip on
        // some item of the corpus -- a value map naming nothing the source
        // writes is a chip no row shows.
        for candidate in &paths.state {
            let seen = evidence.entry((&item.kind, field::STATE)).or_default();
            if let Some(value) = at(&item.payload, &candidate.at) {
                assert!(
                    value.is_string() || value.is_boolean(),
                    "descriptor.payload_paths declares state of kind {:?} at {:?}, which leads \
                     to {} on this adapter's own item {} -- a state must be a string or a \
                     boolean, or nothing at all. Payload: {}",
                    item.kind,
                    candidate.at.segments(),
                    match value {
                        serde_json::Value::Object(_) => "an object",
                        serde_json::Value::Array(_) => "an array",
                        _ => "a number",
                    },
                    item.entity,
                    item.payload
                );
                seen.resolved = true;
            }
            seen.names_a_missing_key |= names_a_missing_key(&item.payload, &candidate.at);
        }
        // A run's trigger (#961): each candidate's `at` is weighed as a text
        // path, in one slot as `state`'s candidates are; a kind that declares
        // none must miss.
        for candidate in &paths.trigger {
            let seen = evidence.entry((&item.kind, field::TRIGGER)).or_default();
            weigh(
                seen,
                field::TRIGGER,
                &item.payload,
                &candidate.at,
                Wanted::Text,
                "on",
            );
        }
        if paths.trigger.is_empty() {
            assert_eq!(
                resolve_trigger(&item.payload, &paths.trigger),
                None,
                "kind {:?} declares no trigger, so every reader must miss on item {}",
                item.kind,
                item.entity
            );
        }
        if !paths.state.is_empty() {
            *chips.entry(item.kind.as_str()).or_default() |=
                resolve_state(&item.payload, &paths.state).is_some();
        } else {
            assert_eq!(
                resolve_state(&item.payload, &paths.state),
                None,
                "kind {:?} declares no state, so every reader must miss on item {}",
                item.kind,
                item.entity
            );
        }

        // The parent's own record (the deputy's ruling of 2026-10-11 on
        // #595): `under:` returns a mirrored parent by reading the children's
        // declared names off its root, so on this kind's records -- if it is
        // anyone's parent kind -- each of those names is held to clause 2 and
        // clause 3 in a slot of its own, apart from the children's.
        if let Some(names) = names_as_parent.get(item.kind.as_str()) {
            let seen = evidence
                .entry((&item.kind, "the parent's own names"))
                .or_default();
            for name in names {
                weigh(
                    seen,
                    "the parent's own names",
                    &item.payload,
                    name,
                    Wanted::Text,
                    "on",
                );
            }
        }
        if paths.parent.is_empty() {
            assert!(
                resolve_parents(&item.payload, &paths.parent).is_empty(),
                "kind {:?} declares no parent, so every `under:` read must miss on item {}",
                item.kind,
                item.entity
            );
        }

        // Clause 4: what this kind does not declare, no reader may produce --
        // including for a kind that declares nothing at all, which is most of
        // a corpus and the place a knobas-side fallback would show up first.
        for (name, candidates, _) in scalars {
            if candidates.is_empty() && name != field::MERGED {
                assert_eq!(
                    resolve_string(&item.payload, candidates),
                    None,
                    "kind {:?} declares no {name}, so every reader must miss on item {} -- a \
                     value here is knobas guessing at a shape no adapter claimed",
                    item.kind,
                    item.entity
                );
            }
        }
        if paths.merged.is_empty() {
            assert_eq!(
                resolve_flag(&item.payload, &paths.merged),
                None,
                "kind {:?} declares no merged flag, so every reader must miss on item {}",
                item.kind,
                item.entity
            );
        }
        for (name, candidates) in lists {
            if candidates.is_empty() {
                assert!(
                    resolve_list(&item.payload, candidates).is_empty(),
                    "kind {:?} declares no {name}, so every reader must miss on item {}",
                    item.kind,
                    item.entity
                );
            }
        }
    }

    for (kind, drew) in chips {
        assert!(
            drew,
            "descriptor.payload_paths declares state of kind {kind:?}, and no item of that kind \
             draws a chip -- the value map names nothing this adapter's own records carry, so \
             every row of the kind shows no state while looking like a source that has none"
        );
    }

    for ((kind, name), seen) in evidence {
        assert!(
            seen.resolved || !seen.names_a_missing_key,
            "descriptor.payload_paths declares {name} of kind {kind:?} at a path no item of that \
             kind resolves, and some of those items carry an object the path's next key is simply \
             not in -- so it names a key this adapter's own records do not have, and every reader \
             of it misses for ever while looking exactly like a source that says nothing"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::{Fault, battery};
    use crate::{
        AuthMethod, Capability, ConnectionInfo, Cursor, KindInfo, Sink, Source, SourceDescriptor,
        SourceError, SyncItem, WriteOp,
    };
    use knobas_spi_types::entity::EntityRef;

    /// How the adapter under test misbehaves -- one variant per battery
    /// assertion, so an assertion that stops being enforced turns exactly one
    /// test red.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Behavior {
        /// Honours the whole contract, declaring no write ops.
        Good,
        /// Spells its token as a query parameter (#2662), well formed.
        SpellsItsTokenInTheQuery,
        /// Spells its token in a header the host sets (#2662).
        SpellsItsTokenAsUserAgent,
        /// Gives a reason for a write it does not declare (#2663), and
        /// `undeclared_reason` answers it by the trait's default.
        GivesAReasonForComment,
        /// Gives a reason for a write it declares (#2663).
        GivesAReasonForADeclaredWrite,
        /// Gives a reason that `undeclared_reason` contradicts (#2663).
        AnswersAnotherReason,
        /// Honours the whole contract and declares `comment`, shaped like Task
        /// 7's mock. Its `write` panics, so the battery accepting it is proof
        /// that the declared-op guard skipped it rather than performing a real
        /// write against what would be a live system.
        DeclaresAWriteOp,
        /// Emits nothing at all: the do-nothing adapter.
        Null,
        /// Declares a blank source id, so every id it emits is unparseable.
        BlankSourceId,
        /// Names itself after a namespace knobas keeps for its own entities.
        ReservedSourceId,
        /// Names itself with something that is not a slug -- uppercase and an
        /// underscore, the two things a human types first. Otherwise perfect:
        /// it emits into its own odd namespace consistently, so the slug rule
        /// is the *only* clause it fails.
        NonSlugSourceId,
        /// Fails `test_connection` when nothing is wrong, while classifying
        /// both faults correctly -- so it fails the healthy-connect clause
        /// alone.
        FailsWhileHealthy,
        /// Emits an item namespaced to something other than the source id.
        ForeignNamespace,
        /// Emits an item with a blank key -- `EntityRef::new` does not check.
        IllFormedId,
        /// Emits an item of a kind absent from `descriptor.entity_kinds`.
        UndeclaredKind,
        /// Ignores the cursor and re-emits everything on an incremental sync.
        IgnoresCursor,
        /// Emits nothing on an incremental sync but hands back a *new* cursor,
        /// so every idle poll reads as a change.
        MovesTheCursorWhenIdle,
        /// `test_connection` reports an auth failure as `Protocol`.
        MisclassifiesAuthOnConnect,
        /// `test_connection` reports a connectivity failure as `Protocol`.
        MisclassifiesReachOnConnect,
        /// `sync` reports an auth failure as `Protocol`, though
        /// `test_connection` gets it right.
        MisclassifiesAuthOnSync,
        /// `sync` reports a connectivity failure as `Protocol`.
        MisclassifiesReachOnSync,
        /// Declares a write-op identifier that is not one the SPI defines.
        UnknownWriteOpId,
        /// Advertises `Capability::Write` while listing no write ops.
        WriteCapabilityWithoutOps,
        /// Lists write ops while reading as read-only.
        WriteOpsWithoutCapability,
        /// Accepts a write op it never declared instead of refusing it.
        AcceptsUndeclaredWrite,
        /// Declares `transition` -- so it has a workflow -- and its
        /// reachable-transition read panics if reached. The battery accepting
        /// it is what proves clause 8 skips the answering side instead of
        /// probing a live instance with a target that exists nowhere.
        DeclaresTransition,
        /// Has no workflow and answers the reachable-transition read anyway,
        /// with a list it made up.
        AnswersTheTransitionRead,
        /// Refuses the reachable-transition read without saying which adapter
        /// refused, leaving a four-source room with an unattributable
        /// "protocol error".
        RefusesTheReadAnonymously,
        /// Swallows the sink's error and reports a successful sync.
        SwallowsSinkError,
        /// Draws nothing for its one kind: `None` is an answer, not a failure.
        DrawsNoView,
        /// Fails the source view of an entity it emitted itself.
        FailsTheView,
        /// Draws a view whose two sections share one id, so a deferred read
        /// could not say which it wants.
        RepeatsASectionId,
        /// Draws a deferred section whose own read answers a different one.
        DefersASectionItCannotRead,
        /// Declares payload paths for a kind absent from `entity_kinds`.
        PayloadPathsForAKindItDoesNotEmit,
        /// Declares the same kind's payload paths twice, so the second entry
        /// is a declaration nothing reads.
        PayloadPathsForOneKindTwice,
        /// Declares a status one key off in its **last** segment
        /// (`fields.status.nam`), which its own items do not carry -- a read
        /// that misses for ever and looks exactly like a source that says
        /// nothing.
        MisspelledPayloadPath,
        /// The same typo one segment **earlier** (`fieldz.status.name`), where
        /// the walk stops at the payload root rather than deep inside it.
        /// Structurally the harder of the two to catch, and the reason clause
        /// 3 asks about a missing key rather than about a container.
        MisspelledPayloadPathAtTheRoot,
        /// Declares a status at `fields.status`, which lands on the object
        /// rather than on a string.
        PayloadPathOntoAnObject,
        /// Declares reviewers whose entry key its own elements do not carry.
        MisspelledReviewerEntry,
        /// Emits `ticket` correctly while also declaring a second kind,
        /// `gadget`, whose declaration is wholly wrong -- and emits no
        /// `gadget`. The corpus never populates that kind, so the clause
        /// gathers no evidence about it and accepts. Tolerance, not a bug:
        /// see `accepts_a_wrong_declaration_for_a_kind_the_corpus_never_populates`.
        WrongPathsForAKindTheCorpusNeverPopulates,
        /// Declares two status candidates: the first resolves on every item,
        /// the second names a key those items do not have. The candidates
        /// pool one evidence slot, so the first excuses the second and the
        /// clause accepts. Tolerance, not a bug: see
        /// `accepts_a_later_candidate_an_earlier_one_resolves_for`.
        ASecondCandidateNoItemResolves,
        /// Declares a parent whose kind is not one of its own `entity_kinds`
        /// -- a name no `under:` suggestion could ever say what it is.
        ParentOfAKindItDoesNotEmit,
        /// Declares a parent `at` the status name, which leads to a string:
        /// neither an object nor a chain of them (#595).
        ParentAtOntoAString,
        /// Declares a parent `at` an array whose elements are strings, not
        /// parent objects.
        ParentAtOntoAnArrayOfStrings,
        /// Declares a parent at `fields.epicc`, a key its records do not have.
        MisspelledParentAt,
        /// Declares a parent whose name sits at `kee` inside the parent
        /// object, which carries `key`.
        MisspelledParentName,
        /// Its tickets are their own parent kind, and the children's parent
        /// objects carry `key` -- but the tickets' own records do not, so
        /// `under:` could reach the children of an epic and never the epic
        /// itself (the deputy's ruling of 2026-10-11 on #595).
        ParentRecordsLackTheirName,
        /// Its tickets carry `key` on their own records, but as an object
        /// rather than the string a name has to be.
        ParentRecordsNameIsNotAString,
        /// Declares the parent's names as `key` then `kee`. `key` resolves on
        /// the epic objects and on the tickets' own records, `kee` on neither:
        /// the names share their slot, so the battery accepts. Tolerance, not
        /// a bug: see `accepts_a_parent_name_an_earlier_name_resolves_for`.
        ASecondParentNameNoRecordCarries,
        /// Declares a state whose value map names no value its records carry
        /// (`Done`, on tickets that are all `In Progress`): no row of the
        /// kind would ever draw a chip (#666).
        StateNoItemResolves,
        /// Declares a state `at` the status object rather than its name.
        StateOntoAnObject,
        /// Declares its tickets runs of the Builds frame with no `pipeline`
        /// path: rows nothing can place under a pipeline (#848).
        FrameWithoutPipeline,
        /// Declares its tickets pipelines with a `pipeline` path but no
        /// `name`: rows the Builds list cannot name (#848).
        PipelineWithoutName,
        /// Declares a run's `started` at the ticket key, a string that is no
        /// instant (#848).
        StartedThatIsNoInstant,
        /// Declares a run's trigger at a key its records do not have
        /// (`triggerd`, #961).
        TriggerAtAMissingKey,
        /// Declares who started a run at a key its records do not have
        /// (`startedBy`), with no trigger to say nobody did (#961).
        StartedByAtAMissingKey,
        /// The same `started_by`, on records whose declared trigger is a
        /// change: runs nobody started, so the absent key is the source
        /// saying nothing (#961). Conforming.
        StartedByOnRunsNobodyStarted,
        /// The same `started_by`, on records whose declared trigger is a
        /// person: runs somebody started, so the absent key is a misspelled
        /// path and still evidence (#961).
        StartedByOnRunsAPersonStarted,
        /// Declares the agent a run ran on at a key its records do not have
        /// (`agnt`, #1004).
        AgentAtAMissingKey,
        /// Declares a response time (#1224) at the ticket's `key`, a string:
        /// a reading must be a number.
        ResponseTimeThatIsNoNumber,
        /// Declares a response time at a reading with a fraction (`13.5`),
        /// as Uptime Kuma reports one: conforming (#1224).
        ResponseTimeWithAFraction,
        /// Declares the branch a pull request is opened into (#1227) at a
        /// key its records do not have (`bse`).
        BaseAtAMissingKey,
        /// Declares its tickets saved views (#2050) with no `source_query`:
        /// the projection reads a view's query there and nowhere else.
        SavedViewWithoutQuery,
        /// Declares its tickets saved views with a query, a board type, a
        /// sub-query and a sprint, the sprint at an object, and a kind, an
        /// id, an effective query, columns and keys (#2709): conforming.
        SavedViewWithItsPaths,
        SavedViewNamingNoProjectsKey,
        /// Declares a saved-view path on a kind that is not a saved view (#2709).
        SavedViewPathOnNonSavedView,
        /// Declares `view_columns` at a string (#2709).
        SavedViewColumnsNotAList,
        /// Declares a saved view's sprint at the ticket's `key`, a string: a
        /// sprint is an object.
        SprintThatIsNoObject,
        /// Declares its attachment list at the key, a string (#2404).
        AttachmentsThatAreNoList,
        /// A thread declared at a string (#2682).
        CommentsThatAreNoList,
        /// The record's own mentions declared at a string (#2683).
        MentionsThatAreNoList,
        /// A parent's key declared at a key the parent objects lack (#2684).
        ParentKeyAtAMissingKey,
        /// Recorded links declared at a string (#2685).
        LinksThatAreNoList,
        /// A monitor's address declared at a key its records lack (#2686).
        AddressAtAMissingKey,
        /// A run's status text declared at an array (#2686).
        StatusTextThatIsNoText,
        /// Declares what a run is doing now at a key its records do not
        /// have (`stage`), on records with no `started`: runs not in flight,
        /// so the absent key is the source saying nothing (#1004).
        /// Conforming.
        CurrentStepOnRunsNotInFlight,
        /// The same `current_step`, on records that started and have not
        /// finished: runs in flight, so the absent key is a misspelled path
        /// (#1004).
        CurrentStepOnRunsInFlight,
        /// Declares a run's three test counts at keys its records do not
        /// have (`tests.*`), on records with no test summary at all: runs
        /// that ran no tests, so the absent keys are the source saying
        /// nothing (#1448). Conforming.
        TestCountsOnRunsWithoutTests,
        /// Declares `tests_failed` where the records have a count and
        /// `tests_passed` at a key beside it they do not (`pased`): the
        /// summary is there, so the missing count is a misspelled path
        /// (#1448).
        TestCountMissingFromASummary,
        /// Claims the code-host role, emitting only tickets: no `repo` kind
        /// (#1193).
        ClaimsCodeHostWithoutItsKinds,
        /// Names an address to clone from, and claims no code host (#1197).
        ClonesWithoutACodeHostClaim,
        /// Claims the ticket-system role over tickets that declare every
        /// path it needs, and the read: conforming (#1193). It declares no
        /// `transition`, so it is a read-only ticket system and answers the
        /// read it claims with a refusal by name (#1225).
        ClaimsTicketSystem,
        /// The same read-only ticket system, answering the transitions read
        /// with a list of moves it cannot make (#1225).
        ClaimsTicketSystemAndAnswersTheTransitionRead,
        /// The same claim over tickets that declare no priority (#1193).
        ClaimsTicketSystemWithoutPriority,
        /// A ticket system that declares `edit_ticket` and claims
        /// `ticket_fields`, answers the fields of its tickets in the
        /// vocabulary's rules (the priority read only), refuses an empty
        /// edit, an unlisted field and the read-only one by name, answers the
        /// assignee's list, and panics on any other edit: the conforming case
        /// of clause 15 (ADR-0054).
        EditsTickets,
        /// The same, answering `None` for its ticket.
        EditsTicketsAnsweringNone,
        /// The same, its summary of kind `number`.
        EditsTicketsWithAFaultyField,
        /// The same, taking an edit that carries nothing.
        EditsTicketsAcceptingAnEmptyEdit,
        /// The same, taking an edit of a field its answer did not list.
        EditsTicketsAcceptingAnUnlistedField,
        /// The same, taking an edit of the priority it says is read only.
        EditsTicketsAcceptingAReadOnlyField,
        /// The same, answering no list for its assignee.
        EditsTicketsWithoutOptions,
        /// The same, refusing an unlisted field without naming it.
        EditsTicketsRefusingAnUnlistedFieldVaguely,
        /// A read-only ticket system (`ClaimsTicketSystem`) that answers
        /// `ticket_fields` all the same.
        AnswersFieldsWithoutEdit,
        /// Claims CI over a pipeline and a run kind declaring their paths,
        /// with `run_log` and one optional read: conforming (#1193).
        ClaimsCi,
        /// The same claim without the `run_log` read (#1193).
        ClaimsCiWithoutRunLog,
        /// Claims the wiki role over pages that declare a space and no
        /// parent (#1193).
        ClaimsWikiWithoutParent,
        /// Claims monitoring over monitors that declare no state (#1193).
        ClaimsMonitoringWithoutState,
        /// Claims a custom role namespaced to its own kind, `test:thing`, with
        /// no reads: conforming (#1201, ADR-0029).
        ClaimsItsCustomRole,
        /// Claims `other-adapter:thing`, a custom role namespaced to another
        /// adapter, which no adapter but that one may claim (#1201).
        ClaimsAnotherAdaptersCustomRole,
        /// Declares the source action `add_label` and `source_action` beside
        /// it, refuses every other id, and panics if the declared one is
        /// performed (#1194): the conforming case of clause 11.
        DeclaresASourceAction,
        /// Declares `add_label` and performs any source action it is handed.
        PerformsAnUndeclaredSourceAction,
        /// Declares `add_label` without `source_action` in `write_ops`.
        SourceActionsWithoutTheOp,
        /// Lists `source_action` in `write_ops` and declares no action.
        SourceActionOpWithoutActions,
        /// Declares `add_label` twice.
        RepeatsASourceAction,
        /// Declares where a ticket's editor is named (#2654): a path that
        /// lands on a string, on a kind the Docs search never reads it off.
        EditorNameOnATicket,
        /// Declares an editor's name at a path that lands on an object.
        EditorNameOntoAnObject,
        /// Lists a search alias the grammar cannot read as one token.
        MalformedSearchAlias,
        /// Lists a well-spelled search alias: conforming.
        DeclaresASearchAlias,
        /// Claims its custom role `test:thing` with the page "Things":
        /// conforming (clause 29, #2725).
        DeclaresAPage,
        /// Claims `test:thing` with a page whose name is blank (clause 29).
        DeclaresAPageWithABlankName,
        /// Claims `test:thing` with a page, opens its tickets there at
        /// `ticket/{key}`, and answers that address: conforming (clause 31,
        /// #2740).
        OpensItsTicketsOnItsPage,
        /// Says its tickets leave with their parent, and declares none
        /// (clause 56, #2855).
        LeavesWithAParentItDoesNotDeclare,
        /// Says its tickets in `warn` can be read, which its state map does
        /// not draw (clause 58, #3020).
        ReadsAToneItDoesNotDraw,
        /// Its rail counts its unread tickets in a tone it declares no
        /// ticket can be read in (clause 58, #3020).
        CountsUnreadInAToneItDoesNotDeclare,
        /// The rail its source answers counts the unread items of a kind its
        /// page does not draw (clause 58, #3020).
        AnswersARailThatCountsUnreadOfAKindItDoesNotDraw,
        /// Declares the source action `add_label` and says it compares the
        /// values `ship_label` was read as (clause 59, #2966).
        ComparesReadOfAnActionItDoesNotDeclare,
        /// The same, naming `add_label` twice (clause 59).
        ComparesReadOfOneActionTwice,
        /// Declares the source action `save_thing` as comparing the values
        /// as read, over a thing whose speed is 25 and mode steady, and does
        /// (#2966).
        ComparesASave,
        /// The same, but looks at the speed alone.
        ComparesOneFieldOfASave,
        /// The same, but stores whatever it is handed.
        ComparesNoFieldOfASave,
        /// Opens its tickets on its page, whose view it never answers.
        OpensItsTicketsWhereItAnswersNoPage,
        /// Claims `test:thing` with a page whose first address answers two
        /// tables, one in a side panel, each named apart: conforming
        /// (clause 33, #2773).
        DrawsTwoTablesNamedApart,
        /// The same two tables, neither naming itself (clause 33).
        DrawsTwoTablesNamingNone,
        /// The same two tables behind the external host, which fails the
        /// read of such a view (clause 33).
        DrawsTwoTablesNamingNoneBehindTheHost,
        /// Claims `test:thing` with a page whose first address answers a
        /// table whose row carries a bulk-able action: conforming (clause
        /// 35, #2799).
        DrawsABulkAbleRowAction,
        /// The same page with the bulk-able action on its toolbar (clause
        /// 35).
        DrawsABulkAbleToolbarAction,
        /// Marks its item detail's toolbar action bulk-able (clause 35).
        MarksItsDetailToolbarBulkAble,
        /// Its item detail says its times in `CET`, an abbreviation (clause
        /// 57, #3002).
        SaysItsDetailsTimesInAnAbbreviation,
        /// Claims `test:thing` with a page whose first address draws a note
        /// whose action names two items: conforming (clause 39, #2801).
        DrawsANoteNamingItsItems,
        /// The same page with that action on a table's row (clause 39).
        DrawsARowActionNamingItsItems,
        /// Names two items in its item detail's toolbar action, which also
        /// names an `entity` (clause 39).
        NamesItemsAndAnEntityOnItsDetail,
        /// Draws a steps block whose steps set no key, a problem block
        /// headed `Lift` and a timeline oldest first on its item detail:
        /// conforming (clauses 36 to 38 on a detail).
        DrawsStepsAProblemAndATimelineOnItsDetail,
        /// The same detail, one step setting `tab`: a detail names no view
        /// state (clause 36).
        DrawsAStepOnAKeyOnItsDetail,
        /// The same detail, its problem block's heading blank (clause 37).
        DrawsABlankProblemOnItsDetail,
        /// The same detail, its timeline's second instant before its first
        /// (clause 38).
        DrawsATimelineGoingBackOnItsDetail,
        /// Draws a values by step block of one column on its item detail,
        /// which opens nothing: conforming (clause 44 on a detail, #2867).
        DrawsValuesByStepOnItsDetail,
        /// The same detail, its column's header setting `tab` (clause 44).
        DrawsAValueColumnOnAKeyOnItsDetail,
        /// Defers its item detail's *Log* tab, whose own read draws a
        /// problem block with a blank heading (clause 37 on a deferred
        /// section).
        DrawsABlankProblemOnADeferredTab,
        /// Opens its tickets at a path without `{key}`.
        OpensItsTicketsAtAPathWithoutTheKey,
        /// Claims `test:thing` with a page that names the key `tab`, whose
        /// first address draws a steps block: one step sets `tab`, one sets
        /// nothing. Conforming (clause 36, #2792).
        DrawsStepsOnItsKeys,
        /// The same steps block, one step setting `at`, a key the page does
        /// not name (clause 36).
        DrawsAStepOnAKeyItsPageLacks,
        /// The same steps block, its window past the whole's last entry,
        /// where the conforming one is entries 27 and 28 of 29 (clause 36,
        /// #2861).
        DrawsStepsOfAWindowPastItsWhole,
        /// The same steps block, its loop's second pass without a label,
        /// where the conforming one's is `B02` (clause 36, #2865).
        DrawsAPassWithoutALabel,
        /// Claims `test:thing` with a page whose first address draws a
        /// problem block headed `Lift`: conforming (clause 37, #2793).
        DrawsAProblem,
        /// The same problem block with a blank heading (clause 37).
        DrawsAProblemWithABlankHeading,
        /// The same problem block, its link to `m-1` without words (clause
        /// 37, #2847).
        DrawsAProblemLinkWithNoWords,
        /// The same problem block, its link setting `message`, a key the page
        /// does not name (clause 37, #2847).
        DrawsAProblemLinkOnAKeyItsPageLacks,
        /// Claims `test:thing` with a page that names the key `tab`, whose
        /// first address draws a head with the tabs *Overview* and *Trace*
        /// (`tab=trace`), and whose *Trace* draws a timeline, oldest first:
        /// conforming (clause 38, #2794).
        DrawsATimelineOnATab,
        /// The same, its timeline's second instant before its first, on the
        /// *Trace* tab alone (clause 38, which reads the tabs a head names).
        DrawsATimelineGoingBackOnATab,
        /// The same timeline, oldest first, its `focus` on a third entry it
        /// did not send (clause 38, #2810).
        DrawsATimelineFocusedPastItsEntries,
        /// The same timeline, oldest first, a change of its failure without
        /// a name, where the conforming one names `status` (clause 38,
        /// #2860).
        DrawsATimelineWithAnUnnamedChange,
        /// The same timeline, its two entries beginning at 28 of 29, where
        /// the conforming one begins at 27 (clause 38, #2861).
        DrawsATimelineEndingPastItsTotal,
        /// Claims `test:thing` with a page that names the keys `tab` and
        /// `file`, whose first address draws a head with the tabs
        /// *Overview* and *Files* (`tab=files`), and whose *Files* draws a
        /// file list of two loose files picked by `file`: conforming
        /// (clause 43, #2842).
        DrawsAFileListOnATab,
        /// The same, its second loose file's path blank (clause 43).
        DrawsAFileListWithABlankPath,
        /// The same, both loose files keyed alike (clause 43).
        DrawsAFileListKeyedTwice,
        /// The same, its second loose file's key blank (clause 43).
        DrawsAFileListWithABlankKey,
        /// The same, picked by `message`, a key the page does not name
        /// (clause 43).
        DrawsAFileListPickedByAKeyThePageLacks,
        /// The same, its *Overview*'s short list (#2847) opening `view`, a
        /// key the page does not name, where the conforming one opens
        /// `tab=files` (clause 43).
        DrawsAShortFileListOpeningAKeyThePageLacks,
        /// The same, its second loose file following `m-9`, which no file
        /// list of the view names (clause 43, #2848).
        DrawsAFileListFollowingAFileItLacks,
        /// The same, its *Overview*'s short list of one file saying the
        /// source holds 1, where the conforming one says 2 (clause 43,
        /// #2869): a `total` at what it sent cuts nothing.
        DrawsAFileListCutAtWhatItSent,
        /// The same, its files from a window of entries 4 to 3, where the
        /// conforming one's are from 2 to 3 of 5 (clause 43, #2861).
        DrawsAFileListOfAWindowBackwards,
        /// The same, its second loose file naming an item of kind `parcel`,
        /// which the descriptor does not declare (clause 43, #2843).
        DrawsAFileListNamingAnItemOfNoKind,
        /// Claims `test:thing` with a page that names the key `tab`, whose
        /// first address draws a values by step block of two columns and a
        /// write in the second: conforming (clause 44, #2862).
        DrawsValuesByStep,
        /// The same, its write at an entry between the two columns
        /// (clause 44).
        DrawsAValueWrittenBetweenItsColumns,
        /// Claims `test:thing` with a page that names the key `tab`, whose
        /// first address draws a head with the tabs *Overview* and *Diagram*
        /// (`tab=diagram`), and whose *Diagram* draws a picture of 720 by
        /// 120 with two marks, the second opening `tab`: conforming (clause
        /// 45, #2866).
        DrawsAPictureOnATab,
        /// The same, its second mark's box ending at 721 (clause 45).
        DrawsAPictureWithAMarkPastItsWidth,
        /// The same, its second mark's label blank (clause 45).
        DrawsAPictureWithABlankLabel,
        /// The same, its second mark opening `view`, a key the page does not
        /// name (clause 45).
        DrawsAPictureMarkedOnAKeyThePageLacks,
        /// The same, its second mark an ellipse with a corner radius (clause
        /// 45, #2902).
        DrawsAPictureWithARadiusOnAnEllipse,
        /// The same, its loose file naming an item of kind `parcel`, which
        /// the descriptor does not declare (clause 43, #2843).
        DrawsAPictureNamingAnItemOfNoKind,
        /// Claims `test:thing` with a page that names the key `tab`, whose
        /// first address draws its picture as a dialog, *Model*, a mark's
        /// detail a fact and a chip opening `tab=trace`: conforming (clause
        /// 45, spec #2939, #2949).
        DrawsAModelDialog,
        /// The same, its dialog's words blank (clause 45).
        DrawsAModelDialogOfNoWords,
        /// The same, its mark's chip opening `view`, a key the page does not
        /// name (clause 45).
        DrawsAModelMarkCallingOffItsKeys,
        /// Claims `test:thing` with a page that names the key `tab`, whose
        /// first address draws a table of a chip cell opening `tab=trace`, a
        /// gone chip, and a span run in two pieces: conforming (clause 48,
        /// spec #2939, #2941).
        DrawsChipAndSpanCells,
        /// The same, its gone chip still opening `transfer/1` (clause 48).
        DrawsAGoneChipThatOpens,
        /// The same, its chip opening `view`, a key the page does not name
        /// (clause 48).
        DrawsAChipOnAKeyThePageLacks,
        /// The same, its span's second piece starting before the first ends
        /// (clause 48).
        DrawsASpanWithPiecesOutOfOrder,
        /// The same, its state cell carrying a blank `below` state (clause 48,
        /// #3041).
        DrawsAStateCellWithBlankBelow,
        /// Claims `test:thing` with a page that names the key `tab`, whose
        /// first address draws an item's way in (#2972, 1.17.0): a head with
        /// keys, a lead, links, and a panel holding a table whose row opens
        /// `tab=trace` on a press, with a length, two chips and a column said
        /// from a start: conforming (clauses 37, 48 and 51).
        DrawsAWayIn,
        /// The same, its times said in `Europe/Berlin`: conforming (clause
        /// 57, #3002).
        DrawsAWayInInAZone,
        /// The same, its times said in `Europe/Berln`, no zone of the
        /// database (clause 57).
        DrawsAWayInInAZoneNobodyKnows,
        /// The same, its panel holding another panel in a stack (clause 52).
        DrawsAPanelInAPanel,
        /// The same, its row opening `view`, a key the page does not name
        /// (clause 37).
        DrawsARowOpeningAKeyThePageLacks,
        /// Declares the source action `save_thing` and claims `test:thing`
        /// with a page that names the key `tab`, whose first address draws a
        /// head with the tabs *Overview* and *Settings* (`tab=settings`), and
        /// whose *Settings* draws a form of a text and a choice saved by
        /// `save_thing`: conforming (clause 46, #2872).
        DrawsAFormOnATab,
        /// The same, its two fields both named `name` (clause 46).
        DrawsAFormWithFieldsNamedAlike,
        /// The same, its choice holding `dusk`, none of its options (clause
        /// 46).
        DrawsAFormWithAChoiceOffItsOptions,
        /// The same, saved by `store_thing`, which the descriptor does not
        /// declare (clause 46).
        DrawsAFormSavingAnUndeclaredAction,
        /// The same as `DrawsAFormWithFieldsNamedAlike`, but its head names
        /// no *Settings* tab: the form stands only on the address a row
        /// under its rail's top row opens (`tab=settings`), which clause 33's
        /// loop reaches through the rail alone (clause 46, #2872).
        DrawsAFormNamedAlikeWhereItsRailLeads,
        /// The same as `DrawsAFormNamedAlikeWhereItsRailLeads`, but its rail's
        /// row opens `scope=a`, whose head names the *Settings* tab, and only
        /// that tab on that address (`scope=a&tab=settings`) draws the form:
        /// the walk opens a tab on the address it stands on, keeping its
        /// state, as the shell's tab does (a lane's *Settings*; spec #2870,
        /// the final review's M1). Clause 46.
        DrawsAFormNamedAlikeOnARailRowsTab,
        /// The same as `DrawsAFormOnATab`, its *Test* `save_thing`, which
        /// the descriptor declares but not as a direct check (clause 46,
        /// #2874).
        DrawsAFormTestedByAQueuedAction,
        /// The same as `DrawsAFormOnATab`, whose form holds a secret, its
        /// *Save* `save_thing` declared no direct action (clause 46, #2875).
        DrawsASecretSavedByAQueuedAction,
        /// The same as `DrawsAFormOnATab`, its *Save* `save_thing` declared
        /// direct only, asking *Save the thing* and opening `{}` after:
        /// conforming (clause 49, #2882).
        DrawsARecoveryForm,
        /// The same, its address after setting `step`, a key the page does
        /// not name (clause 49).
        DrawsARecoveryFormAfterAKeyThePageLacks,
        /// The same, its page head also offering `save_thing` as a button
        /// the shell would queue (clause 49).
        OffersADirectOnlyActionQueued,
        /// The same as `DrawsARecoveryForm`, its item's detail also drawing a
        /// form saved by `save_thing`, which a detail can't send directly
        /// (clause 49).
        DrawsADirectOnlyFormOnItsDetail,
        /// The same as `DrawsARecoveryForm`, `check_thing` declared direct
        /// only as well as a check (clause 49).
        DeclaresADirectOnlyCheck,
        /// The same as `DrawsARecoveryForm`, its form holding a loose-file
        /// field, `ordersOut`, in place of its secret: conforming (clause 50,
        /// #2883).
        DrawsALooseFileField,
        /// The same, its loose file's path blank (clause 50).
        DrawsALooseFileFieldOfNoPath,
        /// The same as `DrawsALooseFileField`, its *Save* `save_thing` declared
        /// no direct action (clause 50).
        DrawsALooseFileFieldSavedByAQueuedAction,
        /// The same as `DrawsAFormOnATab`, with proposed values, a proposal
        /// naming `dismiss` and `unchanged_secrets` (`"code"`): conforming
        /// (clause 53, #3019).
        DrawsAFormWithProposal,
        /// The same, carrying `proposed` on a field without a `proposal` on
        /// the form (clause 53, #3019).
        DrawsAFormWithProposedWithoutProposal,
        /// The same, its `proposal.dismiss` naming a key the page does not
        /// name (clause 53, #3019).
        DrawsAFormWithProposalDismissingUnknownKey,
        /// Claims `test:thing` with a page that names the key `tab`, whose
        /// first address draws a call tree: a top, the row `here` under it
        /// and a sibling whose children were not sent, which a branch read
        /// answers: conforming (clause 51, #2982).
        DrawsACallTree,
        /// The same, no row of the tree marked `here` (clause 51).
        DrawsACallTreeMarkingNoRow,
        /// The same as `DrawsACallTree`, its branch read answering a row
        /// `here` (clause 51).
        DrawsACallTreeWhoseBranchMarksARow,
        /// The same as `DrawsACallTree`, its branch read answering a row
        /// keyed as the tree's top is (clause 51).
        DrawsACallTreeWhoseBranchRepeatsAKey,
        /// The same as `DrawsACallTree`, its branch read answering no row,
        /// the children gone since the tree was sent: conforming (clause 51).
        DrawsACallTreeWhoseBranchIsEmpty,
        /// The same as `DrawsACallTree`, reading no branch (clause 51).
        DrawsACallTreeItReadsNoBranchOf,
        /// The same as `DrawsACallTree`, with a blank `below` state on a row
        /// (clause 51, #3039).
        DrawsACallTreeWithBlankBelow,
        /// The same as `DrawsACallTree`, with a `below` state on a `line`
        /// row (clause 51, #3039).
        DrawsACallTreeWithBelowOnALine,
        /// Declares the source action `add_label` and `ship_label` as a
        /// direct action, which `source_actions` does not list (clause 47,
        /// #2874).
        DeclaresADirectActionItDoesNotPerform,
        /// Declares the source action `add_label`, none of them direct, and
        /// answers *done* to every direct action (clause 47, #2874).
        PerformsAnUndeclaredDirectAction,
        /// Claims `test:thing` with a page that names the keys `q` and `in`,
        /// whose first address draws a filters block, its search on `q`
        /// with a choice of field on `in`: conforming (clause 41, #2824).
        DrawsASearchFieldOnItsKeys,
        /// The same choice of field on `at`, a key the page does not name
        /// (clause 41).
        DrawsASearchFieldOnAKeyItsPageLacks,
        /// The same choice of field on `q`, the search's own key (clause 41).
        DrawsASearchFieldOnItsSearchKey,
        /// The same choice of field, two of its options unsetting `in`
        /// (clause 41).
        DrawsASearchFieldWithTwoDefaults,
        /// Declares `Capability::Refresh` and reads its item back as the
        /// sync emitted it: the conforming case of clause 13.
        Refreshes,
        /// Reads its item back without declaring `Capability::Refresh`.
        RefreshesWithoutTheCapability,
        /// Declares `Capability::Refresh` and answers `NotOffered` for all.
        DeclaresRefreshAndOffersNone,
        /// Declares `Capability::Refresh`, says its one kind is not
        /// refreshed, and answers `NotOffered` for it: the capability with no
        /// kind behind it (#2146).
        DeclaresRefreshForNoKind,
        /// Declares `Capability::Refresh`, says its one kind is not
        /// refreshed, and reads its item back all the same (#2146).
        RefreshesAKindDeclaredNotRefreshed,
        /// Reads its item back under another title than the sync's.
        RefreshesAnotherTitle,
        /// Reads its item back with another status at the declared path.
        RefreshesAnotherStatus,
        /// Answers a live item gone.
        RefreshesALiveItemAsGone,
        /// Reads its item back as the sync emitted it, but handed the payload
        /// the mirror holds, answers it with another status, as one the
        /// source dropped (#2778), though the source still has it.
        RefreshesWithThePayloadAsDropped,
        /// Draws its item's view, but handed the payload the mirror holds,
        /// draws it as one the source dropped (#2808), in a section of its
        /// own, though the source still has it.
        ViewsWithThePayloadAsDropped,
        /// Handed the position it discards, its backfill walks from that
        /// position rather than from the top, and so hands nothing on a
        /// source nothing changed (#2821).
        BackfillsFromTheDiscardedPosition,
        /// Fails on a position it did not write, and says nothing of it
        /// (clause 60, #3145).
        FailsOnAPositionUnsaid,
        /// The same, saying a blank line of it (clause 60).
        RefusesAPositionBlankly,
        /// The same, and says why: conforming (clause 60).
        RefusesAPosition,
        /// Claims `test:thing` with a page drawn from its tickets, whose rail
        /// drawn from the mirror counts them, from the counts where it is
        /// handed them (#2826): conforming.
        DrawsItsRailWithCounts,
        /// The same, but its rail drawn with counts counts one more ticket
        /// than the counts of the records it is handed say (#2826).
        DrawsItsRailWithCountsUnlikeItsRecords,
        /// The same as `DrawsItsRailWithCounts`, but its list drawn with
        /// counts counts one more ticket than the counts of the records it
        /// is handed say (#3060).
        DrawsItsListWithCountsUnlikeItsRecords,
        /// Reads nothing by id and walks its item with what stands under it
        /// (ADR-0047), finding nothing on a source nothing changed: the
        /// conforming case of the walk.
        WalksUnder,
        /// Walks, and finds the sync's items again on a source nothing changed.
        WalksUnderFindingWhatDidNotChange,
        /// Walks, finds nothing, and moves the position all the same.
        WalksUnderMovingThePosition,
    }

    struct TestSource {
        fault: Fault,
        behavior: Behavior,
    }

    impl TestSource {
        /// The fault this adapter should report, or `None` to carry on.
        fn faulted(&self, misclassify_auth: bool, misclassify_reach: bool) -> Option<SourceError> {
            match self.fault {
                Fault::None => None,
                Fault::Unauthorized if misclassify_auth => Some(SourceError::protocol("401")),
                Fault::Unauthorized => Some(SourceError::unauthorized()),
                Fault::Unreachable if misclassify_reach => {
                    Some(SourceError::protocol("no route to host"))
                }
                Fault::Unreachable => Some(SourceError::Unreachable("connection refused".into())),
            }
        }

        /// Whether this adapter's page draws its tickets from the mirror
        /// (#2826, #3060).
        fn draws_tickets(&self) -> bool {
            matches!(
                self.behavior,
                Behavior::DrawsItsRailWithCounts
                    | Behavior::DrawsItsRailWithCountsUnlikeItsRecords
                    | Behavior::DrawsItsListWithCountsUnlikeItsRecords
                    | Behavior::CountsUnreadInAToneItDoesNotDeclare
            )
        }

        /// The list address of page `test:thing` of the adapters that draw
        /// their rail (#3060): one line saying `n` tickets; `None` for every
        /// other adapter, page or address with a path.
        fn ticket_list(
            &self,
            address: &crate::page::PageAddress,
            n: u64,
        ) -> Option<crate::view::SourceView> {
            use crate::view::{Block, SourceView, ViewSection};
            (self.draws_tickets() && address.page == "test:thing" && address.path.is_empty()).then(
                || {
                    SourceView::new(vec![ViewSection {
                        id: "list".into(),
                        title: "Tickets".into(),
                        count: None,
                        deferred: false,
                        blocks: vec![Block::Text {
                            text: format!("{n} tickets"),
                            markdown: false,
                        }],
                    }])
                },
            )
        }

        /// The rail of page `page` of the adapters that draw theirs
        /// (#2826): one top count of `n` tickets; `None` for every other
        /// adapter or page.
        fn ticket_rail(&self, page: &str, n: u64) -> Option<crate::page::PageRail> {
            (self.draws_tickets() && page == "test:thing").then(|| crate::page::PageRail {
                rows: Vec::new(),
                counts: vec![crate::page::RailCount {
                    tone: crate::Tone::Info,
                    count: n,
                    title: format!("{n} tickets"),
                    path: String::new(),
                    state: crate::page::ViewState::new(),
                    unread: (self.behavior == Behavior::CountsUnreadInAToneItDoesNotDeclare).then(
                        || crate::page::UnreadOf {
                            kind: "ticket".into(),
                            tone: crate::Tone::Err,
                        },
                    ),
                }],
                ..crate::page::PageRail::default()
            })
        }
    }

    #[async_trait::async_trait]
    impl Source for TestSource {
        fn descriptor(&self) -> SourceDescriptor {
            SourceDescriptor {
                id: match self.behavior {
                    Behavior::BlankSourceId => String::new(),
                    // A real one: knobas' own monitor entities live here, and
                    // an Uptime Kuma adapter calling itself `monitor` is the
                    // obvious mistake.
                    Behavior::ReservedSourceId => "monitor".into(),
                    Behavior::NonSlugSourceId => "Test_Source".into(),
                    _ => "test".into(),
                },
                adapter_kind: "test".into(),
                name: "Test".into(),
                // Kept coherent with `write_ops` below for every behavior but
                // the two that exist to violate exactly that.
                capabilities: match self.behavior {
                    Behavior::DeclaresAWriteOp
                    | Behavior::GivesAReasonForADeclaredWrite
                    | Behavior::DeclaresTransition
                    | Behavior::UnknownWriteOpId
                    | Behavior::WriteCapabilityWithoutOps
                    | Behavior::DeclaresASourceAction
                    | Behavior::DrawsAFormOnATab
                    | Behavior::DrawsAFormWithFieldsNamedAlike
                    | Behavior::DrawsAFormWithAChoiceOffItsOptions
                    | Behavior::DrawsAFormSavingAnUndeclaredAction
                    | Behavior::DrawsAFormNamedAlikeWhereItsRailLeads
                    | Behavior::DrawsAFormNamedAlikeOnARailRowsTab
                    | Behavior::DrawsAFormTestedByAQueuedAction
                    | Behavior::DrawsASecretSavedByAQueuedAction
                    | Behavior::DrawsARecoveryForm
                    | Behavior::DrawsARecoveryFormAfterAKeyThePageLacks
                    | Behavior::OffersADirectOnlyActionQueued
                    | Behavior::DrawsADirectOnlyFormOnItsDetail
                    | Behavior::DeclaresADirectOnlyCheck
                    | Behavior::DrawsALooseFileField
                    | Behavior::DrawsALooseFileFieldOfNoPath
                    | Behavior::DrawsALooseFileFieldSavedByAQueuedAction
                    | Behavior::DrawsAFormWithProposal
                    | Behavior::DrawsAFormWithProposedWithoutProposal
                    | Behavior::DrawsAFormWithProposalDismissingUnknownKey
                    | Behavior::ComparesReadOfAnActionItDoesNotDeclare
                    | Behavior::ComparesReadOfOneActionTwice
                    | Behavior::ComparesASave
                    | Behavior::ComparesOneFieldOfASave
                    | Behavior::ComparesNoFieldOfASave
                    | Behavior::DeclaresADirectActionItDoesNotPerform
                    | Behavior::PerformsAnUndeclaredDirectAction
                    | Behavior::PerformsAnUndeclaredSourceAction
                    | Behavior::SourceActionsWithoutTheOp
                    | Behavior::SourceActionOpWithoutActions
                    | Behavior::RepeatsASourceAction
                    | Behavior::EditsTickets
                    | Behavior::EditsTicketsAnsweringNone
                    | Behavior::EditsTicketsWithAFaultyField
                    | Behavior::EditsTicketsAcceptingAnEmptyEdit
                    | Behavior::EditsTicketsAcceptingAnUnlistedField
                    | Behavior::EditsTicketsAcceptingAReadOnlyField
                    | Behavior::EditsTicketsWithoutOptions
                    | Behavior::EditsTicketsRefusingAnUnlistedFieldVaguely => {
                        vec![Capability::Search, Capability::Write]
                    }
                    Behavior::Refreshes
                    | Behavior::DeclaresRefreshAndOffersNone
                    | Behavior::DeclaresRefreshForNoKind
                    | Behavior::RefreshesAKindDeclaredNotRefreshed
                    | Behavior::RefreshesAnotherTitle
                    | Behavior::RefreshesAnotherStatus
                    | Behavior::RefreshesALiveItemAsGone
                    | Behavior::RefreshesWithThePayloadAsDropped
                    | Behavior::WalksUnder
                    | Behavior::WalksUnderFindingWhatDidNotChange
                    | Behavior::WalksUnderMovingThePosition => {
                        vec![Capability::Search, Capability::Refresh]
                    }
                    _ => vec![Capability::Search],
                },
                adapter_version: "0.1.0".into(),
                auth_methods: vec![AuthMethod::Pat],
                accepts_account: false,
                min_sync_interval_secs: 60,
                roles: {
                    use crate::role::{CI, CODE_HOST, MONITORING, RoleClaim, TICKET_SYSTEM, WIKI};
                    match self.behavior {
                        Behavior::ClaimsCodeHostWithoutItsKinds => {
                            vec![RoleClaim::new(CODE_HOST, [])]
                        }
                        Behavior::ClaimsTicketSystem
                        | Behavior::ClaimsTicketSystemAndAnswersTheTransitionRead
                        | Behavior::ClaimsTicketSystemWithoutPriority
                        | Behavior::AnswersFieldsWithoutEdit => {
                            vec![RoleClaim::new(TICKET_SYSTEM, ["reachable_transitions"])]
                        }
                        Behavior::EditsTickets
                        | Behavior::EditsTicketsAnsweringNone
                        | Behavior::EditsTicketsWithAFaultyField
                        | Behavior::EditsTicketsAcceptingAnEmptyEdit
                        | Behavior::EditsTicketsAcceptingAnUnlistedField
                        | Behavior::EditsTicketsAcceptingAReadOnlyField
                        | Behavior::EditsTicketsWithoutOptions
                        | Behavior::EditsTicketsRefusingAnUnlistedFieldVaguely => {
                            vec![RoleClaim::new(
                                TICKET_SYSTEM,
                                ["reachable_transitions", crate::role::TICKET_FIELDS],
                            )]
                        }
                        Behavior::ClaimsCi => vec![RoleClaim::new(CI, ["run_log", "run_tests"])],
                        Behavior::ClaimsCiWithoutRunLog => vec![RoleClaim::new(CI, ["run_tests"])],
                        Behavior::ClaimsWikiWithoutParent => {
                            vec![RoleClaim::new(WIKI, ["doc_content"])]
                        }
                        Behavior::ClaimsMonitoringWithoutState => {
                            vec![RoleClaim::new(MONITORING, [])]
                        }
                        Behavior::ClaimsItsCustomRole => vec![RoleClaim::new("test:thing", [])],
                        Behavior::DeclaresAPage
                        | Behavior::DrawsAProblem
                        | Behavior::DrawsAProblemWithABlankHeading
                        | Behavior::DrawsAProblemLinkWithNoWords
                        | Behavior::DrawsAProblemLinkOnAKeyItsPageLacks
                        | Behavior::DrawsTwoTablesNamedApart
                        | Behavior::DrawsTwoTablesNamingNone
                        | Behavior::DrawsTwoTablesNamingNoneBehindTheHost
                        | Behavior::DrawsABulkAbleRowAction
                        | Behavior::DrawsABulkAbleToolbarAction
                        | Behavior::DrawsANoteNamingItsItems
                        | Behavior::DrawsARowActionNamingItsItems
                        | Behavior::OpensItsTicketsOnItsPage
                        | Behavior::OpensItsTicketsWhereItAnswersNoPage
                        | Behavior::OpensItsTicketsAtAPathWithoutTheKey
                        | Behavior::AnswersARailThatCountsUnreadOfAKindItDoesNotDraw => {
                            vec![RoleClaim::new("test:thing", []).with_page("Things")]
                        }
                        Behavior::DrawsItsRailWithCounts
                        | Behavior::DrawsItsRailWithCountsUnlikeItsRecords
                        | Behavior::DrawsItsListWithCountsUnlikeItsRecords
                        | Behavior::CountsUnreadInAToneItDoesNotDeclare => {
                            vec![
                                RoleClaim::new("test:thing", [])
                                    .with_page("Things")
                                    .with_page_draws(&["ticket"]),
                            ]
                        }
                        Behavior::DeclaresAPageWithABlankName => {
                            vec![RoleClaim::new("test:thing", []).with_page(" ")]
                        }
                        Behavior::DrawsStepsOnItsKeys
                        | Behavior::DrawsAStepOnAKeyItsPageLacks
                        | Behavior::DrawsStepsOfAWindowPastItsWhole
                        | Behavior::DrawsAPassWithoutALabel
                        | Behavior::DrawsATimelineOnATab
                        | Behavior::DrawsATimelineGoingBackOnATab
                        | Behavior::DrawsATimelineFocusedPastItsEntries
                        | Behavior::DrawsATimelineWithAnUnnamedChange
                        | Behavior::DrawsATimelineEndingPastItsTotal
                        | Behavior::DrawsValuesByStep
                        | Behavior::DrawsAValueWrittenBetweenItsColumns
                        | Behavior::DrawsAPictureOnATab
                        | Behavior::DrawsAPictureWithAMarkPastItsWidth
                        | Behavior::DrawsAPictureWithABlankLabel
                        | Behavior::DrawsAPictureMarkedOnAKeyThePageLacks
                        | Behavior::DrawsAPictureWithARadiusOnAnEllipse
                        | Behavior::DrawsAPictureNamingAnItemOfNoKind
                        | Behavior::DrawsAModelDialog
                        | Behavior::DrawsAModelDialogOfNoWords
                        | Behavior::DrawsAModelMarkCallingOffItsKeys
                        | Behavior::DrawsChipAndSpanCells
                        | Behavior::DrawsAGoneChipThatOpens
                        | Behavior::DrawsAChipOnAKeyThePageLacks
                        | Behavior::DrawsASpanWithPiecesOutOfOrder
                        | Behavior::DrawsAStateCellWithBlankBelow
                        | Behavior::DrawsAWayIn
                        | Behavior::DrawsAWayInInAZone
                        | Behavior::DrawsAWayInInAZoneNobodyKnows
                        | Behavior::DrawsAPanelInAPanel
                        | Behavior::DrawsARowOpeningAKeyThePageLacks
                        | Behavior::DrawsAFormOnATab
                        | Behavior::DrawsAFormWithFieldsNamedAlike
                        | Behavior::DrawsAFormWithAChoiceOffItsOptions
                        | Behavior::DrawsAFormSavingAnUndeclaredAction
                        | Behavior::DrawsAFormNamedAlikeWhereItsRailLeads
                        | Behavior::DrawsAFormTestedByAQueuedAction
                        | Behavior::DrawsASecretSavedByAQueuedAction
                        | Behavior::DrawsARecoveryForm
                        | Behavior::DrawsARecoveryFormAfterAKeyThePageLacks
                        | Behavior::OffersADirectOnlyActionQueued
                        | Behavior::DrawsADirectOnlyFormOnItsDetail
                        | Behavior::DeclaresADirectOnlyCheck
                        | Behavior::DrawsALooseFileField
                        | Behavior::DrawsALooseFileFieldOfNoPath
                        | Behavior::DrawsALooseFileFieldSavedByAQueuedAction
                        | Behavior::DrawsAFormWithProposal
                        | Behavior::DrawsAFormWithProposedWithoutProposal
                        | Behavior::DrawsAFormWithProposalDismissingUnknownKey
                        | Behavior::DrawsACallTree
                        | Behavior::DrawsACallTreeMarkingNoRow
                        | Behavior::DrawsACallTreeWhoseBranchMarksARow
                        | Behavior::DrawsACallTreeWhoseBranchRepeatsAKey
                        | Behavior::DrawsACallTreeWhoseBranchIsEmpty
                        | Behavior::DrawsACallTreeItReadsNoBranchOf
                        | Behavior::DrawsACallTreeWithBlankBelow
                        | Behavior::DrawsACallTreeWithBelowOnALine => {
                            vec![
                                RoleClaim::new("test:thing", [])
                                    .with_page_state_keys("Things", &["tab"]),
                            ]
                        }
                        Behavior::DrawsAFormNamedAlikeOnARailRowsTab => {
                            vec![
                                RoleClaim::new("test:thing", [])
                                    .with_page_state_keys("Things", &["tab", "scope"]),
                            ]
                        }
                        Behavior::DrawsASearchFieldOnItsKeys
                        | Behavior::DrawsASearchFieldOnAKeyItsPageLacks
                        | Behavior::DrawsASearchFieldOnItsSearchKey
                        | Behavior::DrawsASearchFieldWithTwoDefaults => {
                            vec![
                                RoleClaim::new("test:thing", [])
                                    .with_page_state_keys("Things", &["q", "in"]),
                            ]
                        }
                        Behavior::DrawsAFileListOnATab
                        | Behavior::DrawsAFileListWithABlankPath
                        | Behavior::DrawsAFileListKeyedTwice
                        | Behavior::DrawsAFileListWithABlankKey
                        | Behavior::DrawsAFileListPickedByAKeyThePageLacks
                        | Behavior::DrawsAShortFileListOpeningAKeyThePageLacks
                        | Behavior::DrawsAFileListFollowingAFileItLacks
                        | Behavior::DrawsAFileListCutAtWhatItSent
                        | Behavior::DrawsAFileListOfAWindowBackwards
                        | Behavior::DrawsAFileListNamingAnItemOfNoKind => {
                            vec![
                                RoleClaim::new("test:thing", [])
                                    .with_page_state_keys("Things", &["tab", "file"]),
                            ]
                        }
                        Behavior::ClaimsAnotherAdaptersCustomRole => {
                            vec![RoleClaim::new("other-adapter:thing", [])]
                        }
                        _ => Vec::new(),
                    }
                },
                // Declares no write ops, so the battery probes `comment` and
                // expects a refusal -- except where the behavior needs otherwise.
                write_ops: match self.behavior {
                    Behavior::UnknownWriteOpId => vec!["Comment".into()],
                    Behavior::DeclaresAWriteOp
                    | Behavior::WriteOpsWithoutCapability
                    | Behavior::GivesAReasonForADeclaredWrite => vec!["comment".into()],
                    Behavior::DeclaresTransition => vec!["transition".into()],
                    Behavior::EditsTickets
                    | Behavior::EditsTicketsAnsweringNone
                    | Behavior::EditsTicketsWithAFaultyField
                    | Behavior::EditsTicketsAcceptingAnEmptyEdit
                    | Behavior::EditsTicketsAcceptingAnUnlistedField
                    | Behavior::EditsTicketsAcceptingAReadOnlyField
                    | Behavior::EditsTicketsWithoutOptions
                    | Behavior::EditsTicketsRefusingAnUnlistedFieldVaguely => {
                        vec!["edit_ticket".into()]
                    }
                    Behavior::DeclaresASourceAction
                    | Behavior::PerformsAnUndeclaredSourceAction
                    | Behavior::SourceActionOpWithoutActions
                    | Behavior::RepeatsASourceAction
                    | Behavior::DrawsAFormOnATab
                    | Behavior::DrawsAFormWithFieldsNamedAlike
                    | Behavior::DrawsAFormWithAChoiceOffItsOptions
                    | Behavior::DrawsAFormSavingAnUndeclaredAction
                    | Behavior::DrawsAFormNamedAlikeWhereItsRailLeads
                    | Behavior::DrawsAFormNamedAlikeOnARailRowsTab
                    | Behavior::DrawsAFormTestedByAQueuedAction
                    | Behavior::DrawsASecretSavedByAQueuedAction
                    | Behavior::DrawsARecoveryForm
                    | Behavior::DrawsARecoveryFormAfterAKeyThePageLacks
                    | Behavior::OffersADirectOnlyActionQueued
                    | Behavior::DrawsADirectOnlyFormOnItsDetail
                    | Behavior::DeclaresADirectOnlyCheck
                    | Behavior::DrawsALooseFileField
                    | Behavior::DrawsALooseFileFieldOfNoPath
                    | Behavior::DrawsALooseFileFieldSavedByAQueuedAction
                    | Behavior::DrawsAFormWithProposal
                    | Behavior::DrawsAFormWithProposedWithoutProposal
                    | Behavior::DrawsAFormWithProposalDismissingUnknownKey
                    | Behavior::ComparesReadOfAnActionItDoesNotDeclare
                    | Behavior::ComparesReadOfOneActionTwice
                    | Behavior::ComparesASave
                    | Behavior::ComparesOneFieldOfASave
                    | Behavior::ComparesNoFieldOfASave
                    | Behavior::DeclaresADirectActionItDoesNotPerform
                    | Behavior::PerformsAnUndeclaredDirectAction => {
                        vec!["source_action".into()]
                    }
                    // Something to write, so the capability clause passes and
                    // clause 11 is the one this fails.
                    Behavior::SourceActionsWithoutTheOp => vec!["comment".into()],
                    _ => Vec::new(),
                },
                source_actions: match self.behavior {
                    Behavior::DeclaresASourceAction
                    | Behavior::PerformsAnUndeclaredSourceAction
                    | Behavior::DeclaresADirectActionItDoesNotPerform
                    | Behavior::PerformsAnUndeclaredDirectAction
                    | Behavior::ComparesReadOfAnActionItDoesNotDeclare
                    | Behavior::ComparesReadOfOneActionTwice
                    | Behavior::SourceActionsWithoutTheOp => vec!["add_label".into()],
                    Behavior::RepeatsASourceAction => vec!["add_label".into(), "add_label".into()],
                    Behavior::ComparesASave
                    | Behavior::ComparesOneFieldOfASave
                    | Behavior::ComparesNoFieldOfASave => vec!["save_thing".into()],
                    Behavior::DrawsAFormOnATab
                    | Behavior::DrawsAFormWithProposal
                    | Behavior::DrawsAFormWithProposedWithoutProposal
                    | Behavior::DrawsAFormWithProposalDismissingUnknownKey
                    | Behavior::DrawsAFormWithFieldsNamedAlike
                    | Behavior::DrawsAFormWithAChoiceOffItsOptions
                    | Behavior::DrawsAFormSavingAnUndeclaredAction
                    | Behavior::DrawsAFormNamedAlikeWhereItsRailLeads
                    | Behavior::DrawsAFormNamedAlikeOnARailRowsTab
                    | Behavior::DrawsAFormTestedByAQueuedAction
                    | Behavior::DrawsASecretSavedByAQueuedAction
                    | Behavior::DrawsARecoveryForm
                    | Behavior::DrawsARecoveryFormAfterAKeyThePageLacks
                    | Behavior::OffersADirectOnlyActionQueued
                    | Behavior::DrawsADirectOnlyFormOnItsDetail
                    | Behavior::DeclaresADirectOnlyCheck
                    | Behavior::DrawsALooseFileField
                    | Behavior::DrawsALooseFileFieldOfNoPath
                    | Behavior::DrawsALooseFileFieldSavedByAQueuedAction => {
                        vec!["save_thing".into(), "check_thing".into()]
                    }
                    _ => Vec::new(),
                },
                compares_read: match self.behavior {
                    Behavior::DeclaresASourceAction => vec!["add_label".into()],
                    Behavior::ComparesReadOfAnActionItDoesNotDeclare => {
                        vec!["ship_label".into()]
                    }
                    Behavior::ComparesReadOfOneActionTwice => {
                        vec!["add_label".into(), "add_label".into()]
                    }
                    Behavior::ComparesASave
                    | Behavior::ComparesOneFieldOfASave
                    | Behavior::ComparesNoFieldOfASave => vec!["save_thing".into()],
                    _ => Vec::new(),
                },
                direct_actions: match self.behavior {
                    Behavior::DrawsAFormOnATab
                    | Behavior::DrawsAFormWithProposal
                    | Behavior::DrawsAFormWithProposedWithoutProposal
                    | Behavior::DrawsAFormWithProposalDismissingUnknownKey
                    | Behavior::DrawsAFormWithFieldsNamedAlike
                    | Behavior::DrawsAFormWithAChoiceOffItsOptions
                    | Behavior::DrawsAFormSavingAnUndeclaredAction
                    | Behavior::DrawsAFormNamedAlikeWhereItsRailLeads
                    | Behavior::DrawsAFormNamedAlikeOnARailRowsTab
                    | Behavior::DrawsAFormTestedByAQueuedAction => {
                        // A save that changes the form's secret is sent
                        // directly (#2875).
                        vec![
                            crate::direct::DirectDecl::new("save_thing"),
                            crate::direct::DirectDecl::new("check_thing").checking(),
                        ]
                    }
                    Behavior::DrawsASecretSavedByAQueuedAction
                    | Behavior::DrawsALooseFileFieldSavedByAQueuedAction => {
                        vec![crate::direct::DirectDecl::new("check_thing").checking()]
                    }
                    Behavior::DeclaresADirectActionItDoesNotPerform => {
                        vec![crate::direct::DirectDecl::new("ship_label")]
                    }
                    // A *Save* declared direct only (#2882), and a check too
                    // where that is the fault.
                    Behavior::DrawsARecoveryForm
                    | Behavior::DrawsARecoveryFormAfterAKeyThePageLacks
                    | Behavior::OffersADirectOnlyActionQueued
                    | Behavior::DrawsADirectOnlyFormOnItsDetail
                    | Behavior::DrawsALooseFileField
                    | Behavior::DrawsALooseFileFieldOfNoPath => vec![
                        crate::direct::DirectDecl::new("save_thing").only(),
                        crate::direct::DirectDecl::new("check_thing").checking(),
                    ],
                    Behavior::DeclaresADirectOnlyCheck => vec![
                        crate::direct::DirectDecl::new("save_thing").only(),
                        crate::direct::DirectDecl::new("check_thing")
                            .checking()
                            .only(),
                    ],
                    _ => Vec::new(),
                },
                clone_from: match self.behavior {
                    Behavior::ClonesWithoutACodeHostClaim => {
                        vec![crate::clone_urls::CloneFrom::BaseUrl]
                    }
                    _ => Vec::new(),
                },
                url_forms: Vec::new(),
                mirror_listings: Vec::new(),
                web_sign_in: None,
                web_links: None,
                tree_shape: None,
                tree_sections: None,
                held_shape: None,
                credential_spelling: match self.behavior {
                    Behavior::SpellsItsTokenInTheQuery => {
                        Some(crate::credential::Spelling::Query("api_key".into()))
                    }
                    Behavior::SpellsItsTokenAsUserAgent => {
                        Some(crate::credential::Spelling::Header("User-Agent".into()))
                    }
                    _ => None,
                },
                undeclared_reasons: match self.behavior {
                    Behavior::GivesAReasonForComment | Behavior::AnswersAnotherReason => [(
                        "comment".to_owned(),
                        "Add an account to comment.".to_owned(),
                    )]
                    .into(),
                    Behavior::GivesAReasonForADeclaredWrite => {
                        [("comment".to_owned(), "No.".to_owned())].into()
                    }
                    _ => Default::default(),
                },
                code_pages: None,
                by_hand_by_default: false,
                search_aliases: match self.behavior {
                    Behavior::MalformedSearchAlias => vec!["In:Tickets".into()],
                    Behavior::DeclaresASearchAlias => vec!["te".into(), "tickets".into()],
                    _ => Vec::new(),
                },
                passwords: None,
                entity_kinds: {
                    let kind = |id: &str, label: &str, monogram: &str| KindInfo {
                        id: id.to_owned(),
                        label: label.to_owned(),
                        plural: format!("{label}s"),
                        monogram: monogram.to_owned(),
                        full_sync_exhaustive: true,
                        refreshes: !matches!(
                            self.behavior,
                            Behavior::DeclaresRefreshForNoKind
                                | Behavior::RefreshesAKindDeclaredNotRefreshed
                        ),
                        title_stays_in_mirror: false,
                        searchable: true,
                    };

                    let mut kinds = vec![kind("ticket", "Ticket", "TE")];
                    // The second kind exists only for the tolerance case, and
                    // only in `entity_kinds`: clause 1 wants a declared kind
                    // to be one the adapter emits, and nothing anywhere wants
                    // it to be one the adapter's corpus happens to contain.
                    // Kinds a role claim names (#1193), declared and never
                    // emitted: the claim is checked on the descriptor, and
                    // clause 6 tolerates paths of a kind the corpus lacks.
                    match self.behavior {
                        Behavior::ClaimsCi | Behavior::ClaimsCiWithoutRunLog => {
                            kinds.push(kind("pipeline", "Pipeline", "PI"));
                            kinds.push(kind("run", "Run", "RU"));
                        }
                        Behavior::ClaimsWikiWithoutParent => kinds.push(kind("page", "Page", "PG")),
                        Behavior::ClaimsMonitoringWithoutState => {
                            kinds.push(kind("monitor", "Monitor", "MO"));
                        }
                        _ => {}
                    }
                    if self.behavior == Behavior::WrongPathsForAKindTheCorpusNeverPopulates {
                        kinds.push(kind("gadget", "Gadget", "GA"));
                    }
                    kinds
                },
                config_schema: serde_json::json!({ "type": "object", "properties": {} }),
                // The conforming adapter declares a status and an assignee,
                // and its items carry a status and an explicit `null`
                // assignee -- so the happy path exercises both halves of the
                // clause: a path that lands, and a source saying "nothing
                // here", which is what keeps this safe to run against a live
                // instance whose issues are unassigned.
                payload_paths: {
                    use crate::ParentPath;
                    use crate::{KindPaths, ListPath, PayloadPath, StatePath, StateValue, Tone};
                    let parent = |kind: &str, at: &[&str], name: &str| ParentPath {
                        kind: kind.to_owned(),
                        at: PayloadPath::of(at.iter().copied()),
                        names: vec![PayloadPath::of([name])],
                        key: Vec::new(),
                    };
                    // The conforming adapter's tickets sit under an epic, a
                    // ticket itself -- so its parent kind is one it emits.
                    let state = |at: &[&str], value: &str| {
                        vec![StatePath {
                            at: PayloadPath::of(at.iter().copied()),
                            open: false,
                            text_at: None,
                            values: vec![StateValue::of(value, Tone::Info)],
                        }]
                    };
                    let ticket = |status: PayloadPath| KindPaths {
                        kind: "ticket".to_owned(),
                        status_name: vec![status],
                        assignee: vec![PayloadPath::of(["fields", "assignee", "name"])],
                        parent: vec![parent("ticket", &["fields", "epic"], "key")],
                        state: state(&["fields", "status", "name"], "In Progress"),
                        ..KindPaths::default()
                    };
                    let good = ticket(PayloadPath::of(["fields", "status", "name"]));
                    // Every path the ticket-system role needs (#1193), each
                    // landing on the records below; `priority` only if asked.
                    let ticket_system = |priority: bool| KindPaths {
                        priority: if priority {
                            vec![PayloadPath::of(["fields", "priority", "name"])]
                        } else {
                            vec![]
                        },
                        issue_type: vec![PayloadPath::of(["fields", "issuetype", "name"])],
                        labels: vec![ListPath {
                            at: PayloadPath::of(["labels"]),
                            entry: PayloadPath::default(),
                        }],
                        project_key: vec![PayloadPath::of(["fields", "project", "key"])],
                        ..good.clone()
                    };
                    match self.behavior {
                        Behavior::PayloadPathsForAKindItDoesNotEmit => vec![KindPaths {
                            kind: "gadget".to_owned(),
                            ..good
                        }],
                        Behavior::PayloadPathsForOneKindTwice => {
                            vec![good.clone(), good]
                        }
                        Behavior::MisspelledPayloadPath => {
                            vec![ticket(PayloadPath::of(["fields", "status", "nam"]))]
                        }
                        Behavior::MisspelledPayloadPathAtTheRoot => {
                            vec![ticket(PayloadPath::of(["fieldz", "status", "name"]))]
                        }
                        Behavior::PayloadPathOntoAnObject => {
                            vec![ticket(PayloadPath::of(["fields", "status"]))]
                        }
                        Behavior::EditorNameOnATicket => vec![KindPaths {
                            editor_name: vec![PayloadPath::of(["fields", "status", "name"])],
                            ..good
                        }],
                        Behavior::LeavesWithAParentItDoesNotDeclare => vec![KindPaths {
                            leaves_with_parent: true,
                            parent: Vec::new(),
                            ..good
                        }],
                        Behavior::ReadsAToneItDoesNotDraw => vec![KindPaths {
                            unread: vec![crate::Tone::Warn],
                            ..good
                        }],
                        Behavior::OpensItsTicketsOnItsPage
                        | Behavior::OpensItsTicketsWhereItAnswersNoPage => vec![KindPaths {
                            opens_at: Some(crate::page::OpensAt {
                                page: "test:thing".to_owned(),
                                path: "ticket/{key}".to_owned(),
                                ..crate::page::OpensAt::default()
                            }),
                            ..good
                        }],
                        Behavior::OpensItsTicketsAtAPathWithoutTheKey => vec![KindPaths {
                            opens_at: Some(crate::page::OpensAt {
                                page: "test:thing".to_owned(),
                                path: "ticket".to_owned(),
                                ..crate::page::OpensAt::default()
                            }),
                            ..good
                        }],
                        Behavior::EditorNameOntoAnObject => vec![KindPaths {
                            editor_name: vec![PayloadPath::of(["fields", "status"])],
                            ..good
                        }],
                        Behavior::MisspelledReviewerEntry => vec![KindPaths {
                            reviewers: vec![ListPath {
                                at: PayloadPath::of(["reviewers"]),
                                entry: PayloadPath::of(["user"]),
                            }],
                            ..good
                        }],
                        // Every path here is wrong in a way the corpus would
                        // catch on a populated kind -- the status is
                        // misspelled at the root, the assignee names a key
                        // `fields` does not have -- and none of it is asked,
                        // because no item is of this kind.
                        Behavior::WrongPathsForAKindTheCorpusNeverPopulates => vec![
                            good,
                            KindPaths {
                                kind: "gadget".to_owned(),
                                status_name: vec![PayloadPath::of(["fieldz", "status", "name"])],
                                assignee: vec![PayloadPath::of(["fields", "assignerr"])],
                                ..KindPaths::default()
                            },
                        ],
                        // Two spellings of one field, in the shape a candidate
                        // list exists for. The first lands on every item; the
                        // second names a key `fields.status` does not have.
                        Behavior::ASecondCandidateNoItemResolves => vec![KindPaths {
                            status_name: vec![
                                PayloadPath::of(["fields", "status", "name"]),
                                PayloadPath::of(["fields", "status", "nam"]),
                            ],
                            ..good
                        }],
                        Behavior::ParentOfAKindItDoesNotEmit => vec![KindPaths {
                            parent: vec![parent("epic", &["fields", "epic"], "key")],
                            ..good
                        }],
                        Behavior::ParentAtOntoAString => vec![KindPaths {
                            parent: vec![parent("ticket", &["fields", "status", "name"], "key")],
                            ..good
                        }],
                        Behavior::ParentAtOntoAnArrayOfStrings => vec![KindPaths {
                            parent: vec![parent("ticket", &["labels"], "key")],
                            ..good
                        }],
                        Behavior::MisspelledParentAt => vec![KindPaths {
                            parent: vec![parent("ticket", &["fields", "epicc"], "key")],
                            ..good
                        }],
                        Behavior::MisspelledParentName => vec![KindPaths {
                            parent: vec![parent("ticket", &["fields", "epic"], "kee")],
                            ..good
                        }],
                        Behavior::ASecondParentNameNoRecordCarries => vec![KindPaths {
                            parent: vec![ParentPath {
                                names: vec![PayloadPath::of(["key"]), PayloadPath::of(["kee"])],
                                ..parent("ticket", &["fields", "epic"], "key")
                            }],
                            ..good
                        }],
                        Behavior::StateNoItemResolves => vec![KindPaths {
                            state: state(&["fields", "status", "name"], "Done"),
                            ..good
                        }],
                        Behavior::StateOntoAnObject => vec![KindPaths {
                            state: state(&["fields", "status"], "In Progress"),
                            ..good
                        }],
                        Behavior::FrameWithoutPipeline => vec![KindPaths {
                            frame: Some(knobas_spi_types::payload::Frame::Run),
                            ..good
                        }],
                        Behavior::PipelineWithoutName => vec![KindPaths {
                            frame: Some(knobas_spi_types::payload::Frame::Pipeline),
                            pipeline: vec![PayloadPath::of(["key"])],
                            ..good
                        }],
                        Behavior::StartedThatIsNoInstant => vec![KindPaths {
                            frame: Some(knobas_spi_types::payload::Frame::Run),
                            pipeline: vec![PayloadPath::of(["key"])],
                            started: vec![PayloadPath::of(["key"])],
                            ..good
                        }],
                        Behavior::TriggerAtAMissingKey => vec![KindPaths {
                            trigger: vec![knobas_spi_types::payload::TriggerPath {
                                at: PayloadPath::of(["triggerd"]),
                                values: vec![knobas_spi_types::payload::TriggerValue::of(
                                    "vcs",
                                    knobas_spi_types::payload::Trigger::Change,
                                )],
                            }],
                            ..good
                        }],
                        Behavior::StartedByAtAMissingKey => vec![KindPaths {
                            started_by: vec![PayloadPath::of(["startedBy"])],
                            ..good
                        }],
                        Behavior::StartedByOnRunsNobodyStarted => vec![KindPaths {
                            started_by: vec![PayloadPath::of(["startedBy"])],
                            trigger: vec![knobas_spi_types::payload::TriggerPath {
                                at: PayloadPath::of(["fields", "status", "name"]),
                                values: vec![knobas_spi_types::payload::TriggerValue::of(
                                    "In Progress",
                                    knobas_spi_types::payload::Trigger::Change,
                                )],
                            }],
                            ..good
                        }],
                        Behavior::StartedByOnRunsAPersonStarted => vec![KindPaths {
                            started_by: vec![PayloadPath::of(["startedBy"])],
                            trigger: vec![knobas_spi_types::payload::TriggerPath {
                                at: PayloadPath::of(["fields", "status", "name"]),
                                values: vec![knobas_spi_types::payload::TriggerValue::of(
                                    "In Progress",
                                    knobas_spi_types::payload::Trigger::Person,
                                )],
                            }],
                            ..good
                        }],
                        Behavior::ResponseTimeWithAFraction => vec![KindPaths {
                            response_time: vec![PayloadPath::of(["response_time_ms"])],
                            ..good
                        }],
                        Behavior::ResponseTimeThatIsNoNumber => vec![KindPaths {
                            response_time: vec![PayloadPath::of(["key"])],
                            ..good
                        }],
                        Behavior::BaseAtAMissingKey => vec![KindPaths {
                            base: vec![PayloadPath::of(["bse"])],
                            ..good
                        }],
                        Behavior::SavedViewWithoutQuery => vec![KindPaths {
                            frame: Some(knobas_spi_types::payload::Frame::SavedView),
                            ..good
                        }],
                        Behavior::SavedViewWithItsPaths => vec![KindPaths {
                            frame: Some(knobas_spi_types::payload::Frame::SavedView),
                            source_query: vec![PayloadPath::of(["key"])],
                            board_type: vec![PayloadPath::of(["fields", "issuetype", "name"])],
                            sub_query: vec![PayloadPath::of(["fields", "project", "key"])],
                            sprint: vec![PayloadPath::of(["fields", "epic"])],
                            view_kind: vec![PayloadPath::of(["fields", "issuetype", "name"])],
                            view_id: vec![PayloadPath::of(["key"])],
                            view_query: vec![PayloadPath::of(["key"])],
                            view_columns: vec![PayloadPath::of(["labels"])],
                            view_keys: vec![knobas_spi_types::payload::ListPath {
                                at: PayloadPath::of(["labels"]),
                                entry: PayloadPath::default(),
                            }],
                            ..good
                        }],
                        Behavior::SavedViewNamingNoProjectsKey => vec![KindPaths {
                            frame: Some(knobas_spi_types::payload::Frame::SavedView),
                            source_query: vec![PayloadPath::of(["key"])],
                            config_projects: Some("projets".into()),
                            ..good
                        }],
                        Behavior::SavedViewPathOnNonSavedView => vec![KindPaths {
                            view_kind: vec![PayloadPath::of(["key"])],
                            ..good
                        }],
                        Behavior::SavedViewColumnsNotAList => vec![KindPaths {
                            frame: Some(knobas_spi_types::payload::Frame::SavedView),
                            source_query: vec![PayloadPath::of(["key"])],
                            view_columns: vec![PayloadPath::of(["key"])],
                            ..good
                        }],
                        Behavior::SprintThatIsNoObject => vec![KindPaths {
                            sprint: vec![PayloadPath::of(["key"])],
                            ..good
                        }],
                        Behavior::AttachmentsThatAreNoList => vec![KindPaths {
                            attachments: vec![knobas_spi_types::payload::AttachmentPath {
                                at: PayloadPath::of(["key"]),
                                ..Default::default()
                            }],
                            ..good
                        }],
                        Behavior::CommentsThatAreNoList => vec![KindPaths {
                            comments: vec![knobas_spi_types::payload::CommentPath {
                                at: PayloadPath::of(["key"]),
                                ..Default::default()
                            }],
                            ..good
                        }],
                        Behavior::MentionsThatAreNoList => vec![KindPaths {
                            mentions: vec![knobas_spi_types::payload::ListPath {
                                at: PayloadPath::of(["key"]),
                                entry: PayloadPath::default(),
                            }],
                            ..good
                        }],
                        Behavior::LinksThatAreNoList => vec![KindPaths {
                            links: vec![knobas_spi_types::payload::LinkPath {
                                at: PayloadPath::of(["key"]),
                                ..Default::default()
                            }],
                            ..good
                        }],
                        Behavior::AddressAtAMissingKey => vec![KindPaths {
                            address: vec![PayloadPath::of(["adress"])],
                            ..good
                        }],
                        Behavior::StatusTextThatIsNoText => vec![KindPaths {
                            status_text: vec![PayloadPath::of(["labels"])],
                            ..good
                        }],
                        Behavior::ParentKeyAtAMissingKey => vec![KindPaths {
                            parent: vec![ParentPath {
                                key: vec![PayloadPath::of(["kee"])],
                                ..parent("ticket", &["fields", "epic"], "key")
                            }],
                            ..good
                        }],
                        Behavior::AgentAtAMissingKey => vec![KindPaths {
                            agent: vec![PayloadPath::of(["agnt"])],
                            ..good
                        }],
                        Behavior::CurrentStepOnRunsNotInFlight => vec![KindPaths {
                            current_step: vec![PayloadPath::of(["stage"])],
                            started: vec![PayloadPath::of(["started"])],
                            finished: vec![PayloadPath::of(["finished"])],
                            ..good
                        }],
                        Behavior::CurrentStepOnRunsInFlight => vec![KindPaths {
                            current_step: vec![PayloadPath::of(["stage"])],
                            started: vec![PayloadPath::of(["started"])],
                            finished: vec![PayloadPath::of(["finished"])],
                            ..good
                        }],
                        Behavior::TestCountsOnRunsWithoutTests => vec![KindPaths {
                            tests_failed: vec![PayloadPath::of(["tests", "failed"])],
                            tests_passed: vec![PayloadPath::of(["tests", "passed"])],
                            tests_ignored: vec![PayloadPath::of(["tests", "ignored"])],
                            ..good
                        }],
                        Behavior::TestCountMissingFromASummary => vec![KindPaths {
                            tests_failed: vec![PayloadPath::of(["tests", "failed"])],
                            tests_passed: vec![PayloadPath::of(["tests", "pased"])],
                            ..good
                        }],
                        Behavior::ClaimsTicketSystem
                        | Behavior::ClaimsTicketSystemAndAnswersTheTransitionRead
                        | Behavior::AnswersFieldsWithoutEdit
                        | Behavior::EditsTickets
                        | Behavior::EditsTicketsAnsweringNone
                        | Behavior::EditsTicketsWithAFaultyField
                        | Behavior::EditsTicketsAcceptingAnEmptyEdit
                        | Behavior::EditsTicketsAcceptingAnUnlistedField
                        | Behavior::EditsTicketsAcceptingAReadOnlyField
                        | Behavior::EditsTicketsWithoutOptions
                        | Behavior::EditsTicketsRefusingAnUnlistedFieldVaguely => {
                            vec![ticket_system(true)]
                        }
                        Behavior::ClaimsTicketSystemWithoutPriority => vec![ticket_system(false)],
                        Behavior::ClaimsCi | Behavior::ClaimsCiWithoutRunLog => {
                            use knobas_spi_types::payload::Frame;
                            let at = |key: &str| vec![PayloadPath::of([key])];
                            vec![
                                good,
                                KindPaths {
                                    kind: "pipeline".to_owned(),
                                    frame: Some(Frame::Pipeline),
                                    name: at("name"),
                                    pipeline: at("id"),
                                    ..KindPaths::default()
                                },
                                KindPaths {
                                    kind: "run".to_owned(),
                                    frame: Some(Frame::Run),
                                    pipeline: at("pipeline"),
                                    state: state(&["status"], "SUCCESS"),
                                    number: at("number"),
                                    branch: at("branch"),
                                    started: at("started"),
                                    finished: at("finished"),
                                    ..KindPaths::default()
                                },
                            ]
                        }
                        Behavior::ClaimsWikiWithoutParent => vec![
                            good,
                            KindPaths {
                                kind: "page".to_owned(),
                                project_key: vec![PayloadPath::of(["space", "key"])],
                                ..KindPaths::default()
                            },
                        ],
                        Behavior::ClaimsMonitoringWithoutState => vec![
                            good,
                            KindPaths {
                                kind: "monitor".to_owned(),
                                monitor_type: vec![PayloadPath::of(["type"])],
                                ..KindPaths::default()
                            },
                        ],
                        _ => vec![good],
                    }
                },
            }
        }

        async fn test_connection(&self) -> Result<ConnectionInfo, SourceError> {
            // Only the healthy path: a faulted instance still classifies its
            // fault correctly, so this behavior fails clause 3's new
            // assertion and nothing else.
            if self.behavior == Behavior::FailsWhileHealthy && self.fault == Fault::None {
                return Err(SourceError::protocol("the server said no"));
            }
            match self.faulted(
                self.behavior == Behavior::MisclassifiesAuthOnConnect,
                self.behavior == Behavior::MisclassifiesReachOnConnect,
            ) {
                Some(err) => Err(err),
                None => Ok(ConnectionInfo {
                    account: Some("test".into()),
                    ..ConnectionInfo::default()
                }),
            }
        }

        async fn page_branch(
            &self,
            address: &crate::page::PageAddress,
            key: &str,
        ) -> Result<Option<Vec<crate::call_tree::CallRow>>, SourceError> {
            let (key_of, here) = match self.behavior {
                Behavior::DrawsACallTree => ("c/1", false),
                Behavior::DrawsACallTreeMarkingNoRow
                | Behavior::DrawsACallTreeWithBlankBelow
                | Behavior::DrawsACallTreeWithBelowOnALine => {
                    panic!("a tree the battery refuses is not read further")
                }
                Behavior::DrawsACallTreeWhoseBranchMarksARow => ("c/1", true),
                Behavior::DrawsACallTreeWhoseBranchRepeatsAKey => ("a", false),
                Behavior::DrawsACallTreeWhoseBranchIsEmpty => return Ok(Some(Vec::new())),
                _ => return Ok(None),
            };
            assert_eq!(
                (address.path.as_str(), key),
                ("", "c"),
                "the branch read of the unsent row"
            );
            Ok(Some(vec![crate::call_tree::CallRow {
                here,
                ..crate::call_tree::CallRow::of(key_of, call_chip("pack"))
            }]))
        }

        async fn page_view(
            &self,
            address: &crate::page::PageAddress,
        ) -> Result<Option<crate::view::SourceView>, SourceError> {
            if matches!(
                self.behavior,
                Behavior::DrawsACallTree
                    | Behavior::DrawsACallTreeMarkingNoRow
                    | Behavior::DrawsACallTreeWhoseBranchMarksARow
                    | Behavior::DrawsACallTreeWhoseBranchRepeatsAKey
                    | Behavior::DrawsACallTreeWhoseBranchIsEmpty
                    | Behavior::DrawsACallTreeItReadsNoBranchOf
                    | Behavior::DrawsACallTreeWithBlankBelow
                    | Behavior::DrawsACallTreeWithBelowOnALine
            ) && address.page == "test:thing"
                && address.path.is_empty()
            {
                let here = self.behavior != Behavior::DrawsACallTreeMarkingNoRow;
                let mut rows = vec![
                    crate::call_tree::CallRow {
                        here,
                        ..crate::call_tree::CallRow::of("b", call_chip("ship"))
                    },
                    crate::call_tree::CallRow {
                        unsent: Some(crate::call_tree::Unsent { count: Some(1) }),
                        ..crate::call_tree::CallRow::of("c", call_chip("bill"))
                    },
                ];
                if self.behavior == Behavior::DrawsACallTreeWithBelowOnALine {
                    rows.push(crate::call_tree::CallRow {
                        below: Some(crate::call_tree::CallState {
                            word: "1 failed under it".into(),
                            tone: crate::Tone::Err,
                        }),
                        ..crate::call_tree::CallRow::line("d", "No longer on the server")
                    });
                }
                let below = if self.behavior == Behavior::DrawsACallTreeWithBlankBelow {
                    Some(crate::call_tree::CallState {
                        word: "   ".into(),
                        tone: crate::Tone::Err,
                    })
                } else {
                    Some(crate::call_tree::CallState {
                        word: "1 failed under it".into(),
                        tone: crate::Tone::Err,
                    })
                };
                let top = crate::call_tree::CallRow {
                    below,
                    rows,
                    ..crate::call_tree::CallRow::of("a", call_chip("order"))
                };
                return Ok(Some(crate::view::SourceView::new(vec![
                    crate::view::ViewSection {
                        id: "page".into(),
                        title: "Things".into(),
                        count: None,
                        deferred: false,
                        blocks: vec![crate::view::Block::CallTree { rows: vec![top] }],
                    },
                ])));
            }
            if self.behavior == Behavior::DrawsTwoTablesNamingNoneBehindTheHost
                && address.page == "test:thing"
                && address.path.is_empty()
            {
                // As `knobas-wasm-host`'s `family::pages::page_view` refuses it.
                return Err(SourceError::protocol(
                    "test adapter: page view of \"\": two tables name no `id`: every table of a \
                     view but one names itself",
                ));
            }
            if matches!(
                self.behavior,
                Behavior::DrawsABulkAbleRowAction | Behavior::DrawsABulkAbleToolbarAction
            ) && address.page == "test:thing"
                && address.path.is_empty()
            {
                let pause = serde_json::json!({
                    "write_op": "source_action", "label": "Pause", "confirm": null,
                    "values": { "id": "pause" }, "bulk": true,
                });
                let table = serde_json::from_value::<crate::view::Block>(serde_json::json!({
                    "type": "table", "columns": [], "empty": "",
                    "rows": [{ "key": "one", "cells": [], "actions": [pause] }],
                }))
                .expect("a table");
                let mut view = crate::view::SourceView::new(vec![crate::view::ViewSection {
                    id: "page".into(),
                    title: "Things".into(),
                    count: None,
                    deferred: false,
                    blocks: vec![table],
                }]);
                if self.behavior == Behavior::DrawsABulkAbleToolbarAction {
                    view.actions = vec![serde_json::from_value(pause).expect("an action")];
                }
                return Ok(Some(view));
            }
            if matches!(
                self.behavior,
                Behavior::DrawsANoteNamingItsItems | Behavior::DrawsARowActionNamingItsItems
            ) && address.page == "test:thing"
                && address.path.is_empty()
            {
                let retry = serde_json::json!({
                    "write_op": "source_action", "label": "Retry all 2…", "confirm": null,
                    "values": { "id": "retry" }, "items": ["test:one", "test:two"],
                });
                let block = if self.behavior == Behavior::DrawsANoteNamingItsItems {
                    serde_json::json!({ "type": "note", "text": "Two failed.", "actions": [retry] })
                } else {
                    serde_json::json!({
                        "type": "table", "columns": [], "empty": "",
                        "rows": [{ "key": "one", "cells": [], "actions": [retry] }],
                    })
                };
                return Ok(Some(crate::view::SourceView::new(vec![
                    crate::view::ViewSection {
                        id: "page".into(),
                        title: "Things".into(),
                        count: None,
                        deferred: false,
                        blocks: vec![serde_json::from_value(block).expect("a block")],
                    },
                ])));
            }
            let two = match self.behavior {
                Behavior::DrawsTwoTablesNamedApart => Some("steps"),
                Behavior::DrawsTwoTablesNamingNone => Some(""),
                _ => None,
            };
            if let Some(id) = two
                && address.page == "test:thing"
                && address.path.is_empty()
            {
                let table = |id: &str| {
                    serde_json::from_value::<crate::view::Block>(serde_json::json!({
                        "type": "table", "id": id, "columns": [], "rows": [], "empty": "",
                    }))
                    .expect("a table")
                };
                return Ok(Some(crate::view::SourceView::new(vec![
                    crate::view::ViewSection {
                        id: "page".into(),
                        title: "Things".into(),
                        count: None,
                        deferred: false,
                        blocks: vec![crate::view::Block::SidePanel {
                            width: None,
                            panel: Box::new(table(id)),
                            main: Box::new(table("")),
                        }],
                    },
                ])));
            }
            let key = match self.behavior {
                Behavior::DrawsStepsOnItsKeys
                | Behavior::DrawsStepsOfAWindowPastItsWhole
                | Behavior::DrawsAPassWithoutALabel => Some("tab"),
                Behavior::DrawsAStepOnAKeyItsPageLacks => Some("at"),
                _ => None,
            };
            if let Some(key) = key
                && address.page == "test:thing"
                && address.path.is_empty()
            {
                let last = match self.behavior {
                    Behavior::DrawsStepsOfAWindowPastItsWhole => 29,
                    _ => 28,
                };
                let second = match self.behavior {
                    Behavior::DrawsAPassWithoutALabel => " ",
                    _ => "B02",
                };
                let steps = serde_json::from_value::<crate::view::Block>(serde_json::json!({
                    "type": "steps", "window": { "first": 27, "last": last, "total": 29 }, "steps": [
                        { "name": "Load", "tone": "ok", "tip": "Load", "state": { key: ["trace"] } },
                        { "name": "Weigh", "tone": "err", "tip": "Weigh", "passes": [
                            { "label": "B01", "tone": "ok", "state": { "tab": ["trace"] } },
                            { "label": second, "tone": "err", "tip": "Weigh failed" },
                        ] },
                    ],
                }))
                .expect("a steps block");
                return Ok(Some(crate::view::SourceView::new(vec![
                    crate::view::ViewSection {
                        id: "page".into(),
                        title: "Things".into(),
                        count: None,
                        deferred: false,
                        blocks: vec![crate::view::Block::Stack {
                            blocks: vec![steps],
                        }],
                    },
                ])));
            }
            let field = match self.behavior {
                Behavior::DrawsASearchFieldOnItsKeys => Some(("in", "customer")),
                Behavior::DrawsASearchFieldOnAKeyItsPageLacks => Some(("at", "customer")),
                Behavior::DrawsASearchFieldOnItsSearchKey => Some(("q", "customer")),
                Behavior::DrawsASearchFieldWithTwoDefaults => Some(("in", "")),
                _ => None,
            };
            if let Some((key, second)) = field
                && address.page == "test:thing"
                && address.path.is_empty()
            {
                // `""` stands for the second option's value left `null`.
                let second = (!second.is_empty()).then_some(second);
                let filters = serde_json::from_value::<crate::view::Block>(serde_json::json!({
                    "type": "filters",
                    "search": { "key": "q", "label": "Find an order", "field": {
                        "key": key, "label": "Search in", "options": [
                            { "label": "Order number", "value": null },
                            { "label": "Customer", "value": second },
                        ],
                    } },
                }))
                .expect("a filters block");
                return Ok(Some(crate::view::SourceView::new(vec![
                    crate::view::ViewSection {
                        id: "page".into(),
                        title: "Things".into(),
                        count: None,
                        deferred: false,
                        blocks: vec![crate::view::Block::Columns {
                            columns: vec![crate::view::Column {
                                width: None,
                                block: Box::new(filters),
                            }],
                        }],
                    },
                ])));
            }
            let written = match self.behavior {
                Behavior::DrawsValuesByStep => Some(4),
                Behavior::DrawsAValueWrittenBetweenItsColumns => Some(2),
                _ => None,
            };
            if let Some(entry) = written
                && address.page == "test:thing"
                && address.path.is_empty()
            {
                let values = serde_json::from_value(serde_json::json!({
                    "type": "values_by_step", "focus": 0, "stands": 4,
                    "columns": [
                        { "label": "Map", "tone": "ok", "first": 0, "last": 1, "state": { "tab": ["trace"] } },
                        { "label": "Send", "tone": "err", "first": 3, "last": 4 },
                    ],
                    "writes": [{
                        "name": "status", "entry": entry, "at": "2026-12-01T11:59:40.250Z",
                        "after": { "type": "text", "text": "sent" },
                    }],
                }))
                .expect("a values by step block");
                return Ok(Some(crate::view::SourceView::new(vec![
                    crate::view::ViewSection {
                        id: "page".into(),
                        title: "Things".into(),
                        count: None,
                        deferred: false,
                        blocks: vec![values],
                    },
                ])));
            }
            let second_file = match self.behavior {
                Behavior::DrawsAFileListOnATab => Some(("m-2", "Shipping/statusIn.json")),
                Behavior::DrawsAFileListWithABlankPath => Some(("m-2", " ")),
                Behavior::DrawsAFileListKeyedTwice => Some(("m-1", "Shipping/statusIn.json")),
                Behavior::DrawsAFileListWithABlankKey => Some((" ", "Shipping/statusIn.json")),
                Behavior::DrawsAFileListPickedByAKeyThePageLacks
                | Behavior::DrawsAShortFileListOpeningAKeyThePageLacks
                | Behavior::DrawsAFileListFollowingAFileItLacks
                | Behavior::DrawsAFileListCutAtWhatItSent
                | Behavior::DrawsAFileListOfAWindowBackwards
                | Behavior::DrawsAFileListNamingAnItemOfNoKind => {
                    Some(("m-2", "Shipping/statusIn.json"))
                }
                _ => None,
            };
            // The key *Overview*'s short list opens (#2847).
            let opens = if self.behavior == Behavior::DrawsAShortFileListOpeningAKeyThePageLacks {
                serde_json::json!({ "view": ["files"] })
            } else {
                serde_json::json!({ "tab": ["files"] })
            };
            // How many files the short list's source holds (#2869): past the
            // one it sends, in the conforming list.
            let total = if self.behavior == Behavior::DrawsAFileListCutAtWhatItSent {
                1
            } else {
                2
            };
            // Where the trace's entries the files come from begin (#2861).
            let first = match self.behavior {
                Behavior::DrawsAFileListOfAWindowBackwards => 4,
                _ => 2,
            };
            // The conforming list's second file follows its first (#2848).
            let follows = match self.behavior {
                Behavior::DrawsAFileListFollowingAFileItLacks => "m-9",
                _ => "m-1",
            };
            // The first names an item of a declared kind, which stands; the
            // second, where asked, one of a kind nobody declared (#2843).
            let second_item = (self.behavior == Behavior::DrawsAFileListNamingAnItemOfNoKind)
                .then(|| serde_json::json!({ "kind": "parcel", "key": "p-2" }));
            let pick = if self.behavior == Behavior::DrawsAFileListPickedByAKeyThePageLacks {
                "message"
            } else {
                "file"
            };
            if let Some((key, path)) = second_file
                && address.page == "test:thing"
                && address.path.is_empty()
            {
                let on_files = address
                    .state
                    .get("tab")
                    .is_some_and(|tab| tab == &["files"]);
                let blocks = if on_files {
                    serde_json::json!([{ "type": "file_list", "pick": pick,
                        "window": { "first": first, "last": 3, "total": 5 }, "files": [
                        { "file": { "key": "m-1", "path": "Shipping/desadvIn",
                                    "content_type": "application/xml", "size": 812, "unchanging": true,
                                    "item": { "kind": "ticket", "key": "1" } },
                          "line": "Map to DESADV" },
                        { "file": { "key": key, "path": path, "follows": follows, "item": second_item } },
                    ] }])
                } else {
                    serde_json::json!([{
                        "type": "page_head", "crumbs": [], "title": "A thing", "chip": null, "tone": null,
                        "sub": null, "facts": [], "actions": [],
                        "tabs": [
                            { "name": "Overview", "key": "tab", "value": null },
                            { "name": "Files", "key": "tab", "value": "files" },
                        ],
                    }, { "type": "file_list", "pick": pick, "opens": opens, "total": total, "files": [
                        { "file": { "key": "m-1", "path": "Shipping/desadvIn" } },
                    ] }])
                };
                let blocks =
                    serde_json::from_value::<Vec<crate::view::Block>>(blocks).expect("blocks");
                return Ok(Some(crate::view::SourceView::new(vec![
                    crate::view::ViewSection {
                        id: "page".into(),
                        title: "Things".into(),
                        count: None,
                        deferred: false,
                        blocks,
                    },
                ])));
            }
            // The form on *Settings* (#2872): its second field's id, its
            // choice's value and the action it saves by.
            let form = match self.behavior {
                Behavior::DrawsAFormOnATab => Some(("mode", "day", "save_thing")),
                Behavior::DrawsAFormWithProposal
                | Behavior::DrawsAFormWithProposedWithoutProposal
                | Behavior::DrawsAFormWithProposalDismissingUnknownKey => {
                    Some(("mode", "day", "save_thing"))
                }
                Behavior::DrawsAFormWithFieldsNamedAlike => Some(("name", "day", "save_thing")),
                Behavior::DrawsAFormWithAChoiceOffItsOptions => {
                    Some(("mode", "dusk", "save_thing"))
                }
                Behavior::DrawsAFormSavingAnUndeclaredAction => {
                    Some(("mode", "day", "store_thing"))
                }
                Behavior::DrawsAFormNamedAlikeWhereItsRailLeads
                | Behavior::DrawsAFormNamedAlikeOnARailRowsTab => {
                    Some(("name", "day", "save_thing"))
                }
                Behavior::DrawsAFormTestedByAQueuedAction
                | Behavior::DrawsASecretSavedByAQueuedAction
                | Behavior::DrawsARecoveryForm
                | Behavior::DrawsARecoveryFormAfterAKeyThePageLacks
                | Behavior::OffersADirectOnlyActionQueued
                | Behavior::DrawsADirectOnlyFormOnItsDetail
                | Behavior::DeclaresADirectOnlyCheck
                | Behavior::DrawsALooseFileField
                | Behavior::DrawsALooseFileFieldOfNoPath
                | Behavior::DrawsALooseFileFieldSavedByAQueuedAction => {
                    Some(("mode", "day", "save_thing"))
                }
                _ => None,
            };
            let test = if self.behavior == Behavior::DrawsAFormTestedByAQueuedAction {
                "save_thing"
            } else {
                "check_thing"
            };
            if let Some((second, value, save)) = form
                && address.page == "test:thing"
                && address.path.is_empty()
            {
                let on_settings = address
                    .state
                    .get("tab")
                    .is_some_and(|tab| tab == &["settings"])
                    && (self.behavior != Behavior::DrawsAFormNamedAlikeOnARailRowsTab
                        || address
                            .state
                            .get("scope")
                            .is_some_and(|scope| scope == &["a"]));
                let block = if on_settings {
                    let mut form = serde_json::json!({ "type": "form", "item": "test:1", "title": "A thing",
                        "fields": [
                            { "id": "name", "label": "Name", "kind": { "type": "text", "value": "One" } },
                            { "id": second, "label": "Mode", "kind": { "type": "choice", "value": value,
                              "options": [{ "value": "day", "label": "Day" }, { "value": "night", "label": "Night" }] } },
                            { "id": "code", "label": "Code", "kind": { "type": "secret", "set": true } },
                        ],
                        "save": { "id": save }, "test": { "id": test } });
                    // A loose-file field in place of the secret (#2883), its path
                    // blank where that is the fault.
                    let loose = match self.behavior {
                        Behavior::DrawsALooseFileField
                        | Behavior::DrawsALooseFileFieldSavedByAQueuedAction => {
                            Some("Shipping/ordersOut")
                        }
                        Behavior::DrawsALooseFileFieldOfNoPath => Some(""),
                        _ => None,
                    };
                    if let Some(path) = loose {
                        form["fields"][2] = serde_json::json!({ "id": "ordersOut", "label": "ordersOut",
                            "kind": { "type": "loose_file", "file": { "key": "1-m2", "path": path, "unchanging": true } } });
                    }
                    // A recovery's ask and address after (#2882).
                    let after = match self.behavior {
                        Behavior::DrawsARecoveryForm
                        | Behavior::DrawsALooseFileField
                        | Behavior::DrawsALooseFileFieldOfNoPath
                        | Behavior::OffersADirectOnlyActionQueued
                        | Behavior::DrawsADirectOnlyFormOnItsDetail
                        | Behavior::DeclaresADirectOnlyCheck => Some(serde_json::json!({})),
                        Behavior::DrawsARecoveryFormAfterAKeyThePageLacks => {
                            Some(serde_json::json!({ "step": ["2"] }))
                        }
                        _ => None,
                    };
                    if let Some(after) = after {
                        form["save"]["ask"] = "Save the thing".into();
                        form["after"] = after;
                    }
                    // A form's proposed values and proposal (#3019).
                    match self.behavior {
                        Behavior::DrawsAFormWithProposal => {
                            form["fields"][0]["kind"]["proposed"] = "Two".into();
                            form["fields"][1]["kind"]["proposed"] = "night".into();
                            form["proposal"] = serde_json::json!({
                                "from": "The values of version 1.",
                                "dismiss": { "tab": ["settings"] },
                                "unchanged_secrets": ["code"],
                            });
                        }
                        Behavior::DrawsAFormWithProposedWithoutProposal => {
                            form["fields"][0]["kind"]["proposed"] = "Two".into();
                        }
                        Behavior::DrawsAFormWithProposalDismissingUnknownKey => {
                            form["fields"][0]["kind"]["proposed"] = "Two".into();
                            form["proposal"] = serde_json::json!({
                                "from": "The values of version 1.",
                                "dismiss": { "version": ["1"] },
                            });
                        }
                        _ => {}
                    }
                    form
                } else {
                    // Where only the rail leads to the form, the head names
                    // no tab of it.
                    let tabs = if self.behavior == Behavior::DrawsAFormNamedAlikeWhereItsRailLeads {
                        serde_json::json!([{ "name": "Overview", "key": "tab", "value": null }])
                    } else {
                        serde_json::json!([
                            { "name": "Overview", "key": "tab", "value": null },
                            { "name": "Settings", "key": "tab", "value": "settings" },
                        ])
                    };
                    // A direct-only action on a button the shell queues (#2882).
                    let actions = if self.behavior == Behavior::OffersADirectOnlyActionQueued {
                        serde_json::json!([{ "write_op": "source_action", "label": "Save now", "fields": [],
                            "confirm": null, "values": { "id": "save_thing" } }])
                    } else {
                        serde_json::json!([])
                    };
                    serde_json::json!({
                        "type": "page_head", "crumbs": [], "title": "A thing", "chip": null, "tone": null,
                        "sub": null, "facts": [], "actions": actions, "tabs": tabs,
                    })
                };
                let block = serde_json::from_value::<crate::view::Block>(block).expect("a block");
                return Ok(Some(crate::view::SourceView::new(vec![
                    crate::view::ViewSection {
                        id: "page".into(),
                        title: "Things".into(),
                        count: None,
                        deferred: false,
                        blocks: vec![block],
                    },
                ])));
            }
            // A table's chip and span cells (#2941): the key the chip opens,
            // the path the gone chip names, and where the span's second piece
            // starts.
            let cells = match self.behavior {
                Behavior::DrawsChipAndSpanCells => {
                    Some(("tab", None, "2026-12-01T12:00:20Z", "1 failed under it"))
                }
                Behavior::DrawsAGoneChipThatOpens => Some((
                    "tab",
                    Some("transfer/1"),
                    "2026-12-01T12:00:20Z",
                    "1 failed under it",
                )),
                Behavior::DrawsAChipOnAKeyThePageLacks => {
                    Some(("view", None, "2026-12-01T12:00:20Z", "1 failed under it"))
                }
                Behavior::DrawsASpanWithPiecesOutOfOrder => {
                    Some(("tab", None, "2026-12-01T12:00:05Z", "1 failed under it"))
                }
                Behavior::DrawsAStateCellWithBlankBelow => {
                    Some(("tab", None, "2026-12-01T12:00:20Z", "   "))
                }
                _ => None,
            };
            if let Some((key, gone_path, second, below_word)) = cells
                && address.page == "test:thing"
                && address.path.is_empty()
            {
                let block = serde_json::json!({
                    "type": "table", "empty": "None.", "no_match": null,
                    "columns": [
                        { "label": "Called", "kind": "chip" },
                        { "label": "Ran", "kind": "span" },
                        { "label": "", "kind": "state" },
                    ],
                    "rows": [
                        { "key": "1", "cells": [
                            { "type": "chip", "context": "Inbound", "name": "Weigh", "count": 10,
                              "path": "transfer/1", "state": { key: ["trace"] } },
                            { "type": "span", "from": "2026-12-01T12:00:00Z", "to": "2026-12-01T12:00:30Z",
                              "pieces": [
                                  { "from": "2026-12-01T12:00:00Z", "to": "2026-12-01T12:00:10Z" },
                                  { "from": second, "to": "2026-12-01T12:00:30Z" },
                              ] },
                            { "type": "state", "word": "done", "tone": "ok",
                              "below": { "word": below_word, "tone": "err" } },
                        ] },
                        { "key": "2", "cells": [
                            { "type": "chip", "name": "Retired", "gone": true, "path": gone_path },
                            { "type": "span", "from": "2026-12-01T12:00:40Z", "to": null },
                            { "type": "state", "word": "done", "tone": "ok" },
                        ] },
                    ],
                });
                let block = serde_json::from_value::<crate::view::Block>(block).expect("a block");
                return Ok(Some(crate::view::SourceView::new(vec![
                    crate::view::ViewSection {
                        id: "page".into(),
                        title: "Things".into(),
                        count: None,
                        deferred: false,
                        blocks: vec![block],
                    },
                ])));
            }
            // An item's way in (#2972): the key its row opens, and whether its
            // panel holds a panel.
            let way_in = match self.behavior {
                Behavior::DrawsAWayIn
                | Behavior::DrawsAWayInInAZone
                | Behavior::DrawsAWayInInAZoneNobodyKnows => Some(("tab", false)),
                Behavior::DrawsAPanelInAPanel => Some(("tab", true)),
                Behavior::DrawsARowOpeningAKeyThePageLacks => Some(("view", false)),
                _ => None,
            };
            if let Some((key, nested)) = way_in
                && address.page == "test:thing"
                && address.path.is_empty()
            {
                let table = serde_json::json!({
                    "type": "table", "empty": "None.", "no_match": null,
                    "columns": [
                        { "label": "Began", "kind": "instant", "since": "2026-12-01T12:00:00Z" },
                        { "label": "Took", "kind": "length" },
                        { "label": "It called", "kind": "chip" },
                    ],
                    "rows": [{ "key": "1", "path": "thing/1", "state": { key: ["trace"] }, "tone": "err",
                        "cells": [
                            { "type": "instant", "at": "2026-12-01T12:00:00.040Z" },
                            { "type": "length", "ms": 18 },
                            { "type": "chips", "chips": [
                                { "context": "Inbound", "name": "Weigh", "path": "thing/2" },
                                { "context": "Channels", "name": "EDI out" },
                            ] },
                        ] }],
                });
                let inner = if nested {
                    serde_json::json!({ "type": "stack", "blocks": [table,
                        { "type": "panel", "heading": "Inner", "block": { "type": "note", "text": "x" } }] })
                } else {
                    table
                };
                let blocks = serde_json::json!([
                    { "type": "page_head", "crumbs": [], "title": "Thing 1", "chip": null, "tone": null,
                      "sub": null, "keys": [{ "name": "orderNo", "value": "4711" }] },
                    { "type": "lead", "text": "2 steps. No step reported a problem." },
                    { "type": "links", "links": [{ "label": "Step through it", "path": "thing/1",
                                                   "state": { "tab": ["trace"] } }] },
                    { "type": "panel", "heading": "The run, step by step",
                      "sub": "a row opens the step in the trace",
                      "link": { "label": "every write", "path": "thing/1", "state": { "tab": ["changes"] } },
                      "foot": "Both steps.", "block": inner },
                ]);
                let blocks =
                    serde_json::from_value::<Vec<crate::view::Block>>(blocks).expect("blocks");
                let zone = match self.behavior {
                    Behavior::DrawsAWayInInAZone => Some("Europe/Berlin".to_owned()),
                    Behavior::DrawsAWayInInAZoneNobodyKnows => Some("Europe/Berln".to_owned()),
                    _ => None,
                };
                return Ok(Some(crate::view::SourceView {
                    zone,
                    ..crate::view::SourceView::new(vec![crate::view::ViewSection {
                        id: "page".into(),
                        title: "Things".into(),
                        count: None,
                        deferred: false,
                        blocks,
                    }])
                }));
            }
            // The picture as a dialog (spec #2939, #2949): its words, and the
            // key its mark's chip opens.
            let dialog = match self.behavior {
                Behavior::DrawsAModelDialog => Some(("Model", "tab")),
                Behavior::DrawsAModelDialogOfNoWords => Some((" ", "tab")),
                Behavior::DrawsAModelMarkCallingOffItsKeys => Some(("Model", "view")),
                _ => None,
            };
            if let Some((words, key)) = dialog
                && address.page == "test:thing"
                && address.path.is_empty()
            {
                let block = serde_json::json!({ "type": "picture", "dialog": words,
                    "file": { "key": "model-1", "path": "Shipping/model", "content_type": "image/png",
                              "unchanging": true },
                    "marks": [{ "x": 0, "y": 0, "width": 96, "height": 48, "label": "1", "tone": "ok",
                                "tip": "Weigh, passed", "state": { "tab": ["trace"] },
                                "detail": {
                                    "facts": [{ "label": "Took", "value": "4 s", "tone": null }],
                                    "called": [{ "context": "Yard", "name": "Weigh boxes",
                                                 "path": "", "state": { key: ["trace"] } }],
                                } }] });
                let block = serde_json::from_value::<crate::view::Block>(block).expect("a block");
                return Ok(Some(crate::view::SourceView::new(vec![
                    crate::view::ViewSection {
                        id: "page".into(),
                        title: "Things".into(),
                        count: None,
                        deferred: false,
                        blocks: vec![block],
                    },
                ])));
            }
            // The picture's second mark (#2866): its left edge, its label
            // and the key it opens; and the item its loose file names. It is
            // a box with round corners, or an ellipse with the same radius.
            let shape = match self.behavior {
                Behavior::DrawsAPictureWithARadiusOnAnEllipse => "ellipse",
                _ => "box",
            };
            let picture = match self.behavior {
                Behavior::DrawsAPictureOnATab | Behavior::DrawsAPictureWithARadiusOnAnEllipse => {
                    Some((624, "2", "tab", "ticket"))
                }
                Behavior::DrawsAPictureWithAMarkPastItsWidth => Some((625, "2", "tab", "ticket")),
                Behavior::DrawsAPictureWithABlankLabel => Some((624, " ", "tab", "ticket")),
                Behavior::DrawsAPictureMarkedOnAKeyThePageLacks => {
                    Some((624, "2", "view", "ticket"))
                }
                Behavior::DrawsAPictureNamingAnItemOfNoKind => Some((624, "2", "tab", "parcel")),
                _ => None,
            };
            if let Some((x, label, key, kind)) = picture
                && address.page == "test:thing"
                && address.path.is_empty()
            {
                let on_diagram = address
                    .state
                    .get("tab")
                    .is_some_and(|tab| tab == &["diagram"]);
                let block = if on_diagram {
                    serde_json::json!({ "type": "picture", "width": 720, "height": 120,
                        "file": { "key": "model-1", "path": "Shipping/model", "content_type": "image/png",
                                  "unchanging": true, "item": { "kind": kind, "key": "1" } },
                        "marks": [
                            { "x": 0, "y": 0, "width": 96, "height": 48, "label": "1", "tone": "ok" },
                            { "x": x, "y": 72, "width": 96, "height": 48, "label": label, "tone": "err",
                              "shape": shape, "radius": 5, "count": 6, "state": { key: ["trace"] } },
                        ] })
                } else {
                    serde_json::json!({
                        "type": "page_head", "crumbs": [], "title": "A thing", "chip": null, "tone": null,
                        "sub": null, "facts": [], "actions": [],
                        "tabs": [
                            { "name": "Overview", "key": "tab", "value": null },
                            { "name": "Diagram", "key": "tab", "value": "diagram" },
                        ],
                    })
                };
                let block = serde_json::from_value::<crate::view::Block>(block).expect("a block");
                return Ok(Some(crate::view::SourceView::new(vec![
                    crate::view::ViewSection {
                        id: "page".into(),
                        title: "Things".into(),
                        count: None,
                        deferred: false,
                        blocks: vec![block],
                    },
                ])));
            }
            let heading = match self.behavior {
                Behavior::DrawsAProblem
                | Behavior::DrawsAProblemLinkWithNoWords
                | Behavior::DrawsAProblemLinkOnAKeyItsPageLacks => Some("Lift"),
                Behavior::DrawsAProblemWithABlankHeading => Some(" "),
                _ => None,
            };
            if let Some(heading) = heading
                && address.page == "test:thing"
                && address.path.is_empty()
            {
                // A link to the message the failed step read (#2847), on a path
                // of the same page: the page names no keys.
                let link = match self.behavior {
                    Behavior::DrawsAProblemLinkWithNoWords => {
                        serde_json::json!({ "label": " ", "path": "m-1" })
                    }
                    Behavior::DrawsAProblemLinkOnAKeyItsPageLacks => serde_json::json!({
                        "label": "Message read", "path": "m-1", "state": { "message": ["m-1"] },
                    }),
                    _ => serde_json::json!({ "label": "Message read", "path": "m-1" }),
                };
                let problem = serde_json::from_value::<crate::view::Block>(serde_json::json!({
                    "type": "problem", "heading": heading, "detail": "The crane did not answer.",
                    "links": [link],
                }))
                .expect("a problem block");
                return Ok(Some(crate::view::SourceView::new(vec![
                    crate::view::ViewSection {
                        id: "page".into(),
                        title: "Things".into(),
                        count: None,
                        deferred: false,
                        blocks: vec![problem],
                    },
                ])));
            }
            let second = match self.behavior {
                Behavior::DrawsATimelineOnATab
                | Behavior::DrawsATimelineFocusedPastItsEntries
                | Behavior::DrawsATimelineWithAnUnnamedChange
                | Behavior::DrawsATimelineEndingPastItsTotal => Some("2026-12-01T11:59:41.007Z"),
                Behavior::DrawsATimelineGoingBackOnATab => Some("2026-12-01T11:59:40.249Z"),
                _ => None,
            };
            // The entry the trace leads to (#2810): the failure, or one past
            // the two it sends.
            let focus = match self.behavior {
                Behavior::DrawsATimelineFocusedPastItsEntries => 2,
                _ => 1,
            };
            // Where its two entries begin in the whole's 29 (#2861).
            let start = match self.behavior {
                Behavior::DrawsATimelineEndingPastItsTotal => 28,
                _ => 27,
            };
            // What the failure changed (#2860).
            let changed = match self.behavior {
                Behavior::DrawsATimelineWithAnUnnamedChange => " ",
                _ => "status",
            };
            if let Some(second) = second
                && address.page == "test:thing"
                && address.path.is_empty()
            {
                let on_trace = address
                    .state
                    .get("tab")
                    .is_some_and(|tab| tab == &["trace"]);
                let block = if on_trace {
                    serde_json::json!({ "type": "timeline", "entries": [
                        { "at": "2026-12-01T11:59:40.250Z", "tone": "info", "heading": true, "label": "Lift", "text": "Step 1 of 1" },
                        { "at": second, "tone": "err", "label": "Lift", "text": "Lift failed.",
                          "chips": [{ "label": "Trace", "path": "", "state": { "tab": ["trace"] } }],
                          "changes": [{ "name": changed, "after": { "type": "text", "text": "stopped" } }] },
                    ], "focus": focus, "total": 29, "start": start,
                       "earlier": { "label": "Read the 27 before", "state": { "tab": ["trace"] } } })
                } else {
                    serde_json::json!({
                        "type": "page_head", "crumbs": [], "title": "A thing", "chip": null, "tone": null,
                        "sub": null, "facts": [], "actions": [],
                        "tabs": [
                            { "name": "Overview", "key": "tab", "value": null },
                            { "name": "Trace", "key": "tab", "value": "trace" },
                        ],
                    })
                };
                let block = serde_json::from_value::<crate::view::Block>(block).expect("a block");
                return Ok(Some(crate::view::SourceView::new(vec![
                    crate::view::ViewSection {
                        id: "page".into(),
                        title: "Things".into(),
                        count: None,
                        deferred: false,
                        blocks: vec![block],
                    },
                ])));
            }
            let answers = matches!(self.behavior, Behavior::OpensItsTicketsOnItsPage)
                && address.page == "test:thing"
                && address.path.starts_with("ticket/");
            Ok(answers.then(|| crate::view::SourceView::new(Vec::new())))
        }

        async fn sync(
            &self,
            cursor: Option<Cursor>,
            sink: &mut (dyn Sink + Send),
        ) -> Result<Cursor, SourceError> {
            if let Some(err) = self.faulted(
                self.behavior == Behavior::MisclassifiesAuthOnSync,
                self.behavior == Behavior::MisclassifiesReachOnSync,
            ) {
                return Err(err);
            }
            if cursor.as_deref() == Some(super::NO_POSITION) {
                let says = match self.behavior {
                    Behavior::FailsOnAPositionUnsaid => Some(None),
                    Behavior::RefusesAPositionBlankly => Some(Some(" ")),
                    Behavior::RefusesAPosition => Some(Some("no such journal")),
                    _ => None,
                };
                if let Some(says) = says {
                    if let Some(why) = says {
                        sink.position_refused(why).await;
                    }
                    return Err(SourceError::protocol("410"));
                }
            }
            let quiet = self.behavior == Behavior::Null
                || (cursor.is_some() && self.behavior != Behavior::IgnoresCursor);
            if quiet {
                return Ok(match self.behavior {
                    // Nothing fetched, yet the position moved: the shape of an
                    // adapter that stamps `now()` into its cursor.
                    Behavior::MovesTheCursorWhenIdle => "2".into(),
                    _ => "1".into(),
                });
            }
            let namespace = match self.behavior {
                Behavior::ForeignNamespace => "elsewhere",
                Behavior::BlankSourceId => "",
                // Consistent with its own descriptor id, so the only thing
                // wrong with this adapter is that the id is not a slug.
                Behavior::NonSlugSourceId => "Test_Source",
                _ => "test",
            };
            let key = match self.behavior {
                Behavior::IllFormedId => "",
                _ => "1",
            };
            let kind = match self.behavior {
                Behavior::UndeclaredKind => "gadget",
                _ => "ticket",
            };
            let pushed = sink
                .item(SyncItem {
                    entity: EntityRef::new(namespace, key),
                    kind: kind.into(),
                    title: "One".into(),
                    body_text: "the first item".into(),
                    author: None,
                    updated_at: None,
                    // Jira Data Center's shape, because that is what the
                    // declarations above address: a status the paths reach,
                    // and an assignee the source explicitly says nothing
                    // about.
                    payload: {
                        let mut payload = serde_json::json!({
                            "key": "PAY-1",
                            "fields": {
                                "status": { "name": "In Progress" },
                                "assignee": serde_json::Value::Null,
                                "epic": { "key": "PAY-100" },
                                "priority": { "name": "High" },
                                "issuetype": { "name": "Bug" },
                                "project": { "key": "PAY" }
                            },
                            "labels": ["payments"],
                            "reviewers": [{ "login": "mara.lindqvist" }]
                        });
                        match self.behavior {
                            Behavior::ParentRecordsLackTheirName => {
                                if let Some(record) = payload.as_object_mut() {
                                    record.remove("key");
                                }
                            }
                            Behavior::ParentRecordsNameIsNotAString => {
                                payload["key"] = serde_json::json!({ "id": 1 });
                            }
                            // A run in flight (#1004): started, not finished.
                            Behavior::CurrentStepOnRunsInFlight => {
                                payload["started"] = serde_json::json!("2026-08-22T10:20:00Z");
                            }
                            Behavior::ResponseTimeWithAFraction => {
                                payload["response_time_ms"] = serde_json::json!(13.5);
                            }
                            // A run that ran tests (#1448), as TeamCity
                            // serves its summary: every count, zeros too.
                            Behavior::TestCountMissingFromASummary => {
                                payload["tests"] =
                                    serde_json::json!({ "failed": 1, "passed": 41, "ignored": 0 });
                            }
                            // A finished run, which is doing nothing now.
                            Behavior::CurrentStepOnRunsNotInFlight => {
                                payload["started"] = serde_json::json!("2026-08-22T10:20:00Z");
                                payload["finished"] = serde_json::json!("2026-08-22T10:24:12Z");
                            }
                            _ => {}
                        }
                        payload
                    },
                    web_url: None,
                    deleted: false,
                })
                .await;
            if self.behavior != Behavior::SwallowsSinkError {
                pushed?;
            }
            Ok("1".into())
        }

        /// The item its own full sync emits for `entity`, bent as the
        /// behavior says; `NotOffered` for every behavior that is not about
        /// clause 13.
        async fn refresh(&self, entity: &str) -> Result<crate::RefreshAnswer, SourceError> {
            match self.behavior {
                Behavior::Refreshes
                | Behavior::RefreshesWithoutTheCapability
                | Behavior::RefreshesAKindDeclaredNotRefreshed
                | Behavior::RefreshesAnotherTitle
                | Behavior::RefreshesAnotherStatus
                | Behavior::RefreshesWithThePayloadAsDropped => {}
                Behavior::RefreshesALiveItemAsGone => return Ok(crate::RefreshAnswer::Gone),
                _ => return Ok(crate::RefreshAnswer::NotOffered),
            }
            let mut synced = super::VecSink(Vec::new());
            self.sync(None, &mut synced).await?;
            let Some(mut item) = synced
                .0
                .into_iter()
                .find(|item| item.entity.to_string() == entity)
            else {
                return Ok(crate::RefreshAnswer::Gone);
            };
            match self.behavior {
                Behavior::RefreshesAnotherTitle => item.title = "Renamed".into(),
                Behavior::RefreshesAnotherStatus => {
                    item.payload["fields"]["status"]["name"] = "Done".into();
                }
                _ => {}
            }
            Ok(crate::RefreshAnswer::Item(item))
        }

        /// The payload answered with another status where the behavior says
        /// so, as an item the source dropped; otherwise [`Self::refresh`].
        async fn refresh_with_payload(
            &self,
            entity: &str,
            payload: &serde_json::Value,
        ) -> Result<crate::RefreshAnswer, SourceError> {
            let answer = self.refresh(entity).await?;
            match (self.behavior, answer) {
                (
                    Behavior::RefreshesWithThePayloadAsDropped,
                    crate::RefreshAnswer::Item(mut item),
                ) => {
                    item.payload = payload.clone();
                    item.payload["fields"]["status"]["name"] = "Removed".into();
                    Ok(crate::RefreshAnswer::Item(item))
                }
                (_, answer) => Ok(answer),
            }
        }

        /// The walk of clause 13's ADR-0047 half, bent as the behavior says.
        async fn refresh_under(
            &self,
            _entity: &str,
            cursor: Option<&str>,
        ) -> Result<crate::UnderAnswer, SourceError> {
            let items = match self.behavior {
                Behavior::WalksUnder | Behavior::WalksUnderMovingThePosition => Vec::new(),
                Behavior::WalksUnderFindingWhatDidNotChange => {
                    let mut synced = super::VecSink(Vec::new());
                    self.sync(None, &mut synced).await?;
                    synced.0
                }
                _ => return Ok(crate::UnderAnswer::NotOffered),
            };
            let moved = (self.behavior == Behavior::WalksUnderMovingThePosition)
                .then(|| format!("{} and on", cursor.unwrap_or_default()));
            Ok(crate::UnderAnswer::Walked {
                items,
                cursor: moved,
            })
        }

        fn undeclared_reason(&self, op: &WriteOp) -> Option<String> {
            if self.behavior == Behavior::AnswersAnotherReason {
                return Some("Ask someone else.".into());
            }
            self.descriptor()
                .undeclared_reasons
                .get(op.identifier())
                .cloned()
        }

        async fn write(&self, op: WriteOp) -> Result<crate::WriteReceipt, SourceError> {
            if self.behavior == Behavior::DeclaresAWriteOp
                && self
                    .descriptor()
                    .write_ops
                    .iter()
                    .any(|w| w == op.identifier())
            {
                // A real adapter would post a comment to a live system here.
                // Only for the op this adapter *declares*: the battery probes
                // every op it knows, and refusing the undeclared ones is what
                // this adapter is otherwise required to do.
                unreachable!("battery must not perform a write the descriptor declares");
            }
            if let WriteOp::SourceAction { id, .. } = &op
                && id == "save_thing"
                && matches!(
                    self.behavior,
                    Behavior::ComparesASave
                        | Behavior::ComparesOneFieldOfASave
                        | Behavior::ComparesNoFieldOfASave
                )
            {
                let moved = op.moved_since_read(|field| match (field, self.behavior) {
                    (_, Behavior::ComparesNoFieldOfASave) => None,
                    ("speed", _) => Some(("Speed", "25".to_owned())),
                    ("mode", Behavior::ComparesASave) => Some(("Mode", "steady".to_owned())),
                    _ => None,
                });
                return moved.map_or_else(|| Ok(crate::WriteReceipt::none()), Err);
            }
            if self.behavior == Behavior::AcceptsUndeclaredWrite
                || self.behavior == Behavior::PerformsAnUndeclaredSourceAction
                    && matches!(op, WriteOp::SourceAction { .. })
            {
                return Ok(crate::WriteReceipt::none());
            }
            if let WriteOp::EditTicket {
                title,
                assignee,
                priority,
                labels,
                fields,
                ..
            } = &op
                && matches!(
                    self.behavior,
                    Behavior::EditsTickets
                        | Behavior::EditsTicketsAnsweringNone
                        | Behavior::EditsTicketsWithAFaultyField
                        | Behavior::EditsTicketsAcceptingAnEmptyEdit
                        | Behavior::EditsTicketsAcceptingAnUnlistedField
                        | Behavior::EditsTicketsAcceptingAReadOnlyField
                        | Behavior::EditsTicketsWithoutOptions
                        | Behavior::EditsTicketsRefusingAnUnlistedFieldVaguely
                )
            {
                if crate::edit_is_empty(
                    title.as_ref(),
                    assignee.as_ref(),
                    priority.as_ref(),
                    labels.as_ref(),
                    fields,
                ) {
                    if self.behavior == Behavior::EditsTicketsAcceptingAnEmptyEdit {
                        return Ok(crate::WriteReceipt::none());
                    }
                    return Err(SourceError::protocol("nothing to edit on test:1"));
                }
                if let Some(id) = fields.keys().next() {
                    if self.behavior == Behavior::EditsTicketsAcceptingAnUnlistedField {
                        return Ok(crate::WriteReceipt::none());
                    }
                    if self.behavior == Behavior::EditsTicketsRefusingAnUnlistedFieldVaguely {
                        return Err(SourceError::protocol("that field cannot be set"));
                    }
                    return Err(SourceError::protocol(format!(
                        "the test adapter has no field {id:?} on test:1"
                    )));
                }
                if priority.is_some() {
                    if self.behavior == Behavior::EditsTicketsAcceptingAReadOnlyField {
                        return Ok(crate::WriteReceipt::none());
                    }
                    return Err(SourceError::protocol(
                        "the priority of test:1 cannot be changed here",
                    ));
                }
                unreachable!("battery must not perform an edit a conforming adapter would send");
            }
            if let WriteOp::SourceAction { id, .. } = &op
                && self.behavior == Behavior::DeclaresASourceAction
                && self.descriptor().source_actions.contains(id)
            {
                unreachable!("battery must not perform a source action the descriptor declares");
            }
            Err(SourceError::protocol(format!("unsupported op: {op:?}")))
        }

        /// The adapter that walks its backfill from the discarded position
        /// asks `sync` from it (#2821); every other one asks `sync(None)`.
        async fn sync_anew(
            &self,
            discarded: Cursor,
            sink: &mut (dyn Sink + Send),
        ) -> Result<Cursor, SourceError> {
            if self.behavior == Behavior::BackfillsFromTheDiscardedPosition {
                return self.sync(Some(discarded), sink).await;
            }
            self.sync(None, sink).await
        }

        /// The rail of the adapter whose form only its rail leads to
        /// (#2872): a top row on the page's first address, and under it a
        /// row on its *Settings* (`tab=settings`). `None` for every other.
        async fn page_rail(
            &self,
            page: &str,
        ) -> Result<Option<crate::page::PageRail>, SourceError> {
            if self.behavior == Behavior::AnswersARailThatCountsUnreadOfAKindItDoesNotDraw {
                return Ok((page == "test:thing").then(|| crate::page::PageRail {
                    rows: Vec::new(),
                    counts: vec![crate::page::RailCount {
                        tone: crate::Tone::Err,
                        count: 1,
                        title: "1 failed gadget".into(),
                        path: String::new(),
                        state: crate::page::ViewState::new(),
                        unread: Some(crate::page::UnreadOf {
                            kind: "gadget".into(),
                            tone: crate::Tone::Err,
                        }),
                    }],
                    ..crate::page::PageRail::default()
                }));
            }
            let scoped = self.behavior == Behavior::DrawsAFormNamedAlikeOnARailRowsTab;
            if !(scoped || self.behavior == Behavior::DrawsAFormNamedAlikeWhereItsRailLeads)
                || page != "test:thing"
            {
                return Ok(None);
            }
            let row = |key: &str, state: crate::page::ViewState, rows| crate::page::RailRow {
                key: key.into(),
                label: key.into(),
                tone: None,
                path: String::new(),
                state,
                rows,
                folded: false,
                counts: Vec::new(),
                entity: None,
            };
            let settings = if scoped {
                row(
                    "a",
                    [("scope".to_owned(), vec!["a".to_owned()])].into(),
                    Vec::new(),
                )
            } else {
                row(
                    "settings",
                    [("tab".to_owned(), vec!["settings".to_owned()])].into(),
                    Vec::new(),
                )
            };
            Ok(Some(crate::page::PageRail {
                rows: vec![row("all", crate::page::ViewState::new(), vec![settings])],
                counts: Vec::new(),
                unread: Vec::new(),
            }))
        }

        /// The rail drawn from the mirror (#2739) of the adapters that draw
        /// theirs: one top count, of every ticket it is handed.
        fn rail_draw(
            &self,
            page: &str,
            records: &[crate::page::PageRecord],
        ) -> Option<crate::page::PageRail> {
            let n = records.iter().filter(|r| r.kind == "ticket").count();
            self.ticket_rail(page, u64::try_from(n).unwrap_or(u64::MAX))
        }

        /// Handed the counts (#2826), the same rail counted from them; the
        /// adapter that counts unlike its records counts one more.
        fn rail_draw_with_counts(
            &self,
            page: &str,
            records: &[crate::page::PageRecord],
            counts: &[crate::page::RecordCount],
        ) -> Option<crate::page::PageRail> {
            let _ = records;
            let n: u64 = counts
                .iter()
                .filter(|c| c.kind == "ticket")
                .map(|c| c.count)
                .sum();
            let more = u64::from(self.behavior == Behavior::DrawsItsRailWithCountsUnlikeItsRecords);
            self.ticket_rail(page, n + more)
        }

        /// The list drawn from the mirror (#3060) of the adapters that draw
        /// their rail: a line of every ticket it is handed.
        fn page_draw(
            &self,
            address: &crate::page::PageAddress,
            records: &[crate::page::PageRecord],
        ) -> Option<crate::view::SourceView> {
            let n = records.iter().filter(|r| r.kind == "ticket").count();
            self.ticket_list(address, u64::try_from(n).unwrap_or(u64::MAX))
        }

        /// Handed the counts (#3060), the same list counted from them; the
        /// adapter that counts its list unlike its records counts one more.
        fn page_draw_with_counts(
            &self,
            address: &crate::page::PageAddress,
            records: &[crate::page::PageRecord],
            counts: &[crate::page::RecordCount],
        ) -> Option<crate::view::SourceView> {
            let _ = records;
            let n: u64 = counts
                .iter()
                .filter(|c| c.kind == "ticket")
                .map(|c| c.count)
                .sum();
            let more = u64::from(self.behavior == Behavior::DrawsItsListWithCountsUnlikeItsRecords);
            self.ticket_list(address, n + more)
        }

        /// Handed the payload, the adapter that draws a live item as dropped
        /// answers a section of its own (#2808); every other one asks `view`.
        async fn view_with_payload(
            &self,
            entity: &str,
            section: Option<&str>,
            payload: &serde_json::Value,
        ) -> Result<Option<crate::view::SourceView>, SourceError> {
            use crate::view::{Block, SourceView, ViewSection};
            if self.behavior != Behavior::ViewsWithThePayloadAsDropped {
                let _ = payload;
                return self.view(entity, section).await;
            }
            Ok(Some(SourceView::new(vec![ViewSection {
                id: "kept".into(),
                title: "Kept".into(),
                count: None,
                deferred: false,
                blocks: vec![Block::Text {
                    text: "the source no longer has it".into(),
                    markdown: false,
                }],
            }])))
        }

        /// The conforming adapter draws an overview and a deferred log, so the
        /// happy path walks both halves of clause 9.
        async fn view(
            &self,
            _entity: &str,
            section: Option<&str>,
        ) -> Result<Option<crate::view::SourceView>, SourceError> {
            use crate::view::{Block, SourceView, ViewSection};
            let overview = |id: &str| ViewSection {
                id: id.into(),
                title: "Overview".into(),
                count: None,
                deferred: false,
                blocks: vec![Block::Text {
                    text: "the first item".into(),
                    markdown: false,
                }],
            };
            let log = |deferred: bool| ViewSection {
                id: "log".into(),
                title: "Log".into(),
                count: None,
                deferred,
                blocks: if deferred {
                    vec![]
                } else {
                    vec![Block::Log {
                        text: "ok".into(),
                        truncated: false,
                    }]
                },
            };
            match (self.behavior, section) {
                (Behavior::DrawsNoView, _) => Ok(None),
                (Behavior::FailsTheView, _) => Err(SourceError::protocol("no view today")),
                (Behavior::RepeatsASectionId, _) => Ok(Some(SourceView {
                    zone: None,
                    actions: vec![],
                    sections: vec![overview("overview"), overview("overview")],
                })),
                (Behavior::DefersASectionItCannotRead, Some(_)) => Ok(Some(SourceView {
                    zone: None,
                    actions: vec![],
                    sections: vec![overview("overview")],
                })),
                (Behavior::NamesItemsAndAnEntityOnItsDetail, None) => Ok(Some(SourceView {
                    zone: None,
                    actions: vec![crate::view::ViewAction {
                        items: vec!["test:one".into(), "test:two".into()],
                        entity: Some("test:three".into()),
                        ..crate::view::ViewAction::new("source_action", "Retry all 2…")
                    }],
                    sections: vec![overview("overview")],
                })),
                (Behavior::DrawsADirectOnlyFormOnItsDetail, None) => {
                    let form = serde_json::json!({ "type": "form", "item": "test:1", "title": "Recover",
                        "fields": [{ "id": "name", "label": "Name", "kind": { "type": "text", "value": "One" } }],
                        "save": { "id": "save_thing", "label": "Recover" } });
                    let mut section = overview("overview");
                    section.blocks = vec![serde_json::from_value(form).expect("a form")];
                    Ok(Some(SourceView {
                        zone: None,
                        actions: vec![],
                        sections: vec![section],
                    }))
                }
                (Behavior::SaysItsDetailsTimesInAnAbbreviation, None) => Ok(Some(SourceView {
                    zone: Some("CET".into()),
                    actions: vec![],
                    sections: vec![overview("overview")],
                })),
                (Behavior::MarksItsDetailToolbarBulkAble, None) => Ok(Some(SourceView {
                    zone: None,
                    actions: vec![crate::view::ViewAction {
                        bulk: true,
                        ..crate::view::ViewAction::new("source_action", "Pause")
                    }],
                    sections: vec![overview("overview")],
                })),
                (
                    Behavior::DrawsStepsAProblemAndATimelineOnItsDetail
                    | Behavior::DrawsAStepOnAKeyOnItsDetail
                    | Behavior::DrawsABlankProblemOnItsDetail
                    | Behavior::DrawsATimelineGoingBackOnItsDetail,
                    None,
                ) => {
                    let mut step =
                        serde_json::json!({ "name": "Load", "tone": "ok", "tip": "Load" });
                    if self.behavior == Behavior::DrawsAStepOnAKeyOnItsDetail {
                        step["state"] = serde_json::json!({ "tab": ["trace"] });
                    }
                    let heading = match self.behavior {
                        Behavior::DrawsABlankProblemOnItsDetail => " ",
                        _ => "Lift",
                    };
                    let second = match self.behavior {
                        Behavior::DrawsATimelineGoingBackOnItsDetail => "2026-12-01T11:59:40.249Z",
                        _ => "2026-12-01T11:59:41.007Z",
                    };
                    let blocks = serde_json::json!([
                        { "type": "steps", "steps": [step] },
                        { "type": "problem", "heading": heading, "detail": "The crane did not answer." },
                        { "type": "timeline", "entries": [
                            { "at": "2026-12-01T11:59:40.250Z", "tone": "info", "heading": true, "label": "Lift", "text": "Step 1 of 1" },
                            { "at": second, "tone": "err", "label": "Lift", "text": "Lift failed." },
                        ] },
                    ]);
                    Ok(Some(SourceView {
                        zone: None,
                        actions: vec![],
                        sections: vec![ViewSection {
                            blocks: serde_json::from_value(blocks).expect("three blocks"),
                            ..overview("overview")
                        }],
                    }))
                }
                (
                    Behavior::DrawsValuesByStepOnItsDetail
                    | Behavior::DrawsAValueColumnOnAKeyOnItsDetail,
                    None,
                ) => {
                    let mut column =
                        serde_json::json!({ "label": "Map", "tone": "ok", "first": 0, "last": 1 });
                    if self.behavior == Behavior::DrawsAValueColumnOnAKeyOnItsDetail {
                        column["state"] = serde_json::json!({ "tab": ["trace"] });
                    }
                    let blocks = serde_json::json!([{
                        "type": "values_by_step", "columns": [column], "focus": 1,
                        "writes": [{
                            "name": "status", "entry": 1, "at": "2026-12-01T11:59:40.250Z",
                            "after": { "type": "text", "text": "mapped" },
                        }],
                    }]);
                    Ok(Some(SourceView {
                        zone: None,
                        actions: vec![],
                        sections: vec![ViewSection {
                            blocks: serde_json::from_value(blocks).expect("a values by step block"),
                            ..overview("overview")
                        }],
                    }))
                }
                (_, None) => Ok(Some(SourceView {
                    zone: None,
                    actions: vec![],
                    sections: vec![overview("overview"), log(true)],
                })),
                (Behavior::DrawsABlankProblemOnADeferredTab, Some("log")) => Ok(Some(SourceView {
                    zone: None,
                    actions: vec![],
                    sections: vec![ViewSection {
                        blocks: vec![Block::Problem {
                            heading: " ".into(),
                            detail: Some("The crane did not answer.".into()),
                            context: None,
                            actions: vec![],
                            links: vec![],
                        }],
                        ..log(false)
                    }],
                })),
                (_, Some("log")) => Ok(Some(SourceView {
                    zone: None,
                    actions: vec![],
                    sections: vec![log(false)],
                })),
                (_, Some(other)) => Err(SourceError::protocol(format!("no section {other:?}"))),
            }
        }

        async fn ticket_fields(
            &self,
            entity: &str,
        ) -> Result<Option<crate::ticket::TicketFields>, SourceError> {
            use crate::ticket::{FieldOption, TicketField, TicketFieldKind, TicketFields};
            if entity != "test:1"
                || !matches!(
                    self.behavior,
                    Behavior::AnswersFieldsWithoutEdit
                        | Behavior::EditsTickets
                        | Behavior::EditsTicketsAnsweringNone
                        | Behavior::EditsTicketsWithAFaultyField
                        | Behavior::EditsTicketsAcceptingAnEmptyEdit
                        | Behavior::EditsTicketsAcceptingAnUnlistedField
                        | Behavior::EditsTicketsAcceptingAReadOnlyField
                        | Behavior::EditsTicketsWithoutOptions
                        | Behavior::EditsTicketsRefusingAnUnlistedFieldVaguely
                )
                || self.behavior == Behavior::EditsTicketsAnsweringNone
            {
                return Ok(None);
            }
            let field = |id: &str, kind: TicketFieldKind, value: serde_json::Value| TicketField {
                id: id.into(),
                label: id.into(),
                kind,
                value,
                shown: None,
                required: false,
                readonly: None,
            };
            let title_kind = if self.behavior == Behavior::EditsTicketsWithAFaultyField {
                TicketFieldKind::Number
            } else {
                TicketFieldKind::Text
            };
            Ok(Some(TicketFields {
                fields: vec![
                    field("title", title_kind, serde_json::json!("One")),
                    field(
                        "assignee",
                        TicketFieldKind::Search {
                            scope: "PAY".into(),
                            person: true,
                        },
                        serde_json::Value::Null,
                    ),
                    TicketField {
                        readonly: Some("Not on this ticket's edit screen.".into()),
                        ..field(
                            "priority",
                            TicketFieldKind::Choice {
                                options: vec![FieldOption {
                                    value: "High".into(),
                                    label: "High".into(),
                                    hint: None,
                                }],
                            },
                            serde_json::json!("High"),
                        )
                    },
                    field(
                        "labels",
                        TicketFieldKind::Labels {
                            scope: None,
                            create: true,
                        },
                        serde_json::json!(["payments"]),
                    ),
                ],
            }))
        }

        async fn field_options(
            &self,
            _entity: &str,
            field: &str,
            _typed: &str,
        ) -> Result<Option<crate::ticket::FieldOptions>, SourceError> {
            if field != "assignee" || self.behavior == Behavior::EditsTicketsWithoutOptions {
                return Ok(None);
            }
            Ok(Some(crate::ticket::FieldOptions {
                options: vec![crate::ticket::FieldOption {
                    value: "mara".into(),
                    label: "Mara Lindqvist".into(),
                    hint: Some("mara".into()),
                }],
                complete: true,
            }))
        }

        async fn direct_action(
            &self,
            action: crate::direct::DirectAction,
        ) -> Result<crate::direct::DirectAnswer, SourceError> {
            if self.behavior != Behavior::PerformsAnUndeclaredDirectAction {
                self.descriptor().declares_direct(&action.id)?;
            }
            Ok(crate::direct::DirectAnswer::Done { line: None })
        }

        async fn reachable_transitions(&self, _entity: &str) -> Result<Vec<String>, SourceError> {
            match self.behavior {
                // A real adapter with a workflow would ask its source here.
                // Clause 8 skips this side, and this is what says so.
                Behavior::DeclaresTransition => {
                    unreachable!("battery must not read the workflow of an adapter that has one")
                }
                Behavior::AnswersTheTransitionRead
                | Behavior::ClaimsTicketSystemAndAnswersTheTransitionRead => {
                    Ok(vec!["In Progress".into()])
                }
                Behavior::RefusesTheReadAnonymously => {
                    Err(SourceError::protocol("no workflow here"))
                }
                _ => Err(SourceError::protocol(
                    "the test adapter has no workflow to read",
                )),
            }
        }
    }

    /// Run the battery against `behavior` on its own task, so a battery panic
    /// surfaces as a `JoinError` instead of taking the test process down. The
    /// recovered panic message is what each negative case asserts on -- without
    /// it, one assertion could silently stop being enforced while another kept
    /// the test green.
    async fn run(behavior: Behavior) -> Result<(), String> {
        let joined = tokio::spawn(async move {
            battery(move |fault| Box::new(TestSource { fault, behavior }) as Box<dyn Source>).await;
        })
        .await;
        joined.map_err(|err| {
            assert!(err.is_panic(), "battery task must fail by panicking");
            let payload = err.into_panic();
            payload
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| payload.downcast_ref::<&str>().map(|s| (*s).to_owned()))
                .unwrap_or_else(|| "<non-string panic payload>".to_owned())
        })
    }

    /// Assert the battery rejects `behavior`, and that it does so at the
    /// intended assertion rather than tripping over some other one.
    async fn rejects(behavior: Behavior, expected: &str) {
        let msg = run(behavior).await.expect_err("battery must reject");
        assert!(
            msg.contains(expected),
            "expected a panic mentioning {expected:?}, got: {msg}"
        );
    }

    // -- clauses 19 and 20: the credential's spelling (#2662), the reasons
    //    for writes not declared (#2663) --------------------------------------

    #[tokio::test]
    async fn accepts_a_well_formed_spelling() {
        run(Behavior::SpellsItsTokenInTheQuery)
            .await
            .expect("a query parameter for a token");
    }

    #[tokio::test]
    async fn rejects_a_spelling_in_a_header_the_host_sets() {
        rejects(
            Behavior::SpellsItsTokenAsUserAgent,
            "descriptor.credential_spelling: the header \"User-Agent\"",
        )
        .await;
    }

    #[tokio::test]
    async fn accepts_a_reason_for_a_write_it_does_not_declare() {
        run(Behavior::GivesAReasonForComment)
            .await
            .expect("a reason the trait's default answers");
    }

    #[tokio::test]
    async fn rejects_a_reason_for_a_write_it_declares() {
        rejects(
            Behavior::GivesAReasonForADeclaredWrite,
            "gives a reason for \"comment\", which write_ops declares",
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_an_undeclared_reason_its_answer_contradicts() {
        rejects(
            Behavior::AnswersAnotherReason,
            "undeclared_reason for \"comment\" must answer",
        )
        .await;
    }

    #[test]
    fn an_undeclared_reason_names_a_known_op_with_words() {
        let mut d = TestSource {
            fault: Fault::None,
            behavior: Behavior::Good,
        }
        .descriptor();
        d.undeclared_reasons = [("comentt".to_owned(), "x".to_owned())].into();
        assert!(
            super::check_undeclared_reasons(&d)
                .unwrap_err()
                .contains("not a WriteOp identifier")
        );
        d.undeclared_reasons = [("comment".to_owned(), "  ".to_owned())].into();
        assert!(
            super::check_undeclared_reasons(&d)
                .unwrap_err()
                .contains("a blank reason")
        );
    }

    /// Without this the negative cases below prove nothing: a battery that
    /// panics unconditionally would pass all of them.
    #[tokio::test]
    async fn accepts_a_conforming_adapter() {
        run(Behavior::Good).await.expect("conforming adapter");
    }

    /// Pins the guard that skips declared ops -- the one part of clause 5 that
    /// is control flow rather than an assertion, so the mutation sweep cannot
    /// reach it. This adapter's `write` panics; the battery accepting it proves
    /// `write` was never called. Delete the guard and this goes red, which is
    /// what stops the battery from posting a real comment through an adapter
    /// running it against a live backend -- and from rejecting every adapter
    /// that correctly implements the op it declared, Task 7's mock included.
    #[tokio::test]
    async fn accepts_a_declared_write_op_without_calling_write() {
        run(Behavior::DeclaresAWriteOp)
            .await
            .expect("an adapter that declares an op it supports must pass, uncalled");
    }

    // -- clauses 24 and 25: the editor's name and search aliases (#2654) ----

    /// An editor's name declared off a page is never read: the Docs search
    /// asks it of a page alone.
    #[tokio::test]
    async fn rejects_an_editor_name_declared_on_a_kind_that_is_no_page() {
        rejects(
            Behavior::EditorNameOnATicket,
            "descriptor.payload_paths: kind \"ticket\" declares an `editor_name`",
        )
        .await;
    }

    /// Clause 6 holds the editor's path with every other: a path onto an
    /// object would name an editor `{"name": ...}`.
    #[tokio::test]
    async fn rejects_an_editor_name_that_lands_on_an_object() {
        rejects(
            Behavior::EditorNameOntoAnObject,
            "declares editor_name of kind \"ticket\"",
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_a_search_alias_the_grammar_cannot_read() {
        rejects(
            Behavior::MalformedSearchAlias,
            "descriptor.search_aliases: alias \"In:Tickets\"",
        )
        .await;
    }

    // -- clause 29: a custom role's page (#2725) -----------------------------

    #[tokio::test]
    async fn accepts_a_page_on_the_adapter_s_custom_role() {
        run(Behavior::DeclaresAPage)
            .await
            .expect("a named page on a custom role of the adapter's own kind");
    }

    /// Clause 10 has nothing to say of a page: clause 29 refuses one its
    /// nav entry could not name.
    #[tokio::test]
    async fn rejects_a_page_with_a_blank_name() {
        rejects(
            Behavior::DeclaresAPageWithABlankName,
            r#"descriptor.roles: role "test:thing" declares a page with a blank name"#,
        )
        .await;
    }

    // -- clause 56: a kind whose items leave with their parent (#2855) ----

    #[tokio::test]
    async fn rejects_a_kind_that_leaves_with_a_parent_it_does_not_declare() {
        rejects(
            Behavior::LeavesWithAParentItDoesNotDeclare,
            r#"descriptor.payload_paths: kind "ticket" leaves with its parent, and declares no path to its parent's key"#,
        )
        .await;
    }

    // -- clause 57: the zone a view's times are said in (#3002) -----------

    #[tokio::test]
    async fn accepts_a_view_that_says_its_times_in_a_zone() {
        run(Behavior::DrawsAWayInInAZone)
            .await
            .expect("`Europe/Berlin` is a place of the IANA database");
    }

    #[tokio::test]
    async fn rejects_a_view_in_a_zone_nobody_knows() {
        rejects(
            Behavior::DrawsAWayInInAZoneNobodyKnows,
            "clause 57: the view's `zone` is \"Europe/Berln\", no zone knobas knows",
        )
        .await;
        rejects(
            Behavior::SaysItsDetailsTimesInAnAbbreviation,
            "clause 57: the view's `zone` is \"CET\", no zone knobas knows",
        )
        .await;
    }

    // -- clause 58: what the reader can read (#3020) ----------------------

    #[tokio::test]
    async fn rejects_a_kind_that_reads_a_tone_its_state_map_does_not_draw() {
        rejects(
            Behavior::ReadsAToneItDoesNotDraw,
            r#"descriptor.payload_paths: kind "ticket" says its items in the tone "warn" can be read, which its state map does not draw"#,
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_a_rail_that_counts_unread_items_of_a_tone_the_kind_does_not_declare() {
        rejects(
            Behavior::CountsUnreadInAToneItDoesNotDeclare,
            r#"clause 58: the source's own row counts the unread items of kind "ticket" in the tone "err", which the kind does not declare in its `unread`"#,
        )
        .await;
    }

    /// The rail the source answers is held too: the battery and
    /// `knobas-adapter-check --views` walk it ([`super::walk_page_views`]).
    #[tokio::test]
    async fn rejects_an_answered_rail_that_counts_unread_items_of_a_kind_it_does_not_draw() {
        rejects(
            Behavior::AnswersARailThatCountsUnreadOfAKindItDoesNotDraw,
            r#"page_rail of page "test:thing": clause 58: the source's own row counts the unread items of kind "gadget", which the page does not draw"#,
        )
        .await;
    }

    #[test]
    fn the_tones_a_kind_s_items_can_be_read_in_are_drawn_by_its_state_map() {
        use crate::{KindPaths, PayloadPath, StatePath, StateValue};
        use knobas_spi_types::tone::Tone;
        let mut d = TestSource {
            fault: Fault::None,
            behavior: Behavior::Good,
        }
        .descriptor();
        let kind = d.entity_kinds[0].id.clone();
        d.payload_paths = vec![KindPaths {
            kind: kind.clone(),
            state: vec![StatePath {
                at: PayloadPath::of(["state"]),
                values: vec![StateValue::of("failed", Tone::Err)],
                ..StatePath::default()
            }],
            unread: vec![Tone::Err],
            ..KindPaths::default()
        }];
        assert_eq!(super::check_unread(&d), Ok(()));

        d.payload_paths[0].unread = vec![Tone::Err, Tone::Err];
        assert_eq!(
            super::check_unread(&d).unwrap_err(),
            format!("kind {kind:?} says twice that its items in the tone \"err\" can be read")
        );

        d.payload_paths[0].unread = vec![Tone::Err];
        d.payload_paths[0].kind = "berth".into();
        assert_eq!(
            super::check_unread(&d).unwrap_err(),
            "kind \"berth\" has items that can be read, and the descriptor declares no such kind"
        );
    }

    // -- clause 59: the saves whose values as read are compared (#2966) ---

    #[tokio::test]
    async fn rejects_a_compared_save_that_is_no_source_action_or_is_named_twice() {
        rejects(
            Behavior::ComparesReadOfAnActionItDoesNotDeclare,
            "descriptor.compares_read: clause 59: `compares_read` names \"ship_label\", which is \
             no source action the descriptor declares",
        )
        .await;
        rejects(
            Behavior::ComparesReadOfOneActionTwice,
            "descriptor.compares_read: clause 59: `compares_read` names \"add_label\" twice",
        )
        .await;
    }

    // -- clause 31: where a kind's items open (#2740) ---------------------

    #[tokio::test]
    async fn accepts_a_kind_that_opens_at_an_address_its_page_answers() {
        run(Behavior::OpensItsTicketsOnItsPage)
            .await
            .expect("tickets open on the adapter's own page, which answers there");
    }

    #[tokio::test]
    async fn rejects_a_kind_that_opens_where_its_source_answers_no_page() {
        rejects(
            Behavior::OpensItsTicketsWhereItAnswersNoPage,
            r#"descriptor.payload_paths: kind "ticket" opens at"#,
        )
        .await;
        rejects(
            Behavior::OpensItsTicketsWhereItAnswersNoPage,
            "page_view answers no page there",
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_a_kind_that_opens_at_a_path_without_its_key() {
        rejects(
            Behavior::OpensItsTicketsAtAPathWithoutTheKey,
            r#"descriptor.payload_paths: kind "ticket" opens at "ticket", which does not hold `{key}` exactly once"#,
        )
        .await;
    }

    // -- clause 33: the tables of a view name themselves apart (#2773) -----

    #[tokio::test]
    async fn accepts_a_page_whose_tables_name_themselves_apart() {
        run(Behavior::DrawsTwoTablesNamedApart)
            .await
            .expect("a table in a side panel named apart from the main one");
    }

    #[tokio::test]
    async fn rejects_a_page_with_two_tables_that_name_none() {
        rejects(
            Behavior::DrawsTwoTablesNamingNone,
            "two tables name no `id`: every table of a view but one names itself",
        )
        .await;
    }

    /// Through the external host, which is how an adapter with a page runs
    /// the battery, such a view is a failed read: clause 33 fails on it too.
    #[tokio::test]
    async fn rejects_a_page_whose_read_the_host_fails_for_its_tables() {
        rejects(
            Behavior::DrawsTwoTablesNamingNoneBehindTheHost,
            "fails: protocol: test adapter: page view of \"\": two tables name no `id`",
        )
        .await;
    }

    // -- clause 36: a step names only its page's keys (#2792) ---------------

    #[tokio::test]
    async fn accepts_a_page_whose_steps_name_its_keys() {
        run(Behavior::DrawsStepsOnItsKeys)
            .await
            .expect("a step that sets `tab`, which the page names, and one that sets nothing");
    }

    #[tokio::test]
    async fn rejects_a_step_that_sets_a_key_its_page_does_not_name() {
        rejects(
            Behavior::DrawsAStepOnAKeyItsPageLacks,
            "clause 36: step \"Load\" sets key \"at\", which its page does not name",
        )
        .await;
    }

    // -- clause 41: a search's choice of field (#2824) -----------------------

    /// The filters block stands inside a column: the clause finds it there.
    #[tokio::test]
    async fn accepts_a_search_whose_field_choice_is_on_its_page_s_keys() {
        run(Behavior::DrawsASearchFieldOnItsKeys)
            .await
            .expect("a choice of field on `in`, which the page names, beside a search on `q`");
    }

    #[tokio::test]
    async fn rejects_a_field_choice_on_a_key_its_page_does_not_name() {
        rejects(
            Behavior::DrawsASearchFieldOnAKeyItsPageLacks,
            "clause 41: the search \"Find an order\" chooses its field on key \"at\", which its page does not name",
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_a_field_choice_on_the_search_s_own_key() {
        rejects(
            Behavior::DrawsASearchFieldOnItsSearchKey,
            "clause 41: the search \"Find an order\" chooses its field on its own key \"q\"",
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_a_field_choice_with_two_defaults() {
        rejects(
            Behavior::DrawsASearchFieldWithTwoDefaults,
            "clause 41: the search \"Find an order\"'s field option \"Customer\" sets the value null, as an option before it does",
        )
        .await;
    }

    // -- clause 37: a problem block names what stopped (#2793) --------------

    #[tokio::test]
    async fn accepts_a_page_whose_problem_names_what_stopped() {
        run(Behavior::DrawsAProblem)
            .await
            .expect("a problem block headed by the step that stopped");
    }

    #[tokio::test]
    async fn rejects_a_problem_block_with_a_blank_heading() {
        rejects(
            Behavior::DrawsAProblemWithABlankHeading,
            "clause 37: a problem block's heading is blank",
        )
        .await;
    }

    /// A link is pressed by its words (#2847), so one without is refused.
    #[tokio::test]
    async fn rejects_a_problem_link_without_words() {
        rejects(
            Behavior::DrawsAProblemLinkWithNoWords,
            "clause 37: a link of problem block \"Lift\" (to \"m-1\") has no words",
        )
        .await;
    }

    /// A key the page does not name is dropped from the address, so the
    /// link would lead elsewhere (#2847).
    #[tokio::test]
    async fn rejects_a_problem_link_on_a_key_the_page_does_not_name() {
        rejects(
            Behavior::DrawsAProblemLinkOnAKeyItsPageLacks,
            "clause 37: link \"Message read\" of problem block \"Lift\" sets key \"message\"",
        )
        .await;
    }

    // -- clause 35: only a table row's action is bulk-able (#2799) --------

    #[tokio::test]
    async fn accepts_a_page_whose_row_action_is_bulk_able() {
        run(Behavior::DrawsABulkAbleRowAction)
            .await
            .expect("a row's action marked bulk-able");
    }

    #[tokio::test]
    async fn rejects_a_page_whose_toolbar_action_is_bulk_able() {
        rejects(
            Behavior::DrawsABulkAbleToolbarAction,
            "clause 35: the toolbar's action \"Pause\" is marked bulk-able: only a table row's action is",
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_an_item_detail_whose_toolbar_action_is_bulk_able() {
        rejects(
            Behavior::MarksItsDetailToolbarBulkAble,
            "clause 35: the toolbar's action \"Pause\" is marked bulk-able: only a table row's action is",
        )
        .await;
    }

    // -- clause 39: an action that names its items is no row action (#2801)

    #[tokio::test]
    async fn accepts_a_note_whose_action_names_its_items() {
        run(Behavior::DrawsANoteNamingItsItems)
            .await
            .expect("a note's action naming two items");
    }

    #[tokio::test]
    async fn rejects_a_row_action_that_names_its_items() {
        rejects(
            Behavior::DrawsARowActionNamingItsItems,
            "clause 39: row \"one\"'s action \"Retry all 2…\" names its items: a row's action acts on its row",
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_an_item_detail_action_naming_its_items_and_an_entity() {
        rejects(
            Behavior::NamesItemsAndAnEntityOnItsDetail,
            "clause 39: the toolbar's action \"Retry all 2…\" names its items and the entity \"test:three\"",
        )
        .await;
    }

    // -- clauses 36 to 38 on an item's detail (#2814) ------------------------

    #[tokio::test]
    async fn accepts_a_detail_whose_steps_problem_and_timeline_keep_their_shape() {
        run(Behavior::DrawsStepsAProblemAndATimelineOnItsDetail)
            .await
            .expect("a step setting no key, a headed problem and a timeline oldest first");
    }

    /// A detail names no view state: the shell draws its steps and chips as
    /// no link, so a step setting a key leads nowhere.
    #[tokio::test]
    async fn rejects_a_detail_whose_step_sets_a_key() {
        rejects(
            Behavior::DrawsAStepOnAKeyOnItsDetail,
            "the source view of test:1, which names no view state: clause 36: step \"Load\" sets key \"tab\"",
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_a_detail_whose_problem_block_has_a_blank_heading() {
        rejects(
            Behavior::DrawsABlankProblemOnItsDetail,
            "the source view of test:1: clause 37: a problem block's heading is blank",
        )
        .await;
    }

    /// The shell draws a deferred tab's blocks as the first answer's, so
    /// its own read is held to the same clauses.
    #[tokio::test]
    async fn rejects_a_detail_whose_deferred_tab_draws_a_blank_problem() {
        rejects(
            Behavior::DrawsABlankProblemOnADeferredTab,
            "the source view of test:1 (section \"log\"): clause 37: a problem block's heading is blank",
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_a_detail_whose_timeline_goes_back() {
        rejects(
            Behavior::DrawsATimelineGoingBackOnItsDetail,
            "the source view of test:1, which names no view state: clause 38: timeline entry 1 (\"Lift failed.\")",
        )
        .await;
    }

    // -- clause 44 on an item's detail (#2867) ------------------------------

    #[tokio::test]
    async fn accepts_a_detail_whose_values_by_step_open_nothing() {
        run(Behavior::DrawsValuesByStepOnItsDetail)
            .await
            .expect("a column without a view state, a write and the focus in it");
    }

    #[tokio::test]
    async fn rejects_a_detail_whose_value_column_sets_a_key() {
        rejects(
            Behavior::DrawsAValueColumnOnAKeyOnItsDetail,
            "the source view of test:1, which names no view state: clause 44: column \"Map\" sets key \"tab\"",
        )
        .await;
    }

    // -- clause 43: a file list keeps its shape, on a tab too (#2842) -------

    #[tokio::test]
    async fn accepts_a_files_tab_whose_file_list_keeps_its_shape() {
        run(Behavior::DrawsAFileListOnATab).await.expect(
            "two loose files keyed apart, each with a path, picked by a key the page names",
        );
    }

    /// The viewer shows the path and the defaults match it, so a blank one
    /// is refused, on the tab the first address's head names.
    #[tokio::test]
    async fn rejects_a_loose_file_with_a_blank_path() {
        rejects(
            Behavior::DrawsAFileListWithABlankPath,
            "clause 43: loose file \"m-2\" has a blank path: give it one that is the same on every read, such as \"Shipping/statusIn\"",
        )
        .await;
    }

    /// The byte read is asked by the key, so two alike are refused.
    #[tokio::test]
    async fn rejects_two_loose_files_keyed_alike() {
        rejects(
            Behavior::DrawsAFileListKeyedTwice,
            "clause 43: two loose files of the view share the key \"m-1\"",
        )
        .await;
    }

    /// The byte read is asked by the key, so a blank one is refused.
    #[tokio::test]
    async fn rejects_a_loose_file_with_a_blank_key() {
        rejects(
            Behavior::DrawsAFileListWithABlankKey,
            "clause 43: a loose file at \"Shipping/statusIn.json\" has a blank key: give it a key of your own that names this file",
        )
        .await;
    }

    /// A key the page does not name is dropped from the address, so no pick
    /// under it would stand.
    #[tokio::test]
    async fn rejects_a_file_list_picked_by_a_key_the_page_does_not_name() {
        rejects(
            Behavior::DrawsAFileListPickedByAKeyThePageLacks,
            "clause 43: a file list picks by key \"message\", which its page does not name",
        )
        .await;
    }

    /// A short list's row opens the tab it names (#2847): a key the page
    /// does not name is dropped, so the row would open another.
    #[tokio::test]
    async fn rejects_a_short_file_list_opening_a_key_the_page_does_not_name() {
        rejects(
            Behavior::DrawsAShortFileListOpeningAKeyThePageLacks,
            "clause 43: a short file list's rows open key \"view\", which its page does not name",
        )
        .await;
    }

    /// *Compare with before* reads the loose file a `follows` names from the
    /// same view, so one the view does not name is refused (#2848).
    #[tokio::test]
    async fn rejects_a_loose_file_following_one_the_view_does_not_name() {
        rejects(
            Behavior::DrawsAFileListFollowingAFileItLacks,
            "clause 43: loose file \"m-2\" follows \"m-9\", which no file list of the view names: list the file it follows in the same view, or leave out `follows`",
        )
        .await;
    }

    /// A list cut at a limit says how many the source holds (#2869): a
    /// `total` at or below the files sent says a cut that is none.
    #[tokio::test]
    async fn rejects_a_file_list_whose_total_is_no_more_than_it_sent() {
        rejects(
            Behavior::DrawsAFileListCutAtWhatItSent,
            "clause 43: a file list's `total` is 1 beside 1 files",
        )
        .await;
    }

    /// knobas finds the item a loose file names in the mirror by its kind,
    /// so an item of a kind the source never declared is refused (#2843).
    #[tokio::test]
    async fn rejects_a_loose_file_naming_an_item_of_no_declared_kind() {
        rejects(
            Behavior::DrawsAFileListNamingAnItemOfNoKind,
            "clause 43: loose file \"m-2\" names an item of kind \"parcel\", which is not one of the source's entity_kinds ([\"ticket\"]): name a kind your descriptor declares, or leave out `item`",
        )
        .await;
    }

    // -- clause 44: a values by step block keeps its shape (#2862) ----------

    #[tokio::test]
    async fn accepts_a_page_whose_values_by_step_keep_their_shape() {
        run(Behavior::DrawsValuesByStep).await.expect(
            "two columns apart, the focus in the first, a write and where it stands in the second",
        );
    }

    /// A write no column covers would be drawn nowhere. Each other fault is
    /// held by `view`'s `a_values_by_step_block_keeps_its_shape`.
    #[tokio::test]
    async fn rejects_a_value_written_between_two_columns() {
        rejects(
            Behavior::DrawsAValueWrittenBetweenItsColumns,
            "clause 44: write 0 (of \"status\") is at entry 2, which is in no column's range",
        )
        .await;
    }

    // -- clause 45: a picture's marks lie within it, on a tab too (#2866) ---

    #[tokio::test]
    async fn accepts_a_diagram_tab_whose_marks_lie_within_its_picture() {
        run(Behavior::DrawsAPictureOnATab)
            .await
            .expect("two labelled marks within the picture, one opening a key the page names");
    }

    /// A mark past the picture marks nothing on it, so it is refused, on the
    /// tab the first address's head names.
    #[tokio::test]
    async fn rejects_a_mark_whose_box_ends_past_its_picture() {
        rejects(
            Behavior::DrawsAPictureWithAMarkPastItsWidth,
            "clause 45: mark \"2\" of picture \"model-1\" spans 625 to 721 across, past the picture's width of 720: where the boxes don't fit the picture, hand no marks and say why in a note",
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_a_mark_with_a_blank_label() {
        rejects(
            Behavior::DrawsAPictureWithABlankLabel,
            "clause 45: mark 1 of picture \"model-1\" has a blank label",
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_a_mark_opening_a_key_the_page_does_not_name() {
        rejects(
            Behavior::DrawsAPictureMarkedOnAKeyThePageLacks,
            "clause 45: mark \"2\" of picture \"model-1\" sets key \"view\", which its page does not name",
        )
        .await;
    }

    /// Only a box has corners to round (#2902).
    #[tokio::test]
    async fn rejects_a_radius_on_a_mark_that_is_no_box() {
        rejects(
            Behavior::DrawsAPictureWithARadiusOnAnEllipse,
            "clause 45: mark \"2\" of picture \"model-1\" has a radius and is no box",
        )
        .await;
    }

    /// A picture's loose file names its item as a file list's does.
    #[tokio::test]
    async fn rejects_a_picture_naming_an_item_of_no_declared_kind() {
        rejects(
            Behavior::DrawsAPictureNamingAnItemOfNoKind,
            "clause 43: loose file \"model-1\" names an item of kind \"parcel\"",
        )
        .await;
    }

    // -- clause 45: the picture as a dialog (spec #2939, #2949) -------------

    #[tokio::test]
    async fn accepts_a_model_dialog_whose_mark_says_what_it_called() {
        run(Behavior::DrawsAModelDialog)
            .await
            .expect("a dialog with words, a mark's detail worded and on the page's keys");
    }

    /// A blank dialog is a button with nothing on it.
    #[tokio::test]
    async fn rejects_a_dialog_of_no_words() {
        rejects(
            Behavior::DrawsAModelDialogOfNoWords,
            "clause 45: picture \"model-1\" has a blank `dialog`",
        )
        .await;
    }

    /// A chip in a mark's detail opens an address of the page, as any chip.
    #[tokio::test]
    async fn rejects_a_mark_s_chip_on_a_key_the_page_does_not_name() {
        rejects(
            Behavior::DrawsAModelMarkCallingOffItsKeys,
            "clause 45: chip \"Weigh boxes\" of mark \"1\" of picture \"model-1\" sets key \"view\"",
        )
        .await;
    }

    // -- clause 48: a table's chip and span cells (spec #2939, #2941) -------

    #[tokio::test]
    async fn accepts_a_table_of_chips_and_spans_on_its_page_s_keys() {
        run(Behavior::DrawsChipAndSpanCells)
            .await
            .expect("a chip on the page's keys, a gone one leading nowhere, a span in pieces");
    }

    /// A gone chip's target is no longer on the server: a press could only
    /// fail.
    #[tokio::test]
    async fn rejects_a_gone_chip_that_opens_an_address() {
        rejects(
            Behavior::DrawsAGoneChipThatOpens,
            "clause 48: chip \"Retired\" of row \"2\" (cell 0) is gone, yet opens \"transfer/1\"",
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_a_chip_opening_a_key_the_page_does_not_name() {
        rejects(
            Behavior::DrawsAChipOnAKeyThePageLacks,
            "clause 48: chip \"Weigh\" of row \"1\" (cell 0) sets key \"view\"",
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_a_span_whose_pieces_overlap() {
        rejects(
            Behavior::DrawsASpanWithPiecesOutOfOrder,
            "clause 48: piece 1 of the span of row \"1\" (cell 1) starts before piece 0 ends",
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_a_state_cell_with_a_blank_below_state() {
        rejects(
            Behavior::DrawsAStateCellWithBlankBelow,
            "clause 48: row \"1\" (cell 2) has a `below` state with no word",
        )
        .await;
    }

    // -- clauses 37, 48 and 51: an item's way in (#2972) --------------------

    #[tokio::test]
    async fn accepts_a_way_in_of_panels_a_lead_links_and_rows_that_open_on_a_press() {
        run(Behavior::DrawsAWayIn)
            .await
            .expect("a head with keys, a lead, links and a panel of a row with a view state");
    }

    #[tokio::test]
    async fn rejects_a_panel_holding_a_panel() {
        rejects(
            Behavior::DrawsAPanelInAPanel,
            "clause 52: panel \"The run, step by step\" holds a panel: a panel holds no panel and no \
             page head",
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_a_row_opening_a_key_the_page_does_not_name() {
        rejects(
            Behavior::DrawsARowOpeningAKeyThePageLacks,
            "clause 37: row \"1\" sets key \"view\"",
        )
        .await;
    }

    // -- clause 46: a form keeps its shape, on a tab too (#2872) ------------

    #[tokio::test]
    async fn accepts_a_settings_tab_whose_form_saves_by_a_declared_action() {
        run(Behavior::DrawsAFormOnATab).await.expect(
            "two fields named apart, a choice among its options, saved by a declared action",
        );
    }

    /// A save hands each value on by its field's id, so two alike would
    /// carry one value for two fields.
    #[tokio::test]
    async fn rejects_a_form_whose_fields_share_an_id() {
        rejects(
            Behavior::DrawsAFormWithFieldsNamedAlike,
            "clause 46: two fields of form \"A thing\" share the id \"name\"",
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_a_choice_holding_none_of_its_options() {
        rejects(
            Behavior::DrawsAFormWithAChoiceOffItsOptions,
            "clause 46: choice \"mode\" of form \"A thing\" holds \"dusk\", which is none of its options' values",
        )
        .await;
    }

    /// The battery reads the address each row of a page's rail opens, a
    /// row under another too: a form only the rail leads to (a lane's
    /// *Settings*) is held to clause 46 as one on a tab is.
    #[tokio::test]
    async fn rejects_a_form_whose_fields_share_an_id_where_only_the_rail_leads() {
        rejects(
            Behavior::DrawsAFormNamedAlikeWhereItsRailLeads,
            "clause 46: two fields of form \"A thing\" share the id \"name\"",
        )
        .await;
    }

    /// A tab opens on the address it stands on: the form a lane's *Settings*
    /// tab draws stands on the lane's address, which its rail row opens, so
    /// the battery reads the tab there, keeping the address's state, as the
    /// shell does (spec #2870, the final review's M1).
    #[tokio::test]
    async fn rejects_a_form_whose_fields_share_an_id_on_a_tab_of_a_rail_rows_address() {
        rejects(
            Behavior::DrawsAFormNamedAlikeOnARailRowsTab,
            "clause 46: two fields of form \"A thing\" share the id \"name\"",
        )
        .await;
    }

    /// The shell queues only a source action the descriptor declares.
    #[tokio::test]
    async fn rejects_a_form_saved_by_an_undeclared_action() {
        rejects(
            Behavior::DrawsAFormSavingAnUndeclaredAction,
            "clause 46: the save of form \"A thing\" is source action \"store_thing\", which the descriptor does not declare",
        )
        .await;
    }

    /// A form's *Test* is sent directly and nothing is read after it, so its
    /// action is declared as a direct check (#2874).
    #[tokio::test]
    async fn rejects_a_form_tested_by_an_action_not_declared_as_a_direct_check() {
        rejects(
            Behavior::DrawsAFormTestedByAQueuedAction,
            "clause 46: the test of form \"A thing\" is source action \"save_thing\", which the descriptor \
             does not declare as a direct check",
        )
        .await;
    }

    /// A save that changes a secret is a direct write (#2875), so a form
    /// that holds one saves by an action declared direct, and no check.
    #[tokio::test]
    async fn rejects_a_form_holding_a_secret_saved_by_an_action_not_declared_direct() {
        rejects(
            Behavior::DrawsASecretSavedByAQueuedAction,
            "clause 46: form \"A thing\" holds the secret \"code\" and is saved by source action \
             \"save_thing\", which the descriptor does not declare as a direct write",
        )
        .await;
    }

    // -- clause 47: direct actions (#2874) ----------------------------------

    /// The conforming form's *Test* is a declared direct check, and the
    /// battery never sends it: the mock would answer it.
    #[tokio::test]
    async fn accepts_a_direct_check_it_declares_and_refuses_every_other() {
        run(Behavior::DrawsAFormOnATab)
            .await
            .expect("a direct check that is a declared source action, the others refused");
    }

    #[tokio::test]
    async fn rejects_a_direct_action_that_is_no_declared_source_action() {
        rejects(
            Behavior::DeclaresADirectActionItDoesNotPerform,
            "descriptor.direct_actions: clause 47: direct action \"ship_label\" is no source action",
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_an_adapter_that_sends_a_source_action_it_does_not_declare_direct() {
        rejects(
            Behavior::PerformsAnUndeclaredDirectAction,
            "clause 47: direct_action of \"add_label\", which descriptor.direct_actions does not declare",
        )
        .await;
    }

    // -- clause 49: direct only, the ask and the address after (#2882) ------

    #[tokio::test]
    async fn accepts_a_form_saved_direct_only_that_asks_and_names_an_address_after() {
        run(Behavior::DrawsARecoveryForm)
            .await
            .expect("a direct-only save with an ask and an address after on the page's keys");
    }

    #[tokio::test]
    async fn rejects_an_address_after_on_a_key_the_page_lacks() {
        rejects(
            Behavior::DrawsARecoveryFormAfterAKeyThePageLacks,
            "clause 49: form \"A thing\" names an address after that sets key \"step\"",
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_a_direct_only_action_offered_on_a_button_the_shell_queues() {
        rejects(
            Behavior::OffersADirectOnlyActionQueued,
            "clause 49: the page head offers source action \"save_thing\", which the descriptor declares \
             direct only",
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_a_form_on_an_item_detail_saved_by_a_direct_only_action() {
        rejects(
            Behavior::DrawsADirectOnlyFormOnItsDetail,
            "clause 49: form \"Recover\" is saved by source action \"save_thing\", which the descriptor \
             declares direct only: a detail sends nothing directly",
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_a_direct_only_check() {
        rejects(
            Behavior::DeclaresADirectOnlyCheck,
            "descriptor.direct_actions: clause 49: direct action \"check_thing\" is declared direct only \
             and a check",
        )
        .await;
    }

    // -- clause 51: a call tree keeps its shape, its branches too (#2982) -----

    /// A chip of `name` on the test page, opening an address of its own.
    fn call_chip(name: &str) -> crate::table::Chip {
        crate::table::Chip {
            context: "Orders".into(),
            name: name.into(),
            count: None,
            path: Some(format!("thing/{name}")),
            state: crate::page::ViewState::new(),
            gone: false,
        }
    }

    #[tokio::test]
    async fn accepts_a_call_tree_and_its_branch() {
        run(Behavior::DrawsACallTree).await.expect(
            "a call tree with one row here, whose unsent row's branch reads rows of its own",
        );
    }

    #[tokio::test]
    async fn rejects_a_call_tree_that_marks_no_row_here() {
        rejects(
            Behavior::DrawsACallTreeMarkingNoRow,
            "clause 51: the call tree marks no row `here`",
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_a_branch_read_that_marks_a_row_here() {
        rejects(
            Behavior::DrawsACallTreeWhoseBranchMarksARow,
            "clause 51: the branch read of row \"c\" marks a row `here`",
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_a_branch_read_whose_row_the_tree_already_holds() {
        rejects(
            Behavior::DrawsACallTreeWhoseBranchRepeatsAKey,
            "clause 51: the branch read of row \"c\" answers a row keyed \"a\", which the tree or \
             another branch already holds",
        )
        .await;
    }

    #[tokio::test]
    async fn accepts_a_branch_read_that_answers_no_row() {
        run(Behavior::DrawsACallTreeWhoseBranchIsEmpty)
            .await
            .expect("a branch whose children went since the tree was sent answers none");
    }

    #[tokio::test]
    async fn rejects_a_call_tree_whose_unsent_row_it_reads_no_branch_of() {
        rejects(
            Behavior::DrawsACallTreeItReadsNoBranchOf,
            "clause 51: the branch read of row \"c\" answers none",
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_a_call_tree_with_a_blank_below_state() {
        rejects(
            Behavior::DrawsACallTreeWithBlankBelow,
            "clause 51: row \"a\" of the call tree has a `below` state with no word",
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_a_call_tree_with_a_below_state_on_a_line() {
        rejects(
            Behavior::DrawsACallTreeWithBelowOnALine,
            "clause 51: row \"d\" of the call tree is a line, yet",
        )
        .await;
    }

    // -- clause 50: a form's loose-file field (#2883) ------------------------

    #[tokio::test]
    async fn accepts_a_form_with_a_proposal_and_proposed_values() {
        run(Behavior::DrawsAFormWithProposal)
            .await
            .expect("proposed values with a proposal, dismiss on tab, and unchanged secret code");
    }

    #[tokio::test]
    async fn rejects_a_form_proposing_a_value_without_a_proposal() {
        rejects(
            Behavior::DrawsAFormWithProposedWithoutProposal,
            "clause 53: field \"name\" of form \"A thing\" carries a proposed value, and form \"A thing\" has no `proposal`",
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_a_form_proposal_dismissing_a_key_the_page_lacks() {
        rejects(
            Behavior::DrawsAFormWithProposalDismissingUnknownKey,
            "clause 53: proposal of form \"A thing\" has a `dismiss` state that sets key \"version\"",
        )
        .await;
    }

    #[tokio::test]
    async fn accepts_a_loose_file_field_on_a_form_saved_directly() {
        run(Behavior::DrawsALooseFileField)
            .await
            .expect("a loose-file field with a key and a path, on a form saved by a direct write");
    }

    #[tokio::test]
    async fn rejects_a_loose_file_field_whose_file_has_no_path() {
        rejects(
            Behavior::DrawsALooseFileFieldOfNoPath,
            "clause 50: loose-file field \"ordersOut\" of form \"A thing\" names loose file \"1-m2\" with a \
             blank path",
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_a_loose_file_field_on_a_form_saved_by_a_queued_action() {
        rejects(
            Behavior::DrawsALooseFileFieldSavedByAQueuedAction,
            "clause 50: form \"A thing\" holds the loose-file field \"ordersOut\" and is saved by source \
             action \"save_thing\", which the descriptor does not declare as a direct write",
        )
        .await;
    }

    // -- clause 38: a timeline keeps its shape, on a tab too (#2794) --------

    #[tokio::test]
    async fn accepts_a_trace_tab_whose_timeline_keeps_its_shape() {
        run(Behavior::DrawsATimelineOnATab)
            .await
            .expect("a timeline oldest first, its chip on a key the page names, on a tab");
    }

    /// The timeline stands on the *Trace* tab alone: the clause reads the
    /// tabs the first address's head names to find it.
    #[tokio::test]
    async fn rejects_a_timeline_on_a_tab_whose_instants_go_back() {
        rejects(
            Behavior::DrawsATimelineGoingBackOnATab,
            "clause 38: timeline entry 1 (\"Lift failed.\") at 2026-12-01T11:59:40.249Z is before the entry before it",
        )
        .await;
    }

    /// #2810: the entry a timeline leads to is one it sent.
    #[tokio::test]
    async fn rejects_a_timeline_focused_past_its_entries() {
        rejects(
            Behavior::DrawsATimelineFocusedPastItsEntries,
            "clause 38: a timeline's `focus` is 2 beside 2 entries",
        )
        .await;
    }

    /// #2861: a window's entries stand in the whole it names.
    #[tokio::test]
    async fn rejects_a_timeline_whose_window_ends_past_its_total() {
        rejects(
            Behavior::DrawsATimelineEndingPastItsTotal,
            "clause 38: a timeline of 2 entries from `start` 28 ends past its `total` of 29",
        )
        .await;
    }

    /// #2861: so do a steps bar's.
    #[tokio::test]
    async fn rejects_a_steps_block_whose_window_ends_past_its_whole() {
        rejects(
            Behavior::DrawsStepsOfAWindowPastItsWhole,
            "clause 36: a steps block's window is 27 to 29 of 29",
        )
        .await;
    }

    /// #2865: a pass is told by its label.
    #[tokio::test]
    async fn rejects_a_loop_s_pass_without_a_label() {
        rejects(
            Behavior::DrawsAPassWithoutALabel,
            "clause 36: pass 1 of step \"Weigh\" has a blank label",
        )
        .await;
    }

    /// #2861: and the entries a file list's files come from.
    #[tokio::test]
    async fn rejects_a_file_list_whose_window_runs_backwards() {
        rejects(
            Behavior::DrawsAFileListOfAWindowBackwards,
            "clause 43: a file list's window is 4 to 3 of 5",
        )
        .await;
    }

    /// #2860: an entry's change says what it changed.
    #[tokio::test]
    async fn rejects_a_timeline_entry_s_change_without_a_name() {
        rejects(
            Behavior::DrawsATimelineWithAnUnnamedChange,
            "clause 38: a change of timeline entry 1 (\"Lift failed.\") has a blank name",
        )
        .await;
    }

    #[tokio::test]
    async fn accepts_well_spelled_search_aliases() {
        run(Behavior::DeclaresASearchAlias)
            .await
            .expect("aliases spelled as instance ids pass");
    }

    // -- clause 1: full sync ------------------------------------------------

    #[tokio::test]
    async fn rejects_a_do_nothing_adapter() {
        rejects(Behavior::Null, "no items").await;
    }

    #[tokio::test]
    async fn rejects_a_blank_source_id() {
        rejects(Behavior::BlankSourceId, "descriptor.id must not be blank").await;
    }

    /// An adapter named after one of knobas' own namespaces passes every other
    /// clause and then fails every real sync: the engine refuses the run
    /// outright. Catching it here is the difference between a red test in the
    /// adapter's own suite and a source that installs and never works.
    #[tokio::test]
    async fn rejects_a_source_id_knobas_keeps_for_itself() {
        rejects(
            Behavior::ReservedSourceId,
            "is a namespace knobas keeps for its own entities",
        )
        .await;
    }

    /// The id is also what a human types into the Add-source form and what
    /// every entity id this source writes is prefixed with, so free text is
    /// refused before it becomes immutable.
    #[tokio::test]
    async fn rejects_an_id_that_is_not_a_slug() {
        rejects(Behavior::NonSlugSourceId, "is not a usable instance id").await;
    }

    #[tokio::test]
    async fn rejects_a_foreign_namespace() {
        rejects(Behavior::ForeignNamespace, "not namespaced").await;
    }

    #[tokio::test]
    async fn rejects_an_ill_formed_item_id() {
        rejects(Behavior::IllFormedId, "does not survive a round trip").await;
    }

    #[tokio::test]
    async fn rejects_an_undeclared_kind() {
        rejects(
            Behavior::UndeclaredKind,
            "not declared in descriptor.entity_kinds",
        )
        .await;
    }

    // -- clause 2: incremental sync ------------------------------------------

    #[tokio::test]
    async fn rejects_an_adapter_that_ignores_the_cursor() {
        rejects(Behavior::IgnoresCursor, "incremental sync").await;
    }

    /// The other half of clause 2: an idle sync must not move the position.
    /// The engine's "this run changed nothing" test is exactly `no items and
    /// the same cursor`, so an adapter that fails this one quietly fills the
    /// activity log instead of failing anything.
    #[tokio::test]
    async fn rejects_an_adapter_whose_cursor_moves_while_idle() {
        rejects(
            Behavior::MovesTheCursorWhenIdle,
            "must return the cursor it was given",
        )
        .await;
    }

    // -- clauses 3 and 4: connection and fault classification -----------------

    /// The happy path of `test_connection` is what the Add-source flow runs
    /// first, so an adapter that cannot connect when nothing is wrong is
    /// caught here rather than by a user staring at a red dialog.
    #[tokio::test]
    async fn rejects_an_adapter_that_cannot_connect_when_nothing_is_wrong() {
        rejects(Behavior::FailsWhileHealthy, "test_connection must succeed").await;
    }

    #[tokio::test]
    async fn rejects_an_auth_failure_misclassified_by_test_connection() {
        rejects(
            Behavior::MisclassifiesAuthOnConnect,
            "test_connection must map an auth failure",
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_a_connectivity_failure_misclassified_by_test_connection() {
        rejects(
            Behavior::MisclassifiesReachOnConnect,
            "test_connection must map a connectivity failure",
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_an_auth_failure_misclassified_by_sync() {
        rejects(
            Behavior::MisclassifiesAuthOnSync,
            "sync must map an auth failure",
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_a_connectivity_failure_misclassified_by_sync() {
        rejects(
            Behavior::MisclassifiesReachOnSync,
            "sync must map a connectivity failure",
        )
        .await;
    }

    // -- clause 5: write ops --------------------------------------------------

    #[tokio::test]
    async fn rejects_an_unknown_write_op_identifier() {
        rejects(
            Behavior::UnknownWriteOpId,
            "is not a WriteOp identifier the SPI knows",
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_a_write_capability_with_no_write_ops() {
        rejects(
            Behavior::WriteCapabilityWithoutOps,
            "declares Capability::Write but lists no write_ops",
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_write_ops_without_the_write_capability() {
        rejects(
            Behavior::WriteOpsWithoutCapability,
            "but does not declare Capability::Write",
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_an_adapter_that_performs_an_undeclared_write() {
        rejects(
            Behavior::AcceptsUndeclaredWrite,
            "must be refused with SourceError::Protocol",
        )
        .await;
    }

    // -- clause 6: declared payload paths (#277) ------------------------------

    /// A declaration for a kind the adapter does not emit is a declaration
    /// nothing will ever read: no item carries that kind, so no reader ever
    /// looks it up, and the field it names silently misses for ever.
    #[tokio::test]
    async fn rejects_payload_paths_for_a_kind_the_adapter_does_not_emit() {
        rejects(
            Behavior::PayloadPathsForAKindItDoesNotEmit,
            "which is not one of descriptor.entity_kinds",
        )
        .await;
    }

    /// Readers take the first entry for a kind, so a second one is a
    /// declaration that does nothing -- and the two can disagree.
    #[tokio::test]
    async fn rejects_one_kinds_payload_paths_declared_twice() {
        rejects(Behavior::PayloadPathsForOneKindTwice, "declares kind").await;
    }

    /// The typo case, and the reason this clause exists at all. A path one key
    /// off resolves to nothing on every record for ever, and a path-driven
    /// read that misses is indistinguishable downstream from a source that
    /// says nothing -- so if the adapter's own corpus does not catch it here,
    /// nothing catches it.
    #[tokio::test]
    async fn rejects_a_path_into_an_object_that_does_not_have_that_key() {
        rejects(
            Behavior::MisspelledPayloadPath,
            "at a path no item of that kind resolves",
        )
        .await;
    }

    /// The same typo one segment earlier, which has no container anywhere in
    /// the corpus and would pass a clause that asked "does the object this key
    /// would sit in exist?" -- it does not, because the *previous* key is the
    /// wrong one. Asking instead "does some record show this path naming a key
    /// it does not have?" catches both, and a null still excuses neither the
    /// declaration nor a reader.
    #[tokio::test]
    async fn rejects_a_path_misspelled_before_its_last_segment() {
        rejects(
            Behavior::MisspelledPayloadPathAtTheRoot,
            "at a path no item of that kind resolves",
        )
        .await;
    }

    /// A path that stops one segment short lands on the object. `->>` would
    /// stringify it into a status called `{"name":"In Progress"}` -- a guess
    /// dressed as an observation, which is what the type checks refuse.
    #[tokio::test]
    async fn rejects_a_path_that_lands_on_an_object() {
        rejects(
            Behavior::PayloadPathOntoAnObject,
            "which leads to an object on this adapter's own item",
        )
        .await;
    }

    /// The same for a list: the array is found and the key inside its elements
    /// is not, so the rule that walks it finds nobody, for ever.
    #[tokio::test]
    async fn rejects_a_reviewer_entry_key_the_elements_do_not_carry() {
        rejects(
            Behavior::MisspelledReviewerEntry,
            "declares reviewers of kind \"ticket\" at a path no item of that kind resolves",
        )
        .await;
    }

    // -- clause 6 on the parent declaration (#595) ---------------------------
    //
    // The same rules as every other declared field, applied to `parent`: its
    // kind is one the adapter emits, its `at` leads to an object or an array
    // of objects, each name inside a parent leads to a string, and where
    // nothing of a kind resolved, no record names a key it does not have. A
    // wrong parent declaration otherwise surfaces only as an empty `under:`,
    // which looks exactly like an empty repo.

    #[tokio::test]
    async fn rejects_a_parent_of_a_kind_the_adapter_does_not_emit() {
        rejects(
            Behavior::ParentOfAKindItDoesNotEmit,
            "declares a parent of kind \"epic\" for kind \"ticket\", which is not one of \
             descriptor.entity_kinds",
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_a_parent_at_that_leads_to_a_string() {
        rejects(
            Behavior::ParentAtOntoAString,
            "declares parent of kind \"ticket\" at [\"fields\", \"status\", \"name\"], which \
             leads to a string",
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_a_parent_at_that_leads_to_an_array_of_strings() {
        rejects(
            Behavior::ParentAtOntoAnArrayOfStrings,
            "declares parent of kind \"ticket\" at [\"labels\"], which leads to an array that \
             is not all objects",
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_a_parent_at_a_key_the_records_do_not_have() {
        rejects(
            Behavior::MisspelledParentAt,
            "declares parent of kind \"ticket\" at a path no item of that kind resolves",
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_a_parent_name_key_the_parent_objects_do_not_carry() {
        rejects(
            Behavior::MisspelledParentName,
            "declares parent names of kind \"ticket\" at a path no item of that kind resolves",
        )
        .await;
    }

    // -- clause 6 on the state declaration (#666) ----------------------------
    //
    // A state's `at` leads to a string or a boolean, and a kind that declares
    // one must draw a chip on some record of the adapter's own corpus: a value
    // map that names nothing the source writes is a chip no row ever shows,
    // which looks exactly like a source with no state.

    #[tokio::test]
    async fn rejects_a_state_no_item_draws_a_chip_for() {
        rejects(
            Behavior::StateNoItemResolves,
            "declares state of kind \"ticket\", and no item of that kind draws a chip",
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_a_state_at_that_leads_to_an_object() {
        rejects(
            Behavior::StateOntoAnObject,
            "declares state of kind \"ticket\" at [\"fields\", \"status\"], which leads to an \
             object",
        )
        .await;
    }

    // -- the Builds frame (ADR-0022, #848) -------------------------------------

    #[tokio::test]
    async fn rejects_a_frame_kind_with_no_pipeline_path() {
        rejects(Behavior::FrameWithoutPipeline, "but no `pipeline` path").await;
    }

    #[tokio::test]
    async fn rejects_a_pipeline_with_no_name_path() {
        rejects(
            Behavior::PipelineWithoutName,
            "a pipeline but no `name` path",
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_a_trigger_at_a_key_no_record_has() {
        rejects(
            Behavior::TriggerAtAMissingKey,
            "declares trigger of kind \"ticket\" at a path no item of that kind resolves",
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_a_started_by_at_a_key_no_record_has() {
        rejects(
            Behavior::StartedByAtAMissingKey,
            "declares started_by of kind \"ticket\" at a path no item of that kind resolves",
        )
        .await;
    }

    /// A run a change or a schedule started names nobody (#961): a source
    /// that omits the key there is saying so, as TeamCity does for every VCS
    /// build, and is not judged by it.
    #[tokio::test]
    async fn accepts_a_started_by_absent_from_runs_nobody_started() {
        run(Behavior::StartedByOnRunsNobodyStarted)
            .await
            .expect("runs a change started name nobody");
    }

    /// The excuse is the trigger's, not the declaration's (#961): on runs
    /// whose declared trigger is a person, an absent `started_by` key is a
    /// misspelled path again.
    #[tokio::test]
    async fn rejects_a_started_by_absent_from_runs_a_person_started() {
        rejects(
            Behavior::StartedByOnRunsAPersonStarted,
            "declares started_by of kind \"ticket\" at a path no item of that kind resolves",
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_an_agent_at_a_key_no_record_has() {
        rejects(
            Behavior::AgentAtAMissingKey,
            "declares agent of kind \"ticket\" at a path no item of that kind resolves",
        )
        .await;
    }

    /// A run that ran no tests has no summary (#1448): TeamCity serves no
    /// `testOccurrences` on such a build, so its absence is not judged.
    #[tokio::test]
    async fn accepts_test_counts_absent_from_runs_without_tests() {
        run(Behavior::TestCountsOnRunsWithoutTests)
            .await
            .expect("a run that ran no tests has no test summary");
    }

    /// The excuse is the summary's, not the declaration's (#1448): where one
    /// count reads, a count missing beside it is a misspelled path.
    #[tokio::test]
    async fn rejects_a_test_count_missing_from_a_summary_that_reads() {
        rejects(
            Behavior::TestCountMissingFromASummary,
            "declares tests_passed of kind \"ticket\" at a path no item of that kind resolves",
        )
        .await;
    }

    /// A finished run is doing nothing now (#1004): TeamCity serves
    /// `running-info` only while a build runs, so its absence there is not
    /// judged.
    #[tokio::test]
    async fn accepts_a_current_step_absent_from_runs_not_in_flight() {
        run(Behavior::CurrentStepOnRunsNotInFlight)
            .await
            .expect("a finished run is doing nothing now");
    }

    /// The excuse is the run's, not the declaration's (#1004): on a run in
    /// flight, an absent `current_step` key is a misspelled path again.
    #[tokio::test]
    async fn rejects_a_current_step_absent_from_runs_in_flight() {
        rejects(
            Behavior::CurrentStepOnRunsInFlight,
            "declares current_step of kind \"ticket\" at a path no item of that kind resolves",
        )
        .await;
    }

    #[tokio::test]
    async fn accepts_a_response_time_with_a_fraction() {
        run(Behavior::ResponseTimeWithAFraction)
            .await
            .expect("a reading in milliseconds may carry a fraction");
    }

    #[tokio::test]
    async fn rejects_a_response_time_that_is_no_number() {
        rejects(
            Behavior::ResponseTimeThatIsNoNumber,
            "declares response_time of kind \"ticket\" at [\"key\"], which leads to a string",
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_a_base_at_a_key_no_record_has() {
        rejects(
            Behavior::BaseAtAMissingKey,
            "declares base of kind \"ticket\" at a path no item of that kind resolves",
        )
        .await;
    }

    // -- a ticket system's saved views (#1207, #2050) ---------------------------

    #[tokio::test]
    async fn rejects_a_saved_view_kind_with_no_query_path() {
        rejects(
            Behavior::SavedViewWithoutQuery,
            "a saved view but no `source_query` path",
        )
        .await;
    }

    #[tokio::test]
    async fn accepts_a_saved_view_kind_that_declares_its_paths() {
        run(Behavior::SavedViewWithItsPaths)
            .await
            .expect("a query, a board type, a sub-query and a sprint object");
    }

    #[tokio::test]
    async fn rejects_a_saved_view_whose_projects_key_names_no_config_property() {
        rejects(
            Behavior::SavedViewNamingNoProjectsKey,
            "declares config_projects \"projets\", which is not a property of config_schema",
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_a_saved_view_path_on_a_kind_that_is_not_a_saved_view() {
        rejects(
            Behavior::SavedViewPathOnNonSavedView,
            "declares view_kind, which only a saved_view kind declares",
        )
        .await;
    }

    #[test]
    fn rejects_a_saved_view_path_that_names_no_key_or_a_blank_one() {
        use knobas_spi_types::payload::{Frame, KindPaths, ListPath, PayloadPath};
        let mut d = TestSource {
            fault: Fault::None,
            behavior: Behavior::Good,
        }
        .descriptor();
        d.payload_paths = vec![KindPaths {
            kind: "board".into(),
            frame: Some(Frame::SavedView),
            view_query: vec![PayloadPath::default()],
            ..KindPaths::default()
        }];
        assert_eq!(
            super::check_saved_view_paths(&d).unwrap_err(),
            "kind \"board\" declares view_query [], which must name at least one key, none of them blank"
        );

        d.payload_paths[0].view_query = vec![PayloadPath::of(["query"])];
        d.payload_paths[0].view_keys = vec![ListPath {
            at: PayloadPath::of([" "]),
            entry: PayloadPath::default(),
        }];
        assert_eq!(
            super::check_saved_view_paths(&d).unwrap_err(),
            "kind \"board\" declares view_keys at [\" \"], which must name at least one key, none of them blank"
        );

        d.payload_paths[0].view_keys = vec![ListPath {
            at: PayloadPath::of(["keys"]),
            entry: PayloadPath::of([" "]),
        }];
        assert_eq!(
            super::check_saved_view_paths(&d).unwrap_err(),
            "kind \"board\" declares view_keys entry [\" \"], which must not contain a blank key"
        );

        d.payload_paths[0].view_keys = vec![ListPath {
            at: PayloadPath::of(["keys"]),
            entry: PayloadPath::default(),
        }];
        assert_eq!(super::check_saved_view_paths(&d), Ok(()));
    }

    // -- clause 32: the tones that count on the nav (#2741) -----------------

    #[test]
    fn a_kind_counts_on_the_nav_only_tones_its_state_map_draws() {
        use knobas_spi_types::payload::{KindPaths, PayloadPath, StatePath, StateValue};
        use knobas_spi_types::tone::Tone;
        let mut d = TestSource {
            fault: Fault::None,
            behavior: Behavior::Good,
        }
        .descriptor();
        let kind = d.entity_kinds[0].id.clone();
        d.payload_paths = vec![KindPaths {
            kind: kind.clone(),
            state: vec![StatePath {
                at: PayloadPath::of(["state"]),
                values: vec![
                    StateValue::of("waiting", Tone::Warn),
                    StateValue::of("failed", Tone::Err),
                ],
                ..StatePath::default()
            }],
            nav_counts: vec![Tone::Warn, Tone::Err],
            ..KindPaths::default()
        }];
        assert_eq!(super::check_nav_counts(&d), Ok(()));

        d.payload_paths[0].nav_counts = vec![Tone::Warn, Tone::Info];
        assert_eq!(
            super::check_nav_counts(&d).unwrap_err(),
            format!(
                "kind {kind:?} counts the tone \"info\" on the nav, which its state map does not draw"
            )
        );

        d.payload_paths[0].nav_counts = vec![Tone::Err, Tone::Err];
        assert_eq!(
            super::check_nav_counts(&d).unwrap_err(),
            format!("kind {kind:?} counts the tone \"err\" on the nav twice")
        );

        d.payload_paths[0].nav_counts = vec![Tone::Err];
        d.payload_paths[0].kind = "berth".into();
        assert_eq!(
            super::check_nav_counts(&d).unwrap_err(),
            "kind \"berth\" counts on the nav, and the descriptor declares no such kind"
        );
    }

    #[tokio::test]
    async fn rejects_saved_view_columns_that_are_no_array() {
        rejects(
            Behavior::SavedViewColumnsNotAList,
            "declares view_columns of kind \"ticket\" at [\"key\"], which leads to a string",
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_a_sprint_that_is_no_object() {
        rejects(
            Behavior::SprintThatIsNoObject,
            "declares sprint of kind \"ticket\" at [\"key\"], which leads to a string",
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_an_attachment_list_that_is_no_array_of_objects() {
        rejects(
            Behavior::AttachmentsThatAreNoList,
            "declares attachments of kind \"ticket\" at [\"key\"], which does not lead to an \
             array of objects",
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_a_thread_that_is_no_array_of_objects() {
        rejects(
            Behavior::CommentsThatAreNoList,
            "declares comments of kind \"ticket\" at [\"key\"], which does not lead to an \
             array of objects",
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_record_mentions_that_are_no_list() {
        rejects(
            Behavior::MentionsThatAreNoList,
            "declares mentions of kind \"ticket\" at [\"key\"], which leads to a string",
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_a_link_list_that_is_no_array_of_objects() {
        rejects(
            Behavior::LinksThatAreNoList,
            "declares links of kind \"ticket\" at [\"key\"], which does not lead to an \
             array of objects",
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_an_address_at_a_key_no_record_has() {
        rejects(
            Behavior::AddressAtAMissingKey,
            "declares address of kind \"ticket\" at a path no item of that kind resolves",
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_a_status_text_that_is_no_text() {
        rejects(
            Behavior::StatusTextThatIsNoText,
            "declares status_text of kind \"ticket\" at [\"labels\"], which leads to an array",
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_a_parent_key_no_parent_object_has() {
        rejects(
            Behavior::ParentKeyAtAMissingKey,
            "declares parent keys of kind \"ticket\" at a path no item of that kind resolves",
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_a_started_time_that_is_no_instant() {
        rejects(
            Behavior::StartedThatIsNoInstant,
            "declares started of kind \"ticket\" at [\"key\"], which leads to a string",
        )
        .await;
    }

    // -- clause 6 on a parent's own records (the deputy's ruling of
    // 2026-10-11 on #595) ----------------------------------------------------
    //
    // `under:` returns the parent itself by reading the children's declared
    // names off the parent's own record, so those names must resolve there
    // too. The conforming adapter's tickets carry `key` at their root, as the
    // epic objects inside them do.

    #[tokio::test]
    async fn rejects_parent_records_that_lack_the_name_their_children_give_them() {
        rejects(
            Behavior::ParentRecordsLackTheirName,
            "declares the parent's own names of kind \"ticket\" at a path no item of that kind \
             resolves",
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_a_parent_record_whose_name_is_not_a_string() {
        rejects(
            Behavior::ParentRecordsNameIsNotAString,
            "declares the parent's own names of kind \"ticket\" at [\"key\"], which leads to an \
             object on this adapter's own item",
        )
        .await;
    }

    // -- clause 6's two tolerances (#301) -------------------------------------
    //
    // Both are deliberate, both are documented on `check_payload_paths` and in
    // the §10.8 #277 entry, and until now neither was pinned. A tightening of
    // either would pass every other test in this module and fail only against a
    // live instance with the shape the tolerance exists for, which is the
    // unwitnessed-wire class. These two say out loud that the acceptance is the
    // contract: changing it is a decision, not a refactor.

    /// Tolerance 1 of clause 6, reproduced and documented by #301's merge
    /// review: **a kind the corpus never populates is asked nothing.**
    ///
    /// This adapter declares `gadget` in `entity_kinds` and gives it a
    /// declaration that is wrong in both of the ways clause 3 catches on a
    /// populated kind -- and emits no `gadget` item. The evidence clause 6
    /// weighs is gathered inside the walk over the corpus, so a kind with no
    /// items contributes none and nothing is asked of its declaration.
    ///
    /// Demanding instead that every declared kind be populated would fail a
    /// battery run against any instance that happens to have no build
    /// configurations -- the same move clause 3 refuses for an unassigned
    /// issue, and the property that makes this clause safe against a live
    /// instance. Clause 1 is what still holds here: `gadget` must at least be
    /// a kind the adapter declares it emits.
    #[tokio::test]
    async fn accepts_a_wrong_declaration_for_a_kind_the_corpus_never_populates() {
        run(Behavior::WrongPathsForAKindTheCorpusNeverPopulates)
            .await
            .expect(
                "a kind with no items in the corpus must be asked nothing about its declared \
                 paths -- an instance with none of that kind must certify",
            );
    }

    /// Tolerance 2 of clause 6, reproduced and documented by #301's merge
    /// review: **a candidate an earlier candidate resolves for is excused.**
    ///
    /// The candidates of one field share a single evidence slot across the
    /// corpus, so a second spelling that names a key no item has passes once
    /// the first has landed anywhere. Here that is `fields.status.nam` behind a
    /// working `fields.status.name`.
    ///
    /// The documented example is `fields.assignee.keyy` behind
    /// `fields.assignee.name`, and it is deliberately *not* what this fixture
    /// uses: its items leave `fields.assignee` explicitly null, so both
    /// candidates stop at that null and read as a source saying nothing --
    /// neither resolves, neither names a missing key, and per-candidate
    /// evidence would accept them too. That pair witnesses nothing here. The
    /// tolerance needs a field this corpus really resolves, and `status_name`
    /// is the one it has.
    ///
    /// Per-candidate evidence would fail the *second* spelling on every
    /// instance that uses the first, which is precisely the case a candidate
    /// list exists for. So a candidate list is certified as a whole, and the
    /// first candidate is the one clause 3 really pins.
    #[tokio::test]
    async fn accepts_a_later_candidate_an_earlier_one_resolves_for() {
        run(Behavior::ASecondCandidateNoItemResolves).await.expect(
            "a field's candidates are one adapter's alternative spellings and share one \
                 evidence slot -- a spelling this instance does not use must not fail it",
        );
    }

    /// The second tolerance as it reaches a parent's names, on the children's
    /// parent objects and on the parent's own records alike. A parent answers
    /// to every name that resolves (`resolve_names_as_parent` unions them), so
    /// a name no record carries is one `under:` can never reach the parent by
    /// -- but the deputy's ruling of 2026-10-11 on #595 put this rule "under
    /// the same two #301 tolerances", and per-name slots would be a
    /// tightening. If that is ever ruled, this test goes red first.
    #[tokio::test]
    async fn accepts_a_parent_name_an_earlier_name_resolves_for() {
        run(Behavior::ASecondParentNameNoRecordCarries)
            .await
            .expect("a parent's names share one evidence slot, as a field's candidates do");
    }

    // -- clause 7: sink failures ---------------------------------------------

    #[tokio::test]
    async fn rejects_an_adapter_that_swallows_a_sink_error() {
        rejects(
            Behavior::SwallowsSinkError,
            "must be propagated out of sync",
        )
        .await;
    }

    // -- clause 8: the reachable-transition read (#498) -----------------------

    /// The mirror image of `accepts_a_declared_write_op_without_calling_write`,
    /// and it exists for the same reason: the skip is control flow, so nothing
    /// else can witness it. This adapter declares `transition` and panics if
    /// its workflow is read; the battery accepting it is the proof the read was
    /// never made. Delete the guard and this goes red -- which is what stops
    /// the battery from asking a live Jira about an issue key no instance has,
    /// and being told "no such issue" in a shape it would then have to decide
    /// was a refusal.
    #[tokio::test]
    async fn accepts_an_adapter_that_answers_the_read() {
        run(Behavior::DeclaresTransition)
            .await
            .expect("an adapter with a workflow must pass clause 8 unread");
    }

    #[tokio::test]
    async fn rejects_a_source_with_no_workflow_that_answers_the_read() {
        rejects(
            Behavior::AnswersTheTransitionRead,
            "reachable_transitions must be refused",
        )
        .await;
    }

    /// A refusal that does not say who refused. The message is a real refusal
    /// -- `Protocol`, and it even says there is no workflow -- so only the
    /// naming clause can reject it, which is what makes this a test of that
    /// clause rather than of the one above.
    #[tokio::test]
    async fn rejects_a_refusal_that_does_not_name_the_adapter() {
        rejects(
            Behavior::RefusesTheReadAnonymously,
            "must name the adapter that has no workflow",
        )
        .await;
    }

    /// The ticket-system minimum and clause 8 agree (#1225): a ticket system
    /// that declares no `transition` claims the required read and answers it
    /// with a refusal by name, and one answering it with moves is refused.
    #[tokio::test]
    async fn accepts_a_read_only_ticket_system_that_refuses_its_transitions_read() {
        run(Behavior::ClaimsTicketSystem)
            .await
            .expect("a read-only ticket system refuses the read it claims");
    }

    #[tokio::test]
    async fn rejects_a_read_only_ticket_system_that_answers_its_transitions_read() {
        rejects(
            Behavior::ClaimsTicketSystemAndAnswersTheTransitionRead,
            "a ticket system that does not declare it claims the read and refuses it",
        )
        .await;
    }

    // -- clause 15: a ticket's fields (ADR-0054) ------------------------------

    /// Its `write` panics on any edit a conforming adapter would send, so
    /// the battery accepting it is proof clause 15 sent none.
    #[tokio::test]
    async fn accepts_a_ticket_system_that_edits_its_tickets() {
        run(Behavior::EditsTickets)
            .await
            .expect("a ticket system that declares edit_ticket and answers its fields");
    }

    #[tokio::test]
    async fn rejects_an_editing_adapter_that_answers_no_fields() {
        rejects(
            Behavior::EditsTicketsAnsweringNone,
            "must answer ticket_fields with Some",
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_fields_answered_without_the_edit() {
        rejects(
            Behavior::AnswersFieldsWithoutEdit,
            "does not declare \"edit_ticket\" must answer ticket_fields with None",
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_a_field_answer_that_breaks_the_rules() {
        rejects(
            Behavior::EditsTicketsWithAFaultyField,
            "field \"title\" is of kind \"number\"",
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_an_adapter_that_takes_an_empty_edit() {
        rejects(
            Behavior::EditsTicketsAcceptingAnEmptyEdit,
            "carrying nothing",
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_an_adapter_that_takes_an_unlisted_field() {
        rejects(
            Behavior::EditsTicketsAcceptingAnUnlistedField,
            "did not list (\"contract_battery_probe\")",
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_an_adapter_that_refuses_an_unlisted_field_without_naming_it() {
        rejects(
            Behavior::EditsTicketsRefusingAnUnlistedFieldVaguely,
            "must be refused by name",
        )
        .await;
    }

    /// Clause 15 asks a live ticket for its fields and skips a deleted one,
    /// and holds a live item of another kind to `None` (the final suite's
    /// mutants: either filter turned around went unseen, since the fake's
    /// one item is a live ticket).
    #[tokio::test]
    async fn clause_15_asks_live_tickets_and_holds_other_kinds_to_none() {
        let item = |key: &str, kind: &str, deleted: bool| SyncItem {
            entity: EntityRef::new("test", key),
            kind: kind.into(),
            title: "One".into(),
            body_text: String::new(),
            author: None,
            updated_at: None,
            payload: serde_json::json!({}),
            web_url: None,
            deleted,
        };
        let check = |items: Vec<SyncItem>| async move {
            tokio::spawn(async move {
                let source = TestSource {
                    fault: Fault::None,
                    behavior: Behavior::EditsTickets,
                };
                crate::contract::check_ticket_fields(&source, &source.descriptor(), &items).await;
            })
            .await
            .map_err(|err| {
                let payload = err.into_panic();
                payload
                    .downcast_ref::<String>()
                    .cloned()
                    .unwrap_or_default()
            })
        };
        // A deleted ticket, which the fake has no fields for, is not asked.
        check(vec![item("1", "ticket", false), item("9", "ticket", true)])
            .await
            .expect("a deleted ticket is not asked for its fields");
        // A live page the fake answers fields for is caught.
        let caught = check(vec![item("1", "page", false)])
            .await
            .expect_err("fields answered for a page are refused");
        assert!(caught.contains("and so not a ticket"), "{caught}");
        // A deleted one is not looked at.
        check(vec![item("1", "page", true)])
            .await
            .expect("a deleted page is not asked");
    }

    #[tokio::test]
    async fn rejects_an_adapter_that_takes_a_read_only_field() {
        rejects(
            Behavior::EditsTicketsAcceptingAReadOnlyField,
            "edit_ticket of \"priority\", which ticket_fields of test:1 lists read only",
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_a_searched_field_with_no_list() {
        rejects(
            Behavior::EditsTicketsWithoutOptions,
            "field \"assignee\" of test:1 is of kind \"search\"",
        )
        .await;
    }

    // -- clause 9: the source view (#661) ------------------------------------

    #[tokio::test]
    async fn accepts_an_adapter_that_draws_no_view() {
        run(Behavior::DrawsNoView)
            .await
            .expect("None is an answer: the adapter draws nothing for this kind");
    }

    #[tokio::test]
    async fn rejects_an_adapter_whose_view_of_its_own_entity_fails() {
        rejects(
            Behavior::FailsTheView,
            "must be answered with a view or with None",
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_a_view_whose_section_ids_repeat() {
        rejects(Behavior::RepeatsASectionId, "blank or repeated section id").await;
    }

    #[tokio::test]
    async fn rejects_a_deferred_section_that_does_not_answer_its_own_read() {
        rejects(
            Behavior::DefersASectionItCannotRead,
            "must answer its own read with exactly that section",
        )
        .await;
    }

    // -- the role data check on a seeded corpus (#1199) -----------------------

    fn source(behavior: Behavior) -> Box<dyn Source> {
        Box::new(TestSource {
            fault: Fault::None,
            behavior,
        })
    }

    /// A *Save* of the thing's speed and mode, made against what it holds.
    fn save_thing() -> WriteOp {
        WriteOp::SourceAction {
            entity: "test:thing".into(),
            id: "save_thing".into(),
            fields: [
                ("speed".to_owned(), "30".to_owned()),
                ("mode".to_owned(), "rush".to_owned()),
                (
                    crate::READ_FIELD.to_owned(),
                    r#"{"mode":"steady","speed":"25"}"#.to_owned(),
                ),
            ]
            .into(),
        }
    }

    #[tokio::test]
    async fn an_adapter_that_compares_every_field_refuses_a_moved_save() {
        super::refuses_a_moved_save(&*source(Behavior::ComparesASave), save_thing()).await;
    }

    #[tokio::test]
    #[should_panic(expected = "a save whose field \"mode\" the source holds as neither")]
    async fn an_adapter_that_compares_one_field_of_two_is_caught() {
        super::refuses_a_moved_save(&*source(Behavior::ComparesOneFieldOfASave), save_thing())
            .await;
    }

    #[tokio::test]
    #[should_panic(expected = "must be refused with SourceError::Moved")]
    async fn an_adapter_that_compares_nothing_is_caught() {
        super::refuses_a_moved_save(&*source(Behavior::ComparesNoFieldOfASave), save_thing()).await;
    }

    #[tokio::test]
    #[should_panic(expected = "is no save whose values as read the descriptor says it compares")]
    async fn an_adapter_that_declares_no_compared_save_is_not_asked() {
        super::refuses_a_moved_save(
            &*source(Behavior::PerformsAnUndeclaredDirectAction),
            save_thing(),
        )
        .await;
    }

    #[tokio::test]
    async fn a_ticket_system_whose_tickets_resolve_its_paths_fills_its_role() {
        super::fills_its_roles(&*source(Behavior::ClaimsTicketSystem)).await;
    }

    #[tokio::test]
    #[should_panic(expected = "role \"wiki\" is not shown filled")]
    async fn a_role_whose_kind_the_corpus_lacks_is_not_shown_filled() {
        super::fills_its_roles(&*source(Behavior::ClaimsWikiWithoutParent)).await;
    }

    // -- clause 10: role claims (#1193) ---------------------------------------

    #[tokio::test]
    async fn accepts_a_ticket_system_claim_its_tickets_fill() {
        run(Behavior::ClaimsTicketSystem)
            .await
            .expect("a ticket-system claim the tickets fill");
    }

    /// Pins the frame lookup: CI's kinds are named by the frame they
    /// declare, not by an id.
    #[tokio::test]
    async fn accepts_a_ci_claim_over_a_pipeline_and_a_run() {
        run(Behavior::ClaimsCi)
            .await
            .expect("a CI claim its pipeline and run fill");
    }

    #[tokio::test]
    async fn rejects_a_code_host_claim_without_a_repo_kind() {
        rejects(
            Behavior::ClaimsCodeHostWithoutItsKinds,
            r#"descriptor.roles: role "code-host" needs kind "repo""#,
        )
        .await;
    }

    /// Clause 10 holds the clone-URLs read (#1197) in its other direction: an
    /// address to clone from, declared by a source that claims no code host.
    #[tokio::test]
    async fn rejects_a_clone_address_without_a_code_host_claim() {
        rejects(
            Behavior::ClonesWithoutACodeHostClaim,
            r#"descriptor.roles: descriptor.clone_from names an address to clone from, and no "code-host" claim reads "clone_urls""#,
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_a_ticket_system_claim_whose_tickets_declare_no_priority() {
        rejects(
            Behavior::ClaimsTicketSystemWithoutPriority,
            r#"descriptor.roles: role "ticket-system" needs kind "ticket" to declare the path priority"#,
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_a_ci_claim_without_the_run_log_read() {
        rejects(
            Behavior::ClaimsCiWithoutRunLog,
            r#"descriptor.roles: role "ci" needs the read "run_log""#,
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_a_wiki_claim_whose_pages_declare_no_parent() {
        rejects(
            Behavior::ClaimsWikiWithoutParent,
            r#"descriptor.roles: role "wiki" needs kind "page" to declare the path parent"#,
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_a_monitoring_claim_whose_monitors_declare_no_state() {
        rejects(
            Behavior::ClaimsMonitoringWithoutState,
            r#"descriptor.roles: role "monitoring" needs kind "monitor" to declare the path status_name"#,
        )
        .await;
    }

    /// A custom role has no minimum: a claim namespaced to the adapter's own
    /// kind passes with no reads (#1201).
    #[tokio::test]
    async fn accepts_a_custom_role_namespaced_to_the_adapter() {
        run(Behavior::ClaimsItsCustomRole)
            .await
            .expect("a custom role of the adapter's own kind");
    }

    /// No other adapter fills a custom role (ADR-0029): adapter `test` may not
    /// claim `other-adapter:thing`.
    #[tokio::test]
    async fn rejects_a_custom_role_namespaced_to_another_adapter() {
        rejects(
            Behavior::ClaimsAnotherAdaptersCustomRole,
            r#"descriptor.roles: role "other-adapter:thing" is neither a built-in role (code-host, ticket-system, ci, wiki, monitoring, passwords) nor a custom role named "test:<name>""#,
        )
        .await;
    }

    // -- clause 11: source actions (#1194) --------------------------------------

    /// The conforming adapter's declared action is never performed: its
    /// `write` panics on it, as the declared-op guard of clause 5 is pinned.
    #[tokio::test]
    async fn accepts_a_declared_source_action_without_performing_it() {
        run(Behavior::DeclaresASourceAction)
            .await
            .expect("an adapter that refuses only the actions it does not declare must pass");
    }

    #[tokio::test]
    async fn rejects_an_adapter_that_performs_a_source_action_it_did_not_declare() {
        rejects(
            Behavior::PerformsAnUndeclaredSourceAction,
            "a source action descriptor.source_actions does not declare must be refused",
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_source_actions_without_the_source_action_op() {
        rejects(
            Behavior::SourceActionsWithoutTheOp,
            "descriptor.source_actions declares [\"add_label\"] but write_ops does not list \"source_action\"",
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_the_source_action_op_with_no_source_actions() {
        rejects(
            Behavior::SourceActionOpWithoutActions,
            "write_ops lists \"source_action\" but descriptor.source_actions declares none",
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_a_source_action_declared_twice() {
        rejects(
            Behavior::RepeatsASourceAction,
            "descriptor.source_actions has a blank or repeated id \"add_label\"",
        )
        .await;
    }

    /// A source action is a write outside **every** role's vocabulary
    /// (ADR-0029), so no role's minimum may name it.
    #[test]
    fn no_role_names_the_source_action() {
        for min in crate::role::MINIMUMS {
            assert!(
                !min.writes.contains(&crate::SOURCE_ACTION),
                "role {:?} names source_action",
                min.role
            );
        }
    }

    /// Every probe answers a delivery whose target field the op really has
    /// (ADR-0006, amended 2026-10-19), and `WriteOp::target` reads that
    /// field: a `TargetField::Parent` on a variant with no `parent` would
    /// order and hold the write against nothing. That
    /// every variant has a probe and a delivery at all is the compiler's to
    /// say, through the no-wildcard matches; this test cannot see a missing
    /// variant, only a duplicated probe.
    #[test]
    fn every_write_op_answers_a_delivery_whose_target_it_carries() {
        use knobas_spi_types::delivery::TargetField;
        let known = super::known_write_ops("test");
        let mut identifiers = std::collections::BTreeSet::new();
        for (id, op) in &known {
            assert!(identifiers.insert(*id), "{id} has two probes");
            let field = match op.delivery().target {
                TargetField::Entity => "entity",
                TargetField::Parent => "parent",
                TargetField::Repository => "repo",
            };
            let wire = serde_json::to_value(op).expect("an op serialises");
            let fields = wire
                .as_object()
                .and_then(|variant| variant.values().next())
                .expect("an op is externally tagged");
            assert!(
                fields[field].as_str().is_some_and(|t| !t.is_empty()),
                "{id}: its delivery names `{field}` as the target, which it does not carry"
            );
            assert_eq!(
                Some(op.target()),
                fields[field].as_str(),
                "{id}: `target` reads another field than its delivery names"
            );
        }
    }

    // -- clause 13: the refresh (ADR-0031) -------------------------------------

    #[tokio::test]
    async fn accepts_an_adapter_that_reads_its_items_back_as_it_synced_them() {
        run(Behavior::Refreshes)
            .await
            .expect("an adapter that refreshes faithfully must pass");
    }

    /// ADR-0047: a kind `refresh` does not read, walked with what stands
    /// under it, counts as refreshed.
    #[tokio::test]
    async fn accepts_an_adapter_that_walks_its_items_with_what_stands_under_them() {
        run(Behavior::WalksUnder)
            .await
            .expect("a walk that finds nothing on an unchanged source must pass");
    }

    /// Clause 2's rule for the walk: from the position a run just left on an
    /// unchanged source, a walk that finds things would rewrite rows on every
    /// press.
    #[tokio::test]
    async fn rejects_a_walk_that_finds_what_did_not_change() {
        rejects(
            Behavior::WalksUnderFindingWhatDidNotChange,
            "a walk from the run's own position must find nothing",
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_a_walk_that_moves_the_position_finding_nothing() {
        rejects(
            Behavior::WalksUnderMovingThePosition,
            "emitted nothing but moved the position",
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_a_refresh_without_the_capability() {
        rejects(
            Behavior::RefreshesWithoutTheCapability,
            "does not declare Capability::Refresh",
        )
        .await;
    }

    /// A kind the descriptor says is refreshed and the refresh does not
    /// read: the detail would draw *Refresh* for a press that runs the
    /// source (#2146).
    #[tokio::test]
    async fn rejects_a_kind_declared_refreshed_that_the_refresh_does_not_offer() {
        rejects(
            Behavior::DeclaresRefreshAndOffersNone,
            "declares kind \"ticket\" refreshed but refresh answered NotOffered",
        )
        .await;
    }

    /// The other direction: a kind declared not refreshed that the refresh
    /// reads all the same draws *Sync now* for an item it could read.
    #[tokio::test]
    async fn rejects_a_refresh_of_a_kind_declared_not_refreshed() {
        rejects(
            Behavior::RefreshesAKindDeclaredNotRefreshed,
            "but the descriptor declares kind \"ticket\" not refreshed",
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_the_capability_without_a_refresh() {
        rejects(
            Behavior::DeclaresRefreshForNoKind,
            "declares Capability::Refresh but refresh answered NotOffered",
        )
        .await;
    }

    #[tokio::test]
    async fn rejects_a_refresh_under_another_title() {
        rejects(Behavior::RefreshesAnotherTitle, "answered another title").await;
    }

    /// The declared path, not only the title: a status read back differently
    /// is a ticket that moves column when it is refreshed.
    #[tokio::test]
    async fn rejects_a_refresh_that_disagrees_at_a_declared_path() {
        rejects(
            Behavior::RefreshesAnotherStatus,
            "disagrees with the sync at the declared path",
        )
        .await;
    }

    /// What the engine asks once the mirror holds the item (#2778): handed
    /// the payload the sync wrote for an item the source still has, the
    /// answer is the sync's, not one marked dropped.
    #[tokio::test]
    async fn rejects_a_refresh_with_the_payload_that_disagrees_with_the_sync() {
        rejects(
            Behavior::RefreshesWithThePayloadAsDropped,
            "refresh_with_payload of test:1 disagrees with the sync at the declared path",
        )
        .await;
    }

    /// What the app asks once the mirror holds the item (#2808, clause
    /// 34): handed the payload the sync wrote for an item the source still
    /// has, the view is the one `view` draws, not one drawn as dropped.
    #[tokio::test]
    async fn rejects_a_view_with_the_payload_that_draws_a_live_item_as_dropped() {
        rejects(
            Behavior::ViewsWithThePayloadAsDropped,
            "view_with_payload of test:1, an item the source still has, must draw the sections \
             view draws",
        )
        .await;
    }

    /// The rail drawn from the mirror handed its counts (#2826, clause 42)
    /// draws what the records alone draw where the counts are theirs.
    #[tokio::test]
    async fn accepts_a_rail_drawn_with_the_counts_of_its_records() {
        run(Behavior::DrawsItsRailWithCounts)
            .await
            .expect("the rail counted from the counts is the rail counted from the records");
    }

    #[tokio::test]
    async fn rejects_a_rail_drawn_with_counts_unlike_its_records() {
        rejects(
            Behavior::DrawsItsRailWithCountsUnlikeItsRecords,
            "clause 42: rail_draw_with_counts of page \"test:thing\"",
        )
        .await;
    }

    /// A page's list drawn from the mirror handed its counts (#3060, clause
    /// 55) draws what the records alone draw where the counts are theirs:
    /// `DrawsItsRailWithCounts` draws its list from both, alike.
    #[tokio::test]
    async fn rejects_a_list_drawn_with_counts_unlike_its_records() {
        rejects(
            Behavior::DrawsItsListWithCountsUnlikeItsRecords,
            "clause 55: page_draw_with_counts of page \"test:thing\"'s list",
        )
        .await;
    }

    /// What a backfill asks once a position is stored (#2821, clause 40):
    /// handed the position it discards, the walk is still from the top, so
    /// it hands again every item the full sync emitted.
    #[tokio::test]
    async fn rejects_a_backfill_that_walks_from_the_position_it_discards() {
        rejects(
            Behavior::BackfillsFromTheDiscardedPosition,
            "sync_anew, handed the position the full sync returned, must hand test:1 again",
        )
        .await;
    }

    /// A position the adapter cannot go on from is said, with a reason
    /// (#3145, clause 60).
    #[tokio::test]
    async fn rejects_a_position_refused_without_a_word() {
        for behavior in [
            Behavior::FailsOnAPositionUnsaid,
            Behavior::RefusesAPositionBlankly,
        ] {
            rejects(
                behavior,
                "clause 60: sync, handed a position it did not write, fails",
            )
            .await;
        }
    }

    #[tokio::test]
    async fn accepts_a_position_refused_with_a_word() {
        run(Behavior::RefusesAPosition)
            .await
            .expect("it says why before it fails");
    }

    #[tokio::test]
    async fn rejects_a_refresh_that_answers_a_live_item_gone() {
        rejects(
            Behavior::RefreshesALiveItemAsGone,
            "but the sync emitted it live",
        )
        .await;
    }

    /// Every write a role's vocabulary names is a `WriteOp` the SPI knows, so
    /// a typo in a minimum is a red test and not a write no source can offer.
    #[test]
    fn every_role_write_is_a_known_write_op() {
        let known = super::known_write_ops("test");
        for min in crate::role::MINIMUMS {
            for write in min.writes {
                assert!(
                    known.iter().any(|(id, _)| id == write),
                    "role {:?} names the write {write:?}, which is no WriteOp identifier",
                    min.role
                );
            }
        }
    }
}

/// Clause 16's fakes (ADR-0056): a password manager with two folders, three
/// entries (one with a code key, one it may not read) and one way to break
/// each rule.
#[cfg(test)]
mod password_tests {
    use super::{KeySink, check_passwords};
    use crate::passwords::{
        self, CommentRules, EntryHead, EntryRecord, FieldRecord, FolderRecord, Offers,
        OtpAlgorithm, OtpInfo, OtpKey, SecretAnswer, SecretAsk, SecretText, Write, WriteKind,
        Written,
    };
    use crate::{Cursor, Sink, Source, SourceDescriptor, SourceError};
    use knobas_spi_types::entity::EntityRef;

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Pw {
        Conforming,
        /// Rule 1: a raw key beside the record.
        RawKeyInPayload,
        /// Rule 2: the code key left in a custom field's value.
        KeyInAField,
        /// Rule 3: a key handed over and the record saying nothing.
        KeyWithoutOtp,
        /// Rule 3, the other way: the record says a code and no key came.
        OtpWithoutKey,
        /// Rule 4: a field the record keeps hidden put in the body text.
        HiddenFieldInBody,
        /// Rule 5: the password not offered.
        PasswordNotOffered,
        /// Rule 6: a folder answers a password.
        FolderAnswers,
        /// Rule 7: no claim, and a secret answered all the same.
        UnclaimedAnswers,
        /// Rule 8: an undeclared write sent and answered.
        UndeclaredWriteSent,
        /// Rule 9: a code key found in a format the descriptor does not
        /// declare.
        UndeclaredOtpFormat,
    }

    const KEY: &str = "JBSWY3DPEHPK3PXP";

    struct Vault(Pw);

    #[async_trait::async_trait]
    impl Source for Vault {
        fn descriptor(&self) -> SourceDescriptor {
            let claimed = self.0 != Pw::UnclaimedAnswers;
            SourceDescriptor {
                id: "vault".into(),
                adapter_kind: "vault".into(),
                name: "Vault".into(),
                capabilities: vec![],
                adapter_version: "1".into(),
                auth_methods: vec![],
                accepts_account: false,
                min_sync_interval_secs: 60,
                write_ops: vec![],
                entity_kinds: passwords::kind_infos(true),
                config_schema: serde_json::json!({}),
                payload_paths: passwords::payload_paths(),
                roles: if claimed {
                    vec![crate::role::RoleClaim::new(
                        passwords::PASSWORDS,
                        [passwords::READ_SECRET],
                    )]
                } else {
                    vec![]
                },
                source_actions: vec![],
                clone_from: vec![],
                url_forms: vec![],
                code_pages: None,
                mirror_listings: Vec::new(),
                web_sign_in: None,
                web_links: None,
                tree_shape: None,
                tree_sections: None,
                held_shape: None,
                direct_actions: Vec::new(),
                compares_read: Vec::new(),
                credential_spelling: None,
                undeclared_reasons: Default::default(),
                by_hand_by_default: true,
                search_aliases: Vec::new(),
                passwords: claimed.then(|| Offers {
                    one_time_codes: true,
                    writes: vec![WriteKind::SetPassword],
                    otp_formats: vec![passwords::OtpFormat {
                        id: "keepass".into(),
                        keeper: "KeePass 2.47+, built in".into(),
                        field: "TimeOtp-Secret-Base32".into(),
                        form: "The key in Base32".into(),
                    }],
                    ..Offers::default()
                }),
            }
        }

        async fn test_connection(&self) -> Result<crate::ConnectionInfo, SourceError> {
            Ok(crate::ConnectionInfo::default())
        }

        async fn sync(
            &self,
            _cursor: Option<Cursor>,
            sink: &mut (dyn Sink + Send),
        ) -> Result<Cursor, SourceError> {
            let folder = FolderRecord {
                name: "Payments".into(),
                parent: None,
                path: vec![],
                comment: CommentRules::default(),
                can_add: true,
            };
            sink.item(passwords::folder_item("vault", "f1", &folder))
                .await?;
            let head = |key: &str, title: &str| EntryHead {
                source: "vault".into(),
                key: key.into(),
                title: title.into(),
                updated_at: None,
            };
            let mut coded = EntryRecord {
                username: Some("payout_svc".into()),
                folder: Some("vault:f1".into()),
                fields: vec![
                    FieldRecord {
                        name: "Port".into(),
                        value: Some("5432".into()),
                    },
                    FieldRecord {
                        name: "PIN".into(),
                        value: None,
                    },
                ],
                otp: Some(OtpInfo {
                    format: if self.0 == Pw::UndeclaredOtpFormat {
                        "tray_totp".into()
                    } else {
                        "keepass".into()
                    },
                    digits: 6,
                    period: 30,
                    algorithm: OtpAlgorithm::Sha1,
                }),
                can_read: true,
                ..EntryRecord::default()
            };
            if self.0 == Pw::KeyInAField {
                coded.fields.push(FieldRecord {
                    name: "Seed".into(),
                    value: Some(KEY.to_lowercase()),
                });
            }
            if self.0 == Pw::KeyWithoutOtp {
                coded.otp = None;
            }
            let mut item = passwords::entry_item(head("e1", "payout db"), &coded);
            if self.0 == Pw::RawKeyInPayload {
                item.payload["CustomUserFields"] = serde_json::json!({"Port": "5432"});
            }
            if self.0 == Pw::HiddenFieldInBody {
                item.body_text.push_str("\nPIN: 4711");
            }
            sink.item(item).await?;
            if self.0 != Pw::OtpWithoutKey {
                sink.otp_key(
                    &EntityRef::new("vault", "e1"),
                    OtpKey {
                        secret: SecretText::new(KEY),
                        digits: 6,
                        period: 30,
                        algorithm: OtpAlgorithm::Sha1,
                    },
                )
                .await;
            }
            let plain = EntryRecord {
                address: Some("https://wiki".into()),
                can_read: true,
                ..EntryRecord::default()
            };
            sink.item(passwords::entry_item(head("e2", "wiki admin"), &plain))
                .await?;
            let locked = EntryRecord {
                can_read: false,
                ..EntryRecord::default()
            };
            sink.item(passwords::entry_item(head("e3", "root"), &locked))
                .await?;
            Ok("tree".into())
        }

        async fn write(&self, _op: crate::WriteOp) -> Result<crate::WriteReceipt, SourceError> {
            Err(SourceError::protocol("no queued writes"))
        }

        async fn reachable_transitions(&self, _entity: &str) -> Result<Vec<String>, SourceError> {
            Err(SourceError::protocol("no workflow"))
        }

        async fn view(
            &self,
            _entity: &str,
            _section: Option<&str>,
        ) -> Result<Option<crate::view::SourceView>, SourceError> {
            Ok(None)
        }

        async fn read_secret(&self, ask: &SecretAsk) -> Result<SecretAnswer, SourceError> {
            let is_entry = ask.entity.starts_with("vault:e");
            Ok(match self.0 {
                Pw::UnclaimedAnswers => SecretAnswer::Value(SecretText::new("hunter2")),
                Pw::PasswordNotOffered => SecretAnswer::NotOffered,
                Pw::FolderAnswers => SecretAnswer::Value(SecretText::new("hunter2")),
                _ if is_entry => SecretAnswer::Value(SecretText::new("hunter2")),
                _ => SecretAnswer::NotOffered,
            })
        }

        async fn passwords_write(&self, write: Write) -> Result<Written, SourceError> {
            let declared = self
                .descriptor()
                .passwords
                .is_some_and(|o| o.writes(write.kind()));
            if declared || self.0 == Pw::UndeclaredWriteSent {
                return Ok(Written::default());
            }
            Err(passwords::undeclared("vault", write.kind()))
        }
    }

    async fn clause(behaviour: Pw) {
        let source = Vault(behaviour);
        let d = source.descriptor();
        let mut sink = KeySink::default();
        source.sync(None, &mut sink).await.unwrap();
        check_passwords(&source, &d, &sink.items, &sink.keys).await;
    }

    /// Rule 2 looks for a key of four characters or more, in any case, and
    /// not for a shorter one, which a title holds by chance.
    #[test]
    fn rule_2_looks_for_keys_of_four_characters_or_more() {
        let key = |secret: &str| crate::passwords::OtpKey {
            secret: SecretText::new(secret),
            digits: 6,
            period: 30,
            algorithm: OtpAlgorithm::Sha1,
        };
        let item = |title: &str| crate::SyncItem {
            entity: crate::EntityRef::new("vault", "e1"),
            kind: "entry".into(),
            title: title.into(),
            body_text: String::new(),
            author: None,
            updated_at: None,
            payload: serde_json::json!({}),
            web_url: None,
            deleted: false,
        };
        let items = [item("Root ABCD login")];
        let four = [("vault:e1".to_owned(), key("abcd"))];
        assert_eq!(
            crate::contract::leaked_key(&four, &items).map(|(e, _)| e),
            Some("vault:e1")
        );
        let three = [("vault:e1".to_owned(), key("bcd"))];
        assert_eq!(
            crate::contract::leaked_key(&three, &items).map(|(e, _)| e),
            None
        );
        let absent = [("vault:e1".to_owned(), key("wxyz"))];
        assert_eq!(
            crate::contract::leaked_key(&absent, &items).map(|(e, _)| e),
            None
        );
    }

    /// The key sink keeps what a run said it walked whole, beside its keys,
    /// as `Walking` does: a test reads both off one run.
    #[tokio::test]
    async fn the_key_sink_keeps_the_kinds_walked_whole() {
        let mut sink = KeySink::default();
        crate::Sink::walked_whole(&mut sink, "entry").await;
        crate::Sink::walked_whole(&mut sink, "folder").await;
        assert_eq!(sink.whole, ["entry", "folder"]);
    }

    #[tokio::test]
    async fn a_conforming_password_source_passes_clause_16() {
        clause(Pw::Conforming).await;
    }

    #[tokio::test]
    #[should_panic(expected = "clause 17 rule 1")]
    async fn rule_1_a_key_beside_the_record() {
        clause(Pw::RawKeyInPayload).await;
    }

    #[tokio::test]
    #[should_panic(expected = "clause 17 rule 2")]
    async fn rule_2_a_code_key_left_in_a_field() {
        clause(Pw::KeyInAField).await;
    }

    #[tokio::test]
    #[should_panic(expected = "clause 17 rule 3")]
    async fn rule_3_a_key_the_record_does_not_mention() {
        clause(Pw::KeyWithoutOtp).await;
    }

    #[tokio::test]
    #[should_panic(expected = "clause 17 rule 3")]
    async fn rule_3_a_code_with_no_key() {
        clause(Pw::OtpWithoutKey).await;
    }

    #[tokio::test]
    #[should_panic(expected = "clause 17 rule 4")]
    async fn rule_4_a_hidden_field_in_the_body_text() {
        clause(Pw::HiddenFieldInBody).await;
    }

    #[tokio::test]
    #[should_panic(expected = "clause 17 rule 5")]
    async fn rule_5_a_password_not_offered() {
        clause(Pw::PasswordNotOffered).await;
    }

    #[tokio::test]
    #[should_panic(expected = "clause 17 rule 6")]
    async fn rule_6_a_folder_that_answers_a_password() {
        clause(Pw::FolderAnswers).await;
    }

    #[tokio::test]
    #[should_panic(expected = "clause 17 rule 7")]
    async fn rule_7_a_source_with_no_claim_that_answers_a_secret() {
        clause(Pw::UnclaimedAnswers).await;
    }

    #[tokio::test]
    #[should_panic(expected = "clause 17 rule 9")]
    async fn rule_9_a_code_key_in_a_format_the_descriptor_does_not_declare() {
        clause(Pw::UndeclaredOtpFormat).await;
    }

    #[tokio::test]
    #[should_panic(expected = "clause 17 rule 8")]
    async fn rule_8_an_undeclared_write_that_was_sent() {
        clause(Pw::UndeclaredWriteSent).await;
    }
}

#[cfg(test)]
mod tree_shape_tests {
    use super::check_tree_shape;
    use crate::tree::{PullShape, TreeShape};
    use knobas_spi_types::entity::EntityRef;

    fn shape() -> TreeShape {
        TreeShape {
            repository: "repo",
            default_branch: &["default_branch"],
            branch: "branch",
            branch_name: &["name"],
            branch_commit: &["head_sha"],
            pull: Some(PullShape {
                kind: "pr",
                head: &["head"],
                state: &["state"],
                open: "open",
            }),
        }
    }

    fn item(key: &str, kind: &str, payload: serde_json::Value) -> crate::SyncItem {
        crate::SyncItem {
            entity: EntityRef::new("s", key),
            kind: kind.into(),
            title: key.into(),
            body_text: String::new(),
            author: None,
            updated_at: None,
            payload,
            web_url: None,
            deleted: false,
        }
    }

    fn corpus() -> Vec<crate::SyncItem> {
        vec![
            item("r", "repo", serde_json::json!({"default_branch": "main"})),
            item(
                "r@main",
                "branch",
                serde_json::json!({"name": "main", "head_sha": "4f1c"}),
            ),
            item("r@gone", "branch", serde_json::json!({"name": "gone"})),
            item(
                "r#1",
                "pr",
                serde_json::json!({"head": "topic", "state": "open"}),
            ),
        ]
    }

    #[test]
    fn a_shape_the_source_answers_and_its_records_hold_passes() {
        assert_eq!(
            check_tree_shape(&shape().declared(), Some(shape()), &corpus()),
            Ok(())
        );
        assert_eq!(
            check_tree_shape(&shape().declared(), Some(shape()), &[]),
            Ok(()),
            "a kind the corpus does not hold is not weighed"
        );
    }

    #[test]
    fn a_shape_the_source_does_not_answer_fails() {
        let error = check_tree_shape(&shape().declared(), None, &corpus()).unwrap_err();
        assert!(error.contains("tree_shape answers None"), "{error}");
        let mut other = shape();
        other.branch_commit = &["commit", "id"];
        let error = check_tree_shape(&shape().declared(), Some(other), &corpus()).unwrap_err();
        assert!(error.contains("not the declared"), "{error}");
    }

    #[test]
    fn a_path_onto_no_string_fails_naming_it() {
        let mut corpus = corpus();
        corpus[1].payload["head_sha"] = serde_json::json!({"id": "4f1c"});
        let error = check_tree_shape(&shape().declared(), Some(shape()), &corpus).unwrap_err();
        assert!(
            error.contains("branch_commit") && error.contains("s:r@main"),
            "{error}"
        );

        let mut corpus = self::corpus();
        corpus[0].payload = serde_json::json!({"default": "main"});
        let error = check_tree_shape(&shape().declared(), Some(shape()), &corpus).unwrap_err();
        assert!(
            error.contains("default_branch") && error.contains("no string"),
            "{error}"
        );

        let mut corpus = self::corpus();
        corpus[3].payload["state"] = serde_json::json!(1);
        let error = check_tree_shape(&shape().declared(), Some(shape()), &corpus).unwrap_err();
        assert!(error.contains("pull.state"), "{error}");
    }
}

#[cfg(test)]
mod held_shape_tests {
    use super::check_held_shape;
    use crate::held::HeldShape;
    use knobas_spi_types::entity::EntityRef;

    fn shape() -> HeldShape {
        HeldShape {
            kind: "pr",
            section: "files",
            state: &["state"],
            open: "open",
            base: &["merge_base"],
            head: &["head", "sha"],
            count: Some(&["review_comments"]),
        }
    }

    fn item(key: &str, kind: &str, payload: serde_json::Value) -> crate::SyncItem {
        crate::SyncItem {
            entity: EntityRef::new("s", key),
            kind: kind.into(),
            title: key.into(),
            body_text: String::new(),
            author: None,
            updated_at: None,
            payload,
            web_url: None,
            deleted: false,
        }
    }

    fn corpus() -> Vec<crate::SyncItem> {
        vec![
            item("r", "repo", serde_json::json!({"name": "r"})),
            item(
                "r#1",
                "pr",
                serde_json::json!({"state": "open", "merge_base": "4f1c", "head": {"sha": "9b3e"}, "review_comments": 2}),
            ),
            item("r#2", "pr", serde_json::json!({"state": "closed"})),
        ]
    }

    #[test]
    fn a_shape_the_source_answers_and_its_records_hold_passes() {
        assert_eq!(
            check_held_shape(&shape().declared(), Some(shape()), &corpus()),
            Ok(())
        );
        assert_eq!(
            check_held_shape(&shape().declared(), Some(shape()), &[]),
            Ok(()),
            "a kind the corpus does not hold is not weighed"
        );
    }

    #[test]
    fn a_shape_the_source_does_not_answer_fails() {
        let error = check_held_shape(&shape().declared(), None, &corpus()).unwrap_err();
        assert!(error.contains("held_shape answers None"), "{error}");
        let mut other = shape();
        other.section = "diff";
        let error = check_held_shape(&shape().declared(), Some(other), &corpus()).unwrap_err();
        assert!(error.contains("not the declared"), "{error}");
    }

    #[test]
    fn a_path_onto_what_the_pass_cannot_read_fails_naming_it() {
        let mut corpus = corpus();
        corpus[1].payload["head"] = serde_json::json!("9b3e");
        let error = check_held_shape(&shape().declared(), Some(shape()), &corpus).unwrap_err();
        assert!(
            error.contains("head") && error.contains("nothing"),
            "{error}"
        );

        let mut corpus = self::corpus();
        corpus[1].payload["merge_base"] = serde_json::json!(7);
        let error = check_held_shape(&shape().declared(), Some(shape()), &corpus).unwrap_err();
        assert!(
            error.contains("base") && error.contains("s:r#1") && error.contains("not on a string"),
            "{error}"
        );

        let mut corpus = self::corpus();
        corpus[1].payload["review_comments"] = serde_json::json!("2");
        assert_eq!(
            check_held_shape(&shape().declared(), Some(shape()), &corpus),
            Ok(()),
            "a count may be text"
        );
        corpus[1].payload["review_comments"] = serde_json::json!([2]);
        let error = check_held_shape(&shape().declared(), Some(shape()), &corpus).unwrap_err();
        assert!(error.contains("count"), "{error}");
    }
}

#[cfg(test)]
mod tree_sections_tests {
    use super::check_tree_sections;
    use crate::view::{
        Block, Crumb, DeclaredTreeSections, EntryKind, SourceView, TreeEntry, TreeSections,
        ViewSection,
    };
    use knobas_spi_types::entity::EntityRef;

    /// A tree whose top holds `docs/` and `README.md`, each opening by the
    /// ids `opens` spells.
    struct Tree {
        opens: (&'static str, &'static str),
        /// The file's id answers a listing instead of the file.
        file_lists: bool,
    }

    fn view(block: Block) -> SourceView {
        SourceView::new(vec![ViewSection {
            id: "files".into(),
            title: "Files".into(),
            count: None,
            deferred: false,
            blocks: vec![block],
        }])
    }

    fn listing(entries: Vec<TreeEntry>) -> Block {
        Block::Tree {
            trail: vec![Crumb {
                name: "repo".into(),
                section: "files".into(),
            }],
            entries,
            truncated: false,
            url: None,
            paths: None,
            commit: None,
            read_alone: None,
        }
    }

    #[async_trait::async_trait]
    impl crate::Source for Tree {
        fn descriptor(&self) -> crate::SourceDescriptor {
            unimplemented!("not read by the clause")
        }
        async fn test_connection(&self) -> Result<crate::ConnectionInfo, crate::SourceError> {
            unimplemented!("not read by the clause")
        }
        async fn sync(
            &self,
            _cursor: Option<crate::Cursor>,
            _sink: &mut (dyn crate::Sink + Send),
        ) -> Result<crate::Cursor, crate::SourceError> {
            unimplemented!("not read by the clause")
        }
        async fn write(
            &self,
            _op: crate::WriteOp,
        ) -> Result<crate::WriteReceipt, crate::SourceError> {
            unimplemented!("not read by the clause")
        }
        async fn reachable_transitions(
            &self,
            _entity: &str,
        ) -> Result<Vec<String>, crate::SourceError> {
            unimplemented!("not read by the clause")
        }
        async fn view(
            &self,
            _entity: &str,
            section: Option<&str>,
        ) -> Result<Option<SourceView>, crate::SourceError> {
            let entry = |name: &str, kind| TreeEntry {
                name: name.into(),
                kind,
                size: None,
                section: Some(format!("opens:{name}")),
            };
            let (dir, file) = self.opens;
            Ok(match section {
                None => Some(view(listing(vec![
                    entry("docs", EntryKind::Dir),
                    entry("README.md", EntryKind::File),
                ]))),
                Some(id) if id == format!("{dir}docs") => Some(view(listing(Vec::new()))),
                Some(id) if id == format!("{file}README.md") && self.file_lists => {
                    Some(view(listing(Vec::new())))
                }
                Some(id) if id == format!("{file}README.md") => Some(view(Block::File {
                    trail: Vec::new(),
                    path: "README.md".into(),
                    text: "# hi".into(),
                    language: None,
                    size: 4,
                    truncated: false,
                    binary: false,
                    url: None,
                    sha: None,
                    commit: None,
                })),
                Some(_) => None,
            })
        }
        fn view_standing(&self, _: &str, _: Option<&str>) -> crate::view::Standing {
            crate::view::Standing::Live
        }
    }

    fn repo() -> Vec<crate::SyncItem> {
        vec![crate::SyncItem {
            entity: EntityRef::new("s", "r"),
            kind: "repo".into(),
            title: "r".into(),
            body_text: String::new(),
            author: None,
            updated_at: None,
            payload: serde_json::json!({}),
            web_url: None,
            deleted: false,
        }]
    }

    fn declared() -> DeclaredTreeSections {
        DeclaredTreeSections {
            kinds: vec!["repo".into()],
            sections: TreeSections {
                dir: "files:".into(),
                file: "file:".into(),
            },
        }
    }

    #[tokio::test]
    async fn a_file_and_a_folder_open_by_the_declared_spellings() {
        let tree = Tree {
            opens: ("files:", "file:"),
            file_lists: false,
        };
        assert_eq!(
            check_tree_sections(&tree, &declared(), &repo()).await,
            Ok(())
        );
        assert_eq!(
            check_tree_sections(&tree, &declared(), &[]).await,
            Ok(()),
            "a kind the corpus does not hold is not weighed"
        );
    }

    #[tokio::test]
    async fn a_spelling_the_source_does_not_open_fails_naming_it() {
        let file = Tree {
            opens: ("files:", "blob:"),
            file_lists: false,
        };
        let error = check_tree_sections(&file, &declared(), &repo())
            .await
            .unwrap_err();
        assert!(error.contains("\"file:README.md\""), "{error}");
        let dir = Tree {
            opens: ("tree:", "file:"),
            file_lists: false,
        };
        let error = check_tree_sections(&dir, &declared(), &repo())
            .await
            .unwrap_err();
        assert!(error.contains("\"files:docs\""), "{error}");
        let listed = Tree {
            opens: ("files:", "file:"),
            file_lists: true,
        };
        let error = check_tree_sections(&listed, &declared(), &repo())
            .await
            .unwrap_err();
        assert!(error.contains("opens no file"), "{error}");
    }
}

#[cfg(test)]
mod mirror_listing_tests {
    use super::check_mirror_listings;
    use crate::mirror::MirrorListing;
    use knobas_spi_types::entity::EntityRef;

    fn item(key: &str, kind: &str) -> crate::SyncItem {
        crate::SyncItem {
            entity: EntityRef::new("quay", key),
            kind: kind.to_owned(),
            title: key.to_owned(),
            body_text: String::new(),
            author: None,
            updated_at: None,
            payload: serde_json::json!({}),
            web_url: None,
            deleted: false,
        }
    }

    fn branches() -> Vec<MirrorListing> {
        vec![MirrorListing {
            kind: "repo".to_owned(),
            section: Some("branches".to_owned()),
            holds: "branch".to_owned(),
        }]
    }

    const KINDS: [&str; 2] = ["repo", "branch"];

    #[test]
    fn a_source_answering_its_declaration_passes() {
        let items = [
            item("harbour/quay-ops", "repo"),
            item("harbour/quay-ops@main", "branch"),
        ];
        let answered =
            |_: &str, section: Option<&str>| (section == Some("branches")).then_some("branch");
        assert_eq!(
            check_mirror_listings(&branches(), &KINDS, &items, &answered),
            Ok(())
        );
    }

    #[test]
    fn a_source_answering_otherwise_for_a_record_of_the_kind_fails_naming_it() {
        let items = [item("harbour/quay-ops", "repo")];
        let error = check_mirror_listings(&branches(), &KINDS, &items, &|_, _| None).unwrap_err();
        assert!(error.contains("quay:harbour/quay-ops"), "{error}");
        assert!(error.contains("answers None"), "{error}");
        let error =
            check_mirror_listings(&branches(), &KINDS, &items, &|_, _| Some("repo")).unwrap_err();
        assert!(error.contains("not the declared \"branch\""), "{error}");
    }

    #[test]
    fn a_declaration_out_of_its_rules_fails_before_any_record_is_asked() {
        let error =
            check_mirror_listings(&branches(), &["repo"], &[], &|_, _| unreachable!()).unwrap_err();
        assert!(error.contains("holds \"branch\""), "{error}");
    }
}
