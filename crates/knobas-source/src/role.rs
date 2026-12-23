//! Roles: what a source must provide for the shell to draw a surface for it
//! (ADR-0029, `CONTEXT.md` **Role**, issue #1193).
//!
//! A descriptor claims roles ([`SourceDescriptor::roles`]); each built-in
//! role is stated here as a [`Minimum`]: the kinds a source emits, the
//! declared paths each kind carries, the live reads it answers, and the
//! writes it may offer. Each write is optional and declared on its own, in
//! [`SourceDescriptor::write_ops`] as every write is. [`check`] holds a
//! descriptor's claims to the minimums, statically: it reads the descriptor
//! and nothing else, which is the install-time check of ADR-0028.
//! [`contract::battery`](crate::contract::battery) runs it as clause 10, and
//! its clause 6 then holds the declared paths to the adapter's own records.
//!
//! **Frozen once landed.** Changing a minimum, or adding a role, is a §10.8
//! entry (ADR-0029).
//!
//! A read is named by an identifier, like a write. Where the SPI has a
//! method for it the identifier is the method's name (`run_log`,
//! `reachable_transitions`); the code-host reads are answered by
//! [`Source::view`](crate::Source::view)'s blocks (a diff, a tree, a file)
//! and `doc_content` by the adapter's [`DocProjection`](crate::docs::DocProjection),
//! so for those the identifier is the claim that the adapter draws them.
//! `clone_urls` (#1197) is answered by the descriptor's
//! [`clone_from`](SourceDescriptor::clone_from): which typed address of the
//! instance a repository is cloned from (ADR-0023), which [`check`] holds to
//! the claim and to the config schema.

use knobas_spi_types::payload::{Frame, KindPaths};

use crate::SourceDescriptor;

pub mod data;

/// The code host: repositories, branches, pull requests and commits.
pub const CODE_HOST: &str = "code-host";
/// The ticket system: tickets and their workflow.
pub const TICKET_SYSTEM: &str = "ticket-system";
/// CI: ADR-0022's Builds frame.
pub const CI: &str = "ci";
/// The wiki: ADR-0022's Docs frame.
pub const WIKI: &str = "wiki";
/// Monitoring: monitors, whose samples knobas keeps.
pub const MONITORING: &str = "monitoring";
/// Passwords: a password manager's entries and folders (ADR-0056).
pub const PASSWORDS: &str = crate::passwords::PASSWORDS;

/// One role a source claims.
///
/// `role` is a built-in role ([`CODE_HOST`], [`TICKET_SYSTEM`], [`CI`],
/// [`WIKI`], [`MONITORING`]) or a **custom role** namespaced to the adapter
/// kind that declares it (`grafana:dashboard-host`). `reads` names the live
/// reads the source answers for the role: every read the role requires, and
/// whichever of its optional reads the source has. A custom role has no
/// reads of its own; its view is the `view` read. A custom role may declare
/// its [`page`](Self::page) (spec #2719, ADR-0066).
///
/// Plain serde data, like everything crossing the SPI (spec §3a).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "sources.ts")]
pub struct RoleClaim {
    pub role: String,
    /// The live reads the source answers for the role, by identifier
    /// (`run_log`).
    #[serde(default)]
    pub reads: Vec<String>,
    /// The custom role's [adapter page](RolePage) (spec #2719, #2725,
    /// ADR-0066): a section of the nav, shared by every source that fills
    /// the role. Only a custom role of the adapter has one, at most one
    /// ([`check_pages`]). `#[serde(default)]` and left out when `None`, so a
    /// descriptor that predates it -- an external adapter's built against
    /// `knobas:adapter` before 1.9.0 among them, whose page the host drops --
    /// decodes and encodes as before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub page: Option<RolePage>,
}

impl RoleClaim {
    /// `RoleClaim::new(CI, ["run_log"])`.
    pub fn new<'a>(role: &str, reads: impl IntoIterator<Item = &'a str>) -> Self {
        Self {
            role: role.to_owned(),
            reads: reads.into_iter().map(str::to_owned).collect(),
            page: None,
        }
    }

    /// The claim with its role's page, named `name` (#2725).
    #[must_use]
    pub fn with_page(mut self, name: &str) -> Self {
        self.page = Some(RolePage {
            name: name.to_owned(),
            state_keys: Vec::new(),
            pace: None,
            draws: Vec::new(),
            rail_draws: Vec::new(),
            tab_draws: std::collections::BTreeMap::new(),
            item_draws: std::collections::BTreeMap::new(),
        });
        self
    }

    /// The claim with its role's page, named `name`, whose view state has
    /// `keys` (#2729).
    #[must_use]
    pub fn with_page_state_keys(mut self, name: &str, keys: &[&str]) -> Self {
        self.page = Some(RolePage {
            name: name.to_owned(),
            state_keys: keys.iter().map(|&key| key.to_owned()).collect(),
            pace: None,
            draws: Vec::new(),
            rail_draws: Vec::new(),
            tab_draws: std::collections::BTreeMap::new(),
            item_draws: std::collections::BTreeMap::new(),
        });
        self
    }

    /// The claim with its page read again at `pace` by default (#2742).
    /// Nothing for a claim with no page.
    #[must_use]
    pub fn with_page_pace(mut self, pace: crate::page::Pace) -> Self {
        if let Some(page) = self.page.as_mut() {
            page.pace = Some(pace);
        }
        self
    }

    /// The claim with its page drawn from the mirror's records of `kinds`
    /// (#2738). Nothing for a claim with no page.
    #[must_use]
    pub fn with_page_draws(mut self, kinds: &[&str]) -> Self {
        if let Some(page) = self.page.as_mut() {
            page.draws = kinds.iter().map(|&kind| kind.to_owned()).collect();
        }
        self
    }

    /// The subset of `draws` handed to rail draws. Nothing for a claim with no
    /// page.
    #[must_use]
    pub fn with_page_rail_draws(mut self, kinds: &[&str]) -> Self {
        if let Some(page) = self.page.as_mut() {
            page.rail_draws = kinds.iter().map(|&kind| kind.to_owned()).collect();
        }
        self
    }

    /// The subset of `draws` handed to list draws when the `"tab"` view-state
    /// key equals `tab` (`""` for the default tab). Nothing for a claim with
    /// no page.
    #[must_use]
    pub fn with_page_tab_draws(mut self, tab: &str, kinds: &[&str]) -> Self {
        if let Some(page) = self.page.as_mut() {
            page.tab_draws.insert(
                tab.to_owned(),
                kinds.iter().map(|&kind| kind.to_owned()).collect(),
            );
        }
        self
    }

    /// The extra kinds from `draws` handed beside a shown item of `kind` (in
    /// addition to the item, its parent, `opens_at.with` children, and
    /// `opens_at.beside` records). Nothing for a claim with no page.
    #[must_use]
    pub fn with_page_item_draws(mut self, kind: &str, kinds: &[&str]) -> Self {
        if let Some(page) = self.page.as_mut() {
            page.item_draws.insert(
                kind.to_owned(),
                kinds.iter().map(|&kind| kind.to_owned()).collect(),
            );
        }
        self
    }
}

/// A custom role's page (spec #2719, #2725, ADR-0066): what its adapter
/// declares of it as a constant. The page's addresses and their views are
/// reads of the source; this is what knobas knows without asking.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "sources.ts")]
pub struct RolePage {
    /// The name the page's nav entry carries, and the install preview
    /// shows: not blank, at most [`PAGE_NAME_MAX`] characters.
    pub name: String,
    /// The keys of the page's view state (#2729): the open tab, the pills,
    /// the search, what is picked, each a word the adapter chooses. knobas
    /// keeps the view state in the address and hands every read only these
    /// keys ([`PageAddress::kept`](crate::page::PageAddress::kept)); a key
    /// named nowhere here is dropped. Each is at most [`STATE_KEY_MAX`]
    /// lowercase letters, digits, `-` and `_`, named once, at most
    /// [`STATE_KEYS_MAX`] of them. Left out when empty. Not `keys`: the
    /// keyboard's keys are the shell's, and an adapter declares none
    /// (ADR-0066).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<String>>", optional)]
    pub state_keys: Vec<String>,
    /// How often the page is read again while it is shown (#2742,
    /// ADR-0067): the source's default pace, which the *Live* control marks
    /// and the reader may change per source. `None` is
    /// [`Pace::FALLBACK`](crate::page::Pace::FALLBACK). Left out when unset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub pace: Option<crate::page::Pace>,
    /// The kinds whose mirror records the page's draws with no network are
    /// handed (#2738, ADR-0042): how an address names the records it draws
    /// from. Every address of the page is drawn from the live records of
    /// these kinds of its source, newest first, at most
    /// [`PAGE_DRAW_RECORDS`](crate::page::PAGE_DRAW_RECORDS) of each kind
    /// (#2823), as the sync wrote them ([`Source::page_draw`](crate::Source::page_draw)).
    /// Each a kind the descriptor declares, named once. Empty, the default,
    /// is a page knobas draws nothing of from the mirror: it waits for the
    /// source, as before. Left out when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<String>>", optional)]
    pub draws: Vec<String>,
    /// Subset of [`draws`](Self::draws) handed to rail draws. Empty falls back
    /// to [`draws`](Self::draws). Left out when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<String>>", optional)]
    pub rail_draws: Vec<String>,
    /// Subset of [`draws`](Self::draws) handed to list draws, keyed by the
    /// `"tab"` view-state value (`""` for the default tab). Unlisted tabs fall
    /// back to [`draws`](Self::draws). Left out when empty.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    #[ts(optional, type = "Record<string, string[]>")]
    pub tab_draws: std::collections::BTreeMap<String, Vec<String>>,
    /// Extra kinds from [`draws`](Self::draws) handed beside a shown item (in
    /// addition to the item, its parent, `opens_at.with` children, and
    /// `opens_at.beside` records), keyed by the item's kind. Unlisted kinds
    /// fall back to [`draws`](Self::draws). Left out when empty.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    #[ts(optional, type = "Record<string, string[]>")]
    pub item_draws: std::collections::BTreeMap<String, Vec<String>>,
}

/// The most characters a page's name has: what the nav entry has room for.
pub const PAGE_NAME_MAX: usize = 32;

/// The most characters a key of a page's view state has (#2729).
pub const STATE_KEY_MAX: usize = 32;

/// The most keys a page's view state has (#2729).
pub const STATE_KEYS_MAX: usize = 16;

/// A descriptor's pages are each a custom role's of its own adapter, one per
/// role, with a name that is not blank and at most [`PAGE_NAME_MAX`]
/// characters (#2725, ADR-0066). Static, like [`check`]: install holds it
/// as its *pages* rule, and the battery as clause 29. It runs before
/// [`check`] at install, so a page on another adapter's role or on a role
/// claimed twice is refused for its page.
///
/// # Errors
///
/// A sentence naming the role, the page and the fault.
pub fn check_pages(descriptor: &SourceDescriptor) -> Result<(), String> {
    let mut seen: Vec<(&str, &str)> = Vec::new();
    for claim in &descriptor.roles {
        let Some(page) = &claim.page else { continue };
        let (role, name) = (claim.role.as_str(), page.name.as_str());
        if minimum(role).is_some() {
            return Err(format!(
                "role {role:?} declares the page {name:?}, and only a custom role has a page"
            ));
        }
        if !is_custom(role, &descriptor.adapter_kind) {
            return Err(format!(
                "role {role:?} declares the page {name:?}, and it is no custom role of adapter \
                 {kind:?} ({kind}:<name>)",
                kind = descriptor.adapter_kind
            ));
        }
        if let Some((_, first)) = seen.iter().find(|(other, _)| *other == role) {
            return Err(format!(
                "role {role:?} declares two pages, {first:?} and {name:?}; a role has one"
            ));
        }
        if name.trim().is_empty() {
            return Err(format!("role {role:?} declares a page with a blank name"));
        }
        let length = name.chars().count();
        if length > PAGE_NAME_MAX {
            return Err(format!(
                "role {role:?} declares the page {name:?}, whose name is {length} characters; a \
                 page's name is at most {PAGE_NAME_MAX}"
            ));
        }
        check_keys(role, name, &page.state_keys)?;
        check_draws(role, name, &page.draws, descriptor)?;
        check_surface_draws(role, name, page, descriptor)?;
        seen.push((role, name));
    }
    Ok(())
}

/// The kinds a page is drawn from are the descriptor's, each named once
/// (#2738).
fn check_draws(
    role: &str,
    name: &str,
    draws: &[String],
    descriptor: &SourceDescriptor,
) -> Result<(), String> {
    for (n, kind) in draws.iter().enumerate() {
        if !descriptor
            .entity_kinds
            .iter()
            .any(|declared| declared.id == *kind)
        {
            return Err(format!(
                "role {role:?}'s page {name:?} is drawn from kind {kind:?}, which the \
                 descriptor does not declare"
            ));
        }
        if draws[..n].contains(kind) {
            return Err(format!(
                "role {role:?}'s page {name:?} names kind {kind:?} to draw from twice"
            ));
        }
    }
    Ok(())
}

/// Every surface-specific draw subset names kinds from `page.draws`, each once.
fn check_surface_draws(
    role: &str,
    name: &str,
    page: &RolePage,
    descriptor: &SourceDescriptor,
) -> Result<(), String> {
    let check_subset = |surface: &str, kinds: &[String]| -> Result<(), String> {
        for (n, kind) in kinds.iter().enumerate() {
            if !page.draws.contains(kind) {
                return Err(format!(
                    "role {role:?}'s page {name:?}'s {surface} names kind {kind:?}, which is not \
                     in its draws"
                ));
            }
            if kinds[..n].contains(kind) {
                return Err(format!(
                    "role {role:?}'s page {name:?}'s {surface} names kind {kind:?} twice"
                ));
            }
        }
        Ok(())
    };
    check_subset("rail_draws", &page.rail_draws)?;
    for (tab, kinds) in &page.tab_draws {
        check_subset(&format!("tab_draws[{tab:?}]"), kinds)?;
    }
    for (item_kind, kinds) in &page.item_draws {
        if !descriptor
            .entity_kinds
            .iter()
            .any(|declared| declared.id == *item_kind)
        {
            return Err(format!(
                "role {role:?}'s page {name:?}'s item_draws names item kind {item_kind:?}, which \
                 the descriptor does not declare"
            ));
        }
        check_subset(&format!("item_draws[{item_kind:?}]"), kinds)?;
    }
    Ok(())
}

/// A page's view-state keys are short words, each named once (#2729).
fn check_keys(role: &str, name: &str, keys: &[String]) -> Result<(), String> {
    let at = format!("role {role:?}'s page {name:?} names");
    if keys.len() > STATE_KEYS_MAX {
        return Err(format!(
            "{at} {} keys of its view state; a page names at most {STATE_KEYS_MAX}",
            keys.len()
        ));
    }
    for (n, key) in keys.iter().enumerate() {
        let word = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_';
        if key.is_empty() || key.chars().count() > STATE_KEY_MAX || !key.chars().all(word) {
            return Err(format!(
                "{at} the key {key:?}; a key of the view state is 1 to {STATE_KEY_MAX} \
                 lowercase letters, digits, '-' and '_'"
            ));
        }
        if keys[..n].contains(key) {
            return Err(format!("{at} the key {key:?} twice"));
        }
    }
    Ok(())
}

/// How a minimum names a kind: by its id, or by the [`Frame`] a kind declares
/// (TeamCity's `build_config` is a pipeline, Jira's `jira_view` a saved view).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KindOf {
    Id(&'static str),
    Frame(Frame),
}

/// A declared path a minimum requires: a field of [`KindPaths`], named as it
/// serializes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    StatusName,
    Priority,
    Assignee,
    IssueType,
    Labels,
    ProjectKey,
    /// Any parent.
    Parent,
    /// A parent of this kind: a branch's repo.
    ParentOf(&'static str),
    State,
    Reviewers,
    Merged,
    Head,
    /// The branch a pull request is opened into (#1227).
    Base,
    Commit,
    DefaultBranch,
    Name,
    Pipeline,
    Number,
    Branch,
    Started,
    Finished,
    /// A monitor's response time in milliseconds (#1224).
    ResponseTime,
    /// A saved view's query, in the source's own language (#2050).
    SourceQuery,
    /// A saved view's board type (#2050).
    BoardType,
    /// The query a saved view narrows its own with (#2050).
    SubQuery,
    /// A saved view's active sprint, an object (#2050).
    Sprint,
    /// A ticket's description as the source wrote it (#2308).
    Description,
}

impl Field {
    /// The [`KindPaths`] field this is, as it serializes.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Field::StatusName => "status_name",
            Field::Priority => "priority",
            Field::Assignee => "assignee",
            Field::IssueType => "issue_type",
            Field::Labels => "labels",
            Field::ProjectKey => "project_key",
            Field::Parent | Field::ParentOf(_) => "parent",
            Field::State => "state",
            Field::Reviewers => "reviewers",
            Field::Merged => "merged",
            Field::Head => "head",
            Field::Base => "base",
            Field::Commit => "commit",
            Field::DefaultBranch => "default_branch",
            Field::Name => "name",
            Field::Pipeline => "pipeline",
            Field::Number => "number",
            Field::Branch => "branch",
            Field::Started => "started",
            Field::Finished => "finished",
            Field::ResponseTime => "response_time",
            Field::SourceQuery => "source_query",
            Field::BoardType => "board_type",
            Field::SubQuery => "sub_query",
            Field::Sprint => "sprint",
            Field::Description => "description",
        }
    }

    /// Whether `paths` declares this field: at least one candidate, and for
    /// [`Field::ParentOf`] one whose parent is of that kind.
    #[must_use]
    pub fn declared_in(self, paths: &KindPaths) -> bool {
        !data::needs_of(self, paths).1.is_empty()
    }

    fn describe(self) -> String {
        match self {
            Field::ParentOf(kind) => format!("parent (a {kind:?})"),
            other => other.name().to_owned(),
        }
    }
}

/// One kind a role requires, the declared paths it must carry, and the ones
/// it may: what a reader of the kind reads, and nothing else (#2050).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KindMinimum {
    pub kind: KindOf,
    pub paths: &'static [Field],
    /// The paths the role reads when the kind declares them, and does
    /// without when it does not: a saved view's board type, sub-query and
    /// sprint. Never refused for being missing; the battery's clause 6 still
    /// holds what is declared to the adapter's records.
    pub optional_paths: &'static [Field],
}

/// A built-in role's minimum.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Minimum {
    pub role: &'static str,
    pub kinds: &'static [KindMinimum],
    /// The kinds a source filling this role may emit beside them (#1207): a
    /// ticket system's saved views. A source that emits one is held to its
    /// paths as to a required kind's; one that emits none still fills the
    /// role.
    pub optional_kinds: &'static [KindMinimum],
    /// The reads every claim of this role declares.
    pub reads: &'static [&'static str],
    /// The reads a claim may declare beside them.
    pub optional_reads: &'static [&'static str],
    /// The role's write vocabulary, as [`WriteOp`](crate::WriteOp)
    /// identifiers. Each is optional, and a source offers one by declaring
    /// it in `write_ops`.
    pub writes: &'static [&'static str],
}

const fn kind(id: &'static str, paths: &'static [Field]) -> KindMinimum {
    KindMinimum {
        kind: KindOf::Id(id),
        paths,
        optional_paths: &[],
    }
}

impl KindMinimum {
    const fn with_optional(self, optional_paths: &'static [Field]) -> Self {
        KindMinimum {
            optional_paths,
            ..self
        }
    }
}

const fn frame(frame: Frame, paths: &'static [Field]) -> KindMinimum {
    KindMinimum {
        kind: KindOf::Frame(frame),
        paths,
        optional_paths: &[],
    }
}

/// The six built-in roles' minimums (spec #1192, ADR-0029, ADR-0056).
pub const MINIMUMS: &[Minimum] = &[
    Minimum {
        role: CODE_HOST,
        kinds: &[
            kind("repo", &[]),
            kind(
                "branch",
                &[Field::ParentOf("repo"), Field::Commit, Field::DefaultBranch],
            ),
            kind(
                "pr",
                &[
                    Field::ParentOf("repo"),
                    Field::State,
                    Field::Head,
                    Field::Base,
                    Field::Commit,
                    Field::Reviewers,
                    Field::Merged,
                ],
            ),
            kind("commit", &[Field::ParentOf("repo"), Field::Commit]),
        ],
        optional_kinds: &[],
        reads: &[
            "pull_request_diff",
            "commit_diff",
            "repository_tree",
            "file_contents",
            "line_threads",
            "clone_urls",
        ],
        optional_reads: &[],
        writes: &[
            "create_branch",
            "create_pull_request",
            "comment",
            "approve",
            "submit_review",
            "merge_pull_request",
            "edit_pull_request",
            "update_pull_request_branch",
            "delete_branch",
            "commit_file",
            // A diff's threads and the Reviewers panel (spec #2234 step 6d,
            // #2277, #2303): typed, since the shell draws them itself.
            "reply_to_thread",
            "resolve_thread",
            "request_reviewers",
        ],
    },
    Minimum {
        role: TICKET_SYSTEM,
        kinds: &[kind(
            "ticket",
            &[
                Field::StatusName,
                Field::Priority,
                Field::Assignee,
                Field::IssueType,
                Field::Labels,
                Field::Parent,
                Field::ProjectKey,
            ],
        )
        // The description the ticket's reader draws, by the kind's declared
        // `markup` (#2308). Optional: a ticket system with no description
        // still fills the role, and its reader draws none.
        .with_optional(&[Field::Description])],
        // Saved views (#1207, ADR-0029): Jira's boards and filters. The kind
        // is named by its frame, as CI's are, so the projection
        // (`knobas_sync::saved_views`) keys on the frame and not on an
        // adapter's kind id. It reads the view's query, board type, sub-query
        // and sprint at these declared paths (#2050), and its kind, id,
        // effective query, columns and keys at the optional `view_*` paths
        // (#2709), at no key of its own choosing: the query is what the
        // Tickets screen says decides the view, so a saved-view kind must say
        // where it is.
        optional_kinds: &[KindMinimum {
            optional_paths: &[Field::BoardType, Field::SubQuery, Field::Sprint],
            ..frame(Frame::SavedView, &[Field::SourceQuery])
        }],
        // Required of every ticket system, and answered with a refusal by
        // name by one that declares no `transition` (#1225): a read-only
        // ticket system has no moves to offer. The battery's clause 8 holds
        // both halves.
        reads: &["reachable_transitions"],
        // *Make an editable copy* of a saved view (#1208); what a ticket
        // lets a person change (ADR-0054), read exactly when `edit_ticket`
        // is declared (`check`).
        optional_reads: &[TRANSLATE_QUERY, TICKET_FIELDS],
        writes: &[
            "transition",
            "comment",
            "create_ticket",
            "log_work",
            "edit_ticket",
        ],
    },
    Minimum {
        role: CI,
        kinds: &[
            frame(Frame::Pipeline, &[Field::Name, Field::Pipeline]),
            frame(
                Frame::Run,
                &[
                    Field::Pipeline,
                    Field::State,
                    Field::Number,
                    Field::Branch,
                    Field::Started,
                    Field::Finished,
                ],
            ),
        ],
        optional_kinds: &[],
        reads: &["run_log"],
        optional_reads: &[
            "pipeline_settings",
            "older_runs",
            "run_tests",
            "test_history",
            "run_artifacts",
            "artifact_preview",
            "artifact_bytes",
            "download",
            "run_chain",
        ],
        writes: &["run_build", "rerun_build", "trigger_build", "set_parameter"],
    },
    Minimum {
        role: WIKI,
        kinds: &[kind(
            crate::docs::PAGE_KIND,
            &[Field::ProjectKey, Field::Parent],
        )],
        optional_kinds: &[],
        reads: &["doc_content"],
        optional_reads: &[],
        writes: &["create_page", "update_page", "comment"],
    },
    Minimum {
        role: MONITORING,
        // The state and the response time its samples are taken from
        // (#1224, ADR-0029).
        kinds: &[kind("monitor", &[Field::StatusName, Field::ResponseTime])],
        optional_kinds: &[],
        reads: &[],
        optional_reads: &[],
        writes: &["create_monitor", "pause_monitor", "resume_monitor"],
    },
    Minimum {
        role: PASSWORDS,
        // An entry sits in a folder where the source has folders; a manager
        // with none emits no folder kind and still fills the role. The
        // record is fixed by the role (`passwords::EntryRecord`), so no other
        // path is read.
        kinds: &[kind(crate::passwords::ENTRY_KIND, &[]).with_optional(&[Field::Parent])],
        optional_kinds: &[kind(crate::passwords::FOLDER_KIND, &[]).with_optional(&[Field::Parent])],
        reads: &[crate::passwords::READ_SECRET],
        optional_reads: &[
            crate::passwords::ENTRY_HISTORY,
            crate::passwords::ENTRY_ATTACHMENTS,
            crate::passwords::ACCESS_STATE,
        ],
        // No queued write: a change to an entry is a direct write
        // (`passwords::Write`), which is not a `WriteOp`.
        writes: &[],
    },
];

/// The minimum of a built-in role, `None` for any other name.
#[must_use]
pub fn minimum(role: &str) -> Option<&'static Minimum> {
    MINIMUMS.iter().find(|m| m.role == role)
}

/// Why a descriptor's role claims were refused. Each names the one item that
/// is missing or wrong, which is what an adapter author reads first.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ClaimError {
    #[error(
        "role {role:?} is neither a built-in role (code-host, ticket-system, ci, wiki, \
         monitoring, passwords) nor a custom role named \"{adapter_kind}:<name>\""
    )]
    UnknownRole { role: String, adapter_kind: String },
    #[error("role {role:?} is claimed twice")]
    ClaimedTwice { role: String },
    #[error("role {role:?} needs kind {kind}, which descriptor.entity_kinds does not declare")]
    MissingKind { role: String, kind: String },
    #[error("role {role:?} needs kind {kind} to declare the path {path}")]
    MissingPath {
        role: String,
        kind: String,
        path: String,
    },
    #[error("role {role:?} needs the read {read:?}, which its claim does not declare")]
    MissingRead { role: String, read: String },
    #[error("role {role:?} has no read {read:?}")]
    UnknownRead { role: String, read: String },
    #[error(
        "role {role:?} reads \"clone_urls\", and descriptor.clone_from names no address to \
         clone from"
    )]
    NoCloneAddress { role: String },
    #[error(
        "descriptor.clone_from names config key {key:?}, which config_schema does not declare \
         as a string"
    )]
    UndeclaredCloneKey { key: String },
    #[error(
        "descriptor.clone_from names an address to clone from, and no \"code-host\" claim \
         reads \"clone_urls\""
    )]
    UnclaimedCloneAddress,
    #[error(
        "descriptor.write_ops declares \"edit_ticket\", and no \"ticket-system\" claim reads \
         \"ticket_fields\": a ticket's editable fields are what the shell offers an edit from"
    )]
    EditWithoutFields,
    #[error(
        "the \"ticket-system\" claim reads \"ticket_fields\", and descriptor.write_ops does not \
         declare \"edit_ticket\": the fields would be offered with no write to send"
    )]
    FieldsWithoutEdit,
    #[error(
        "the \"passwords\" claim and descriptor.passwords go together: {claimed}, and \
         descriptor.passwords is {offers}"
    )]
    PasswordsOffersMismatch {
        claimed: &'static str,
        offers: &'static str,
    },
    #[error(
        "descriptor.passwords says {offer} is {said}, and the \"passwords\" claim {reads} the \
         read {read:?}: the two are one fact"
    )]
    PasswordsReadMismatch {
        offer: &'static str,
        said: &'static str,
        reads: &'static str,
        read: &'static str,
    },
    #[error(
        "descriptor.passwords offers access requests, and its writes do not list request_access: \
         a request would be offered with no write to send it"
    )]
    AccessWithoutRequest,
    #[error(
        "descriptor.passwords says one-time codes are {said}, and its otp_formats {formats}: \
         a source that offers codes says where it finds their keys, and only such a source"
    )]
    OtpFormatsMismatch {
        said: &'static str,
        formats: &'static str,
    },
    #[error(
        "descriptor.passwords.otp_formats declares {id:?} twice, or as the word for a key \
         knobas could not read: each format id names one place, once"
    )]
    OtpFormatBadId { id: String },
}

/// The code-host read a descriptor answers with
/// [`clone_from`](SourceDescriptor::clone_from) (#1197).
pub const CLONE_URLS: &str = "clone_urls";
/// The ticket-system read [`Source::translate_query`](crate::Source::translate_query)
/// answers (#1208): a saved view's query read into the search grammar.
pub const TRANSLATE_QUERY: &str = "translate_query";
/// The ticket-system read [`Source::ticket_fields`](crate::Source::ticket_fields)
/// answers (ADR-0054): what a ticket lets a person change. Claimed exactly
/// when the descriptor declares the `edit_ticket` write.
pub const TICKET_FIELDS: &str = "ticket_fields";
/// The write [`TICKET_FIELDS`] goes with.
const EDIT_TICKET: &str = "edit_ticket";

/// Hold every role `descriptor` claims to that role's minimum, and answer the
/// first item missing. A descriptor that claims nothing passes.
///
/// # Errors
///
/// The first [`ClaimError`] found, in claim order.
pub fn check(descriptor: &SourceDescriptor) -> Result<(), ClaimError> {
    let mut seen = std::collections::HashSet::new();
    for claim in &descriptor.roles {
        let role = claim.role.clone();
        if !seen.insert(claim.role.as_str()) {
            return Err(ClaimError::ClaimedTwice { role });
        }
        let Some(min) = minimum(&claim.role) else {
            if !is_custom(&claim.role, &descriptor.adapter_kind) {
                return Err(ClaimError::UnknownRole {
                    role,
                    adapter_kind: descriptor.adapter_kind.clone(),
                });
            }
            if let Some(read) = claim.reads.first() {
                return Err(ClaimError::UnknownRead {
                    role,
                    read: read.clone(),
                });
            }
            continue;
        };
        for need in min.kinds {
            check_kind(descriptor, &role, need, Need::Required)?;
        }
        for need in min.optional_kinds {
            check_kind(descriptor, &role, need, Need::Optional)?;
        }
        if let Some(read) = min
            .reads
            .iter()
            .find(|r| !claim.reads.iter().any(|c| c == *r))
        {
            return Err(ClaimError::MissingRead {
                role,
                read: (*read).to_owned(),
            });
        }
        if let Some(read) = claim
            .reads
            .iter()
            .find(|r| !min.reads.contains(&r.as_str()) && !min.optional_reads.contains(&r.as_str()))
        {
            return Err(ClaimError::UnknownRead {
                role,
                read: read.clone(),
            });
        }
        if claim.reads.iter().any(|r| r == CLONE_URLS) && descriptor.clone_from.is_empty() {
            return Err(ClaimError::NoCloneAddress { role });
        }
    }
    check_clone_from(descriptor)?;
    check_ticket_fields(descriptor)?;
    check_passwords(descriptor)
}

/// A `passwords` claim and `descriptor.passwords` are present together, and
/// each optional read the claim declares is the ability `Offers` says
/// (ADR-0056): `history` with `entry_history`, `attachments` with
/// `entry_attachments`, `access_requests` with `access_state` and the
/// `RequestAccess` write.
fn check_passwords(d: &SourceDescriptor) -> Result<(), ClaimError> {
    use crate::passwords::{ACCESS_STATE, ENTRY_ATTACHMENTS, ENTRY_HISTORY, WriteKind};
    let claim = d.roles.iter().find(|c| c.role == PASSWORDS);
    let (claim, offers) = match (claim, &d.passwords) {
        (None, None) => return Ok(()),
        (Some(_), None) => {
            return Err(ClaimError::PasswordsOffersMismatch {
                claimed: "it is claimed",
                offers: "absent",
            });
        }
        (None, Some(_)) => {
            return Err(ClaimError::PasswordsOffersMismatch {
                claimed: "it is not claimed",
                offers: "present",
            });
        }
        (Some(claim), Some(offers)) => (claim, offers),
    };
    let reads = |read: &str| claim.reads.iter().any(|r| r == read);
    let pairs: [(&'static str, bool, &'static str); 3] = [
        ("history", offers.history.is_some(), ENTRY_HISTORY),
        ("attachments", offers.attachments, ENTRY_ATTACHMENTS),
        ("access_requests", offers.access_requests, ACCESS_STATE),
    ];
    for (offer, offered, read) in pairs {
        if offered != reads(read) {
            return Err(ClaimError::PasswordsReadMismatch {
                offer,
                said: if offered { "offered" } else { "not offered" },
                reads: if offered {
                    "does not declare"
                } else {
                    "declares"
                },
                read,
            });
        }
    }
    if offers.access_requests && !offers.writes(WriteKind::RequestAccess) {
        return Err(ClaimError::AccessWithoutRequest);
    }
    check_otp_formats(offers)
}

/// `one_time_codes` and `otp_formats` are one fact (#2670): Settings lists
/// where a source finds its code keys from what it declares, so a source
/// that offers codes declares at least one place, and one that offers none
/// declares none. Each id once, and none [`OTP_UNREADABLE`](crate::passwords::OTP_UNREADABLE).
fn check_otp_formats(offers: &crate::passwords::Offers) -> Result<(), ClaimError> {
    match (offers.one_time_codes, offers.otp_formats.is_empty()) {
        (true, true) => {
            return Err(ClaimError::OtpFormatsMismatch {
                said: "offered",
                formats: "declares none",
            });
        }
        (false, false) => {
            return Err(ClaimError::OtpFormatsMismatch {
                said: "not offered",
                formats: "declares some",
            });
        }
        _ => {}
    }
    let mut seen = std::collections::HashSet::new();
    for format in &offers.otp_formats {
        if format.id == crate::passwords::OTP_UNREADABLE || !seen.insert(format.id.as_str()) {
            return Err(ClaimError::OtpFormatBadId {
                id: format.id.clone(),
            });
        }
    }
    Ok(())
}

/// `edit_ticket` in `write_ops` and a ticket-system claim's `ticket_fields`
/// are two signals for one fact (ADR-0054), held to each other as
/// `Capability::Write` is to `write_ops`.
fn check_ticket_fields(d: &SourceDescriptor) -> Result<(), ClaimError> {
    let edits = d.write_ops.iter().any(|w| w == EDIT_TICKET);
    let reads = d
        .roles
        .iter()
        .any(|c| c.role == TICKET_SYSTEM && c.reads.iter().any(|r| r == TICKET_FIELDS));
    match (edits, reads) {
        (true, false) => Err(ClaimError::EditWithoutFields),
        (false, true) => Err(ClaimError::FieldsWithoutEdit),
        _ => Ok(()),
    }
}

/// `clone_from` and a code-host claim's `clone_urls` are two signals for one
/// fact, and a config key it names is one the Add-source form asks for.
fn check_clone_from(d: &SourceDescriptor) -> Result<(), ClaimError> {
    if d.clone_from.is_empty() {
        return Ok(());
    }
    let claimed = d
        .roles
        .iter()
        .any(|c| c.role == CODE_HOST && c.reads.iter().any(|r| r == CLONE_URLS));
    if !claimed {
        return Err(ClaimError::UnclaimedCloneAddress);
    }
    for from in &d.clone_from {
        if let crate::clone_urls::CloneFrom::Config(key) = from
            && !crate::clone_urls::config_declares(&d.config_schema, key)
        {
            return Err(ClaimError::UndeclaredCloneKey { key: key.clone() });
        }
    }
    Ok(())
}

/// Whether a [`KindMinimum`] is one of the role's `kinds` or its
/// `optional_kinds`: an optional kind the descriptor does not emit passes.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Need {
    Required,
    Optional,
}

fn check_kind(
    d: &SourceDescriptor,
    role: &str,
    need: &KindMinimum,
    how: Need,
) -> Result<(), ClaimError> {
    let emitted = |id: &str| d.entity_kinds.iter().any(|k| k.id == id);
    let (named, paths) = match need.kind {
        KindOf::Id(id) => {
            if !emitted(id) {
                if how == Need::Optional {
                    return Ok(());
                }
                return Err(ClaimError::MissingKind {
                    role: role.to_owned(),
                    kind: format!("{id:?}"),
                });
            }
            (
                format!("{id:?}"),
                d.payload_paths.iter().find(|p| p.kind == id),
            )
        }
        KindOf::Frame(frame) => {
            let word = match frame {
                Frame::Pipeline => "pipeline",
                Frame::Run => "run",
                Frame::SavedView => "saved_view",
            };
            let Some(paths) = d
                .payload_paths
                .iter()
                .find(|p| p.frame == Some(frame) && emitted(&p.kind))
            else {
                if how == Need::Optional {
                    return Ok(());
                }
                return Err(ClaimError::MissingKind {
                    role: role.to_owned(),
                    kind: format!("a {word} (a kind declaring frame {word:?})"),
                });
            };
            (format!("{:?}", paths.kind), Some(paths))
        }
    };
    let missing = need
        .paths
        .iter()
        .find(|f| !paths.is_some_and(|p| f.declared_in(p)));
    match missing {
        Some(field) => Err(ClaimError::MissingPath {
            role: role.to_owned(),
            kind: named,
            path: field.describe(),
        }),
        None => Ok(()),
    }
}

/// `<adapter_kind>:<name>`, the name a lowercase slug.
fn is_custom(role: &str, adapter_kind: &str) -> bool {
    role.split_once(':').is_some_and(|(owner, name)| {
        owner == adapter_kind
            && !name.is_empty()
            && name
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{KindInfo, ParentPath, PayloadPath};

    /// A code host that fills its role: four kinds, each child under a repo.
    fn code_host(roles: Vec<RoleClaim>, parent_kind: &str) -> SourceDescriptor {
        let kind = |id: &str| KindInfo {
            id: id.to_owned(),
            label: id.to_owned(),
            plural: id.to_owned(),
            monogram: "XX".to_owned(),
            full_sync_exhaustive: true,
            refreshes: true,
            title_stays_in_mirror: false,
            searchable: true,
        };
        let at = |key: &str| vec![PayloadPath::of([key])];
        let parent = vec![ParentPath {
            kind: parent_kind.to_owned(),
            at: PayloadPath::of(["repository"]),
            names: vec![PayloadPath::of(["full_name"])],
            key: Vec::new(),
        }];
        let paths = |kind: &str| KindPaths {
            kind: kind.to_owned(),
            parent: parent.clone(),
            commit: at("sha"),
            ..KindPaths::default()
        };
        SourceDescriptor {
            id: "forge".into(),
            adapter_kind: "forge".into(),
            name: "Forge".into(),
            capabilities: vec![],
            adapter_version: "0.1.0".into(),
            auth_methods: vec![],
            accepts_account: false,
            min_sync_interval_secs: 60,
            source_actions: Vec::new(),
            clone_from: vec![crate::clone_urls::CloneFrom::BaseUrl],
            url_forms: Vec::new(),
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
            code_pages: None,
            by_hand_by_default: false,
            search_aliases: Vec::new(),
            passwords: None,
            write_ops: vec![],
            entity_kinds: ["repo", "branch", "pr", "commit"].map(kind).to_vec(),
            config_schema: serde_json::json!({}),
            payload_paths: vec![
                KindPaths {
                    default_branch: at("default_branch"),
                    ..paths("branch")
                },
                KindPaths {
                    state: vec![crate::StatePath::default()],
                    head: at("head"),
                    base: at("base"),
                    reviewers: vec![crate::ListPath::default()],
                    merged: at("merged"),
                    ..paths("pr")
                },
                paths("commit"),
            ],
            roles,
        }
    }

    fn code_host_min() -> &'static Minimum {
        minimum(CODE_HOST).expect("code-host is a built-in role")
    }

    /// A password manager that fills its role (ADR-0056).
    fn password_source(
        reads: &[&str],
        offers: Option<crate::passwords::Offers>,
    ) -> SourceDescriptor {
        SourceDescriptor {
            id: "vault".into(),
            adapter_kind: "vault".into(),
            name: "Vault".into(),
            clone_from: Vec::new(),
            roles: vec![RoleClaim::new(PASSWORDS, reads.iter().copied())],
            entity_kinds: crate::passwords::kind_infos(true),
            payload_paths: crate::passwords::payload_paths(),
            passwords: offers,
            ..code_host(Vec::new(), "repo")
        }
    }

    /// One place a vault keeps a code's key, for a test's offers.
    fn otp_format(id: &str) -> crate::passwords::OtpFormat {
        crate::passwords::OtpFormat {
            id: id.into(),
            keeper: "The vault's own".into(),
            field: "totp".into(),
            form: "The key in Base32".into(),
        }
    }

    /// Settings' table lists the formats a source declares (#2670), so one
    /// that offers codes declares where it finds their keys, and one that
    /// offers none declares no place; each id once, and none the word for a
    /// key knobas could not read.
    #[test]
    fn one_time_codes_and_their_key_formats_are_one_fact() {
        use crate::passwords::Offers;
        let vault = |one_time_codes: bool, formats: &[&str]| {
            password_source(
                &["read_secret"],
                Some(Offers {
                    one_time_codes,
                    otp_formats: formats.iter().map(|id| otp_format(id)).collect(),
                    ..Offers::default()
                }),
            )
        };
        assert_eq!(check(&vault(true, &["vault", "otpauth"])), Ok(()));
        assert_eq!(check(&vault(false, &[])), Ok(()));
        assert_eq!(
            check(&vault(true, &[])),
            Err(ClaimError::OtpFormatsMismatch {
                said: "offered",
                formats: "declares none"
            })
        );
        assert_eq!(
            check(&vault(false, &["vault"])),
            Err(ClaimError::OtpFormatsMismatch {
                said: "not offered",
                formats: "declares some"
            })
        );
        assert_eq!(
            check(&vault(true, &["vault", "vault"])),
            Err(ClaimError::OtpFormatBadId { id: "vault".into() })
        );
        assert_eq!(
            check(&vault(true, &["unreadable"])),
            Err(ClaimError::OtpFormatBadId {
                id: "unreadable".into()
            })
        );
    }

    #[test]
    fn a_password_claim_needs_read_secret_and_its_offers() {
        use crate::passwords::{HistoryKind, Offers, WriteKind};
        let offers = Offers {
            one_time_codes: true,
            otp_formats: vec![otp_format("vault")],
            ..Offers::default()
        };
        assert_eq!(
            check(&password_source(&["read_secret"], Some(offers.clone()))),
            Ok(())
        );
        assert_eq!(
            check(&password_source(&[], Some(offers.clone()))),
            Err(ClaimError::MissingRead {
                role: PASSWORDS.into(),
                read: "read_secret".into()
            })
        );
        assert_eq!(
            check(&password_source(
                &["read_secret", "run_log"],
                Some(offers.clone())
            )),
            Err(ClaimError::UnknownRead {
                role: PASSWORDS.into(),
                read: "run_log".into()
            })
        );
        assert!(matches!(
            check(&password_source(&["read_secret"], None)),
            Err(ClaimError::PasswordsOffersMismatch { .. })
        ));
        let no_claim = SourceDescriptor {
            roles: Vec::new(),
            ..password_source(&[], Some(offers.clone()))
        };
        assert!(matches!(
            check(&no_claim),
            Err(ClaimError::PasswordsOffersMismatch { .. })
        ));
        // Each optional read goes with its offer, both ways.
        let history = Offers {
            history: Some(HistoryKind::Log),
            ..offers.clone()
        };
        assert!(matches!(
            check(&password_source(&["read_secret"], Some(history.clone()))),
            Err(ClaimError::PasswordsReadMismatch {
                read: "entry_history",
                ..
            })
        ));
        assert_eq!(
            check(&password_source(
                &["read_secret", "entry_history"],
                Some(history)
            )),
            Ok(())
        );
        assert!(matches!(
            check(&password_source(
                &["read_secret", "entry_attachments"],
                Some(offers.clone())
            )),
            Err(ClaimError::PasswordsReadMismatch {
                read: "entry_attachments",
                ..
            })
        ));
        let access = Offers {
            access_requests: true,
            ..offers.clone()
        };
        assert_eq!(
            check(&password_source(
                &["read_secret", "access_state"],
                Some(access.clone())
            )),
            Err(ClaimError::AccessWithoutRequest)
        );
        let access = Offers {
            writes: vec![WriteKind::RequestAccess],
            ..access
        };
        assert_eq!(
            check(&password_source(
                &["read_secret", "access_state"],
                Some(access)
            )),
            Ok(())
        );
    }

    /// A field's name is the key `KindPaths` serializes it under, so a
    /// refusal names the path an adapter author writes.
    #[test]
    fn every_required_field_is_named_as_kind_paths_serializes_it() {
        let wire = serde_json::to_value(KindPaths::default()).unwrap();
        for min in MINIMUMS {
            for need in min.kinds.iter().chain(min.optional_kinds) {
                for field in need.paths.iter().chain(need.optional_paths) {
                    assert!(
                        wire.get(field.name()).is_some(),
                        "{:?} is not a KindPaths key",
                        field.name()
                    );
                }
            }
        }
    }

    fn code_host_claim() -> RoleClaim {
        RoleClaim::new(CODE_HOST, code_host_min().reads.iter().copied())
    }

    #[test]
    fn a_claim_round_trips_and_a_descriptor_without_roles_claims_nothing() {
        let d = code_host(vec![code_host_claim()], "repo");
        let wire = serde_json::to_value(&d).unwrap();
        assert_eq!(wire["roles"][0]["role"], "code-host");
        assert_eq!(wire["roles"][0]["reads"][0], "pull_request_diff");
        let back: SourceDescriptor = serde_json::from_value(wire.clone()).unwrap();
        assert_eq!(back.roles, d.roles);
        let mut old = wire;
        assert_eq!(old["clone_from"], serde_json::json!(["base_url"]));
        assert_eq!(back.clone_from, d.clone_from);
        old.as_object_mut().unwrap().remove("roles");
        old.as_object_mut().unwrap().remove("clone_from");
        let old: SourceDescriptor = serde_json::from_value(old).unwrap();
        assert!(old.roles.is_empty());
        assert!(
            old.clone_from.is_empty(),
            "a peer from before #1197 names none"
        );
        let bare: RoleClaim = serde_json::from_value(serde_json::json!({ "role": "ci" })).unwrap();
        assert!(bare.reads.is_empty());
    }

    #[test]
    fn a_code_host_that_fills_its_role_passes() {
        assert_eq!(check(&code_host(vec![code_host_claim()], "repo")), Ok(()));
    }

    #[test]
    fn a_child_under_a_parent_that_is_no_repo_misses_the_parent() {
        let refused = check(&code_host(vec![code_host_claim()], "project")).unwrap_err();
        assert_eq!(
            refused.to_string(),
            r#"role "code-host" needs kind "branch" to declare the path parent (a "repo")"#
        );
    }

    /// The code-host minimum's pull request names both ends (#1227, spec
    /// #1192): head and base.
    #[test]
    fn a_pull_request_that_declares_no_base_misses_the_base() {
        let mut d = code_host(vec![code_host_claim()], "repo");
        let pr = d.payload_paths.iter_mut().find(|p| p.kind == "pr").unwrap();
        pr.base.clear();
        assert_eq!(
            check(&d).unwrap_err().to_string(),
            r#"role "code-host" needs kind "pr" to declare the path base"#
        );
    }

    /// The monitoring minimum (#1224, ADR-0029): a monitor with a state *and*
    /// a response time, the two facts its samples are taken from.
    #[test]
    fn a_monitor_needs_its_state_and_its_response_time() {
        let mut d = code_host(vec![RoleClaim::new(MONITORING, [])], "repo");
        d.clone_from.clear();
        d.entity_kinds.push(KindInfo {
            id: "monitor".into(),
            label: "Monitor".into(),
            plural: "Monitors".into(),
            monogram: "MO".into(),
            full_sync_exhaustive: true,
            refreshes: true,
            title_stays_in_mirror: false,
            searchable: true,
        });
        let monitor = KindPaths {
            kind: "monitor".into(),
            status_name: vec![PayloadPath::of(["state"])],
            response_time: vec![PayloadPath::of(["response_time_ms"])],
            ..KindPaths::default()
        };
        d.payload_paths.push(monitor.clone());
        assert_eq!(check(&d), Ok(()));
        d.payload_paths.last_mut().unwrap().response_time.clear();
        assert_eq!(
            check(&d).unwrap_err().to_string(),
            r#"role "monitoring" needs kind "monitor" to declare the path response_time"#
        );
    }

    /// The ticket-system minimum's saved view (#2050, ADR-0029): a kind
    /// declaring the frame must say where its query is, since the projection
    /// reads it there and nowhere else. Its board type, sub-query and sprint
    /// are the frame's too, and optional. A ticket system that emits no saved
    /// view is not asked.
    #[test]
    fn a_saved_view_kind_needs_its_query() {
        let mut d = code_host(
            vec![RoleClaim::new(TICKET_SYSTEM, ["reachable_transitions"])],
            "repo",
        );
        d.clone_from.clear();
        let info = |id: &str| KindInfo {
            id: id.into(),
            label: id.into(),
            plural: id.into(),
            monogram: "TK".into(),
            full_sync_exhaustive: true,
            refreshes: true,
            title_stays_in_mirror: false,
            searchable: true,
        };
        d.entity_kinds.push(info("ticket"));
        let at = |key: &str| vec![PayloadPath::of([key])];
        d.payload_paths.push(KindPaths {
            kind: "ticket".into(),
            status_name: at("status"),
            priority: at("priority"),
            assignee: at("assignee"),
            issue_type: at("type"),
            labels: vec![crate::ListPath::default()],
            parent: vec![ParentPath {
                kind: "ticket".into(),
                at: PayloadPath::of(["parent"]),
                names: vec![PayloadPath::of(["key"])],
                key: Vec::new(),
            }],
            project_key: at("project"),
            ..KindPaths::default()
        });
        assert_eq!(check(&d), Ok(()), "no saved view, nothing to ask");
        d.entity_kinds.push(info("project_view"));
        d.payload_paths.push(KindPaths {
            kind: "project_view".into(),
            frame: Some(Frame::SavedView),
            source_query: at("filter"),
            ..KindPaths::default()
        });
        assert_eq!(check(&d), Ok(()), "the optional paths may go undeclared");
        d.payload_paths.last_mut().unwrap().source_query.clear();
        assert_eq!(
            check(&d).unwrap_err().to_string(),
            r#"role "ticket-system" needs kind "project_view" to declare the path source_query"#
        );
        let saved = &minimum(TICKET_SYSTEM).unwrap().optional_kinds[0];
        assert_eq!(
            saved.optional_paths,
            [Field::BoardType, Field::SubQuery, Field::Sprint]
        );
    }

    /// `edit_ticket` and the ticket-system read `ticket_fields` go together
    /// (ADR-0054): a claim with the read and without the op is refused, and
    /// the reverse, each by its own sentence.
    #[test]
    fn edit_ticket_and_ticket_fields_go_together() {
        let ticket_system = |reads: &[&str], ops: &[&str]| {
            let mut d = code_host(
                vec![RoleClaim::new(TICKET_SYSTEM, reads.iter().copied())],
                "repo",
            );
            d.clone_from.clear();
            d.entity_kinds.push(KindInfo {
                id: "ticket".into(),
                label: "Ticket".into(),
                plural: "Tickets".into(),
                monogram: "TK".into(),
                full_sync_exhaustive: true,
                refreshes: true,
                title_stays_in_mirror: false,
                searchable: true,
            });
            let at = |key: &str| vec![PayloadPath::of([key])];
            d.payload_paths.push(KindPaths {
                kind: "ticket".into(),
                status_name: at("status"),
                priority: at("priority"),
                assignee: at("assignee"),
                issue_type: at("type"),
                labels: vec![crate::ListPath::default()],
                parent: vec![ParentPath {
                    kind: "ticket".into(),
                    at: PayloadPath::of(["parent"]),
                    names: vec![PayloadPath::of(["key"])],
                    key: Vec::new(),
                }],
                project_key: at("project"),
                ..KindPaths::default()
            });
            d.write_ops = ops.iter().map(|o| (*o).to_owned()).collect();
            check(&d)
        };
        assert_eq!(
            ticket_system(&["reachable_transitions"], &["transition"]),
            Ok(())
        );
        assert_eq!(
            ticket_system(
                &["reachable_transitions", TICKET_FIELDS],
                &["transition", "edit_ticket"]
            ),
            Ok(())
        );
        assert_eq!(
            ticket_system(&["reachable_transitions", TICKET_FIELDS], &["transition"]),
            Err(ClaimError::FieldsWithoutEdit)
        );
        let refused = ticket_system(&["reachable_transitions"], &["edit_ticket"]);
        assert_eq!(refused, Err(ClaimError::EditWithoutFields));
        assert!(refused.unwrap_err().to_string().contains("ticket_fields"));
        let min = minimum(TICKET_SYSTEM).unwrap();
        assert!(min.writes.contains(&"edit_ticket"));
        assert!(min.optional_reads.contains(&TICKET_FIELDS));
    }

    #[test]
    fn a_role_claimed_twice_is_refused() {
        let d = code_host(vec![code_host_claim(), code_host_claim()], "repo");
        assert_eq!(
            check(&d),
            Err(ClaimError::ClaimedTwice {
                role: CODE_HOST.into()
            })
        );
    }

    #[test]
    fn a_read_the_role_does_not_have_is_refused_by_name() {
        let mut claim = code_host_claim();
        claim.reads.push("run_log".into());
        assert_eq!(
            check(&code_host(vec![claim], "repo"))
                .unwrap_err()
                .to_string(),
            r#"role "code-host" has no read "run_log""#
        );
    }

    #[test]
    fn a_custom_role_is_namespaced_to_its_adapter_and_has_no_reads() {
        let custom = |role: &str, reads: &[&str]| {
            let mut d = code_host(vec![RoleClaim::new(role, reads.iter().copied())], "repo");
            // No code-host claim, so no address to clone from either.
            d.clone_from.clear();
            check(&d)
        };
        assert_eq!(custom("forge:dashboard-host", &[]), Ok(()));
        for role in [
            "grafana:dashboard-host",
            "forge:",
            "forge:Dash",
            "dashboards",
        ] {
            assert!(
                matches!(custom(role, &[]), Err(ClaimError::UnknownRole { .. })),
                "{role:?} must be refused"
            );
        }
        assert!(matches!(
            custom("forge:dashboard-host", &["view"]),
            Err(ClaimError::UnknownRead { .. })
        ));
    }

    /// Every required read is a read the claim is refused without.
    #[test]
    fn each_required_read_is_needed() {
        for read in code_host_min().reads {
            let claim = RoleClaim::new(
                CODE_HOST,
                code_host_min().reads.iter().copied().filter(|r| r != read),
            );
            assert_eq!(
                check(&code_host(vec![claim], "repo")),
                Err(ClaimError::MissingRead {
                    role: CODE_HOST.into(),
                    read: (*read).to_owned()
                })
            );
        }
    }

    /// The clone-URLs read (#1197): a code host answers it from a typed
    /// address, a config key it names is in the schema, and an address
    /// declared without the claim is refused.
    #[test]
    fn a_code_host_answers_its_clone_urls_from_a_typed_address() {
        let mut none = code_host(vec![code_host_claim()], "repo");
        none.clone_from.clear();
        assert_eq!(
            check(&none).unwrap_err().to_string(),
            r#"role "code-host" reads "clone_urls", and descriptor.clone_from names no address to clone from"#
        );

        let mut keyed = code_host(vec![code_host_claim()], "repo");
        keyed.clone_from = vec![crate::clone_urls::CloneFrom::Config("ssh_base".into())];
        assert_eq!(
            check(&keyed),
            Err(ClaimError::UndeclaredCloneKey {
                key: "ssh_base".into()
            })
        );
        keyed.config_schema = serde_json::json!({
            "properties": { "ssh_base": { "type": "string" } }
        });
        assert_eq!(check(&keyed), Ok(()));

        let unclaimed = code_host(vec![], "repo");
        assert_eq!(check(&unclaimed), Err(ClaimError::UnclaimedCloneAddress));
        let mut nothing = unclaimed;
        nothing.clone_from.clear();
        assert_eq!(check(&nothing), Ok(()));
    }

    /// A page (spec #2719, #2725) belongs to a custom role of the adapter,
    /// one per role, with a name its nav entry can carry: each fault is
    /// refused naming the role, the page and what is wrong.
    #[test]
    fn a_page_is_a_custom_role_s_one_and_named() {
        let pages = |claims: Vec<RoleClaim>| {
            let mut d = code_host(claims, "repo");
            d.clone_from.clear();
            check_pages(&d)
        };
        let desk = || RoleClaim::new("forge:desk", []);
        assert_eq!(pages(vec![desk().with_page("Desk")]), Ok(()));
        assert_eq!(pages(vec![desk()]), Ok(()), "a custom role needs no page");
        assert_eq!(
            pages(vec![desk().with_page(&"x".repeat(PAGE_NAME_MAX))]),
            Ok(())
        );
        let refused = |claims: Vec<RoleClaim>| pages(claims).unwrap_err();
        assert_eq!(
            refused(vec![code_host_claim().with_page("Repos")]),
            r#"role "code-host" declares the page "Repos", and only a custom role has a page"#
        );
        assert_eq!(
            refused(vec![RoleClaim::new("grafana:desk", []).with_page("Desk")]),
            r#"role "grafana:desk" declares the page "Desk", and it is no custom role of adapter "forge" (forge:<name>)"#
        );
        assert_eq!(
            refused(vec![desk().with_page("Desk"), desk().with_page("Counter")]),
            r#"role "forge:desk" declares two pages, "Desk" and "Counter"; a role has one"#
        );
        assert_eq!(
            refused(vec![desk().with_page("  ")]),
            r#"role "forge:desk" declares a page with a blank name"#
        );
        assert_eq!(
            refused(vec![desk().with_page(&"x".repeat(PAGE_NAME_MAX + 1))]),
            format!(
                "role \"forge:desk\" declares the page \"{}\", whose name is 33 characters; \
                 a page's name is at most 32",
                "x".repeat(PAGE_NAME_MAX + 1)
            )
        );
    }

    /// A page is drawn from kinds the descriptor declares, each named once
    /// (#2738): the records knobas hands its draw.
    #[test]
    fn a_page_is_drawn_from_declared_kinds_named_once() {
        let pages = |kinds: &[&str]| {
            let mut d = code_host(
                vec![
                    RoleClaim::new("forge:desk", [])
                        .with_page("Desk")
                        .with_page_draws(kinds),
                ],
                "repo",
            );
            d.clone_from.clear();
            check_pages(&d)
        };
        assert_eq!(pages(&[]), Ok(()), "a page need draw from nothing");
        assert_eq!(pages(&["pr", "branch"]), Ok(()));
        assert_eq!(
            pages(&["pr", "berth"]).unwrap_err(),
            r#"role "forge:desk"'s page "Desk" is drawn from kind "berth", which the descriptor does not declare"#
        );
        assert_eq!(
            pages(&["pr", "pr"]).unwrap_err(),
            r#"role "forge:desk"'s page "Desk" names kind "pr" to draw from twice"#
        );
    }

    /// A page names the keys of its view state (#2729): each a short word of
    /// lowercase letters, digits, `-` and `_`, named once, at most
    /// [`STATE_KEYS_MAX`] of them.
    #[test]
    fn a_page_names_its_view_state_keys_as_short_words_once() {
        let pages = |keys: &[&str]| {
            let mut d = code_host(
                vec![RoleClaim::new("forge:desk", []).with_page_state_keys("Desk", keys)],
                "repo",
            );
            d.clone_from.clear();
            check_pages(&d)
        };
        assert_eq!(pages(&["tab", "state", "q_1", "picked-row"]), Ok(()));
        let long = "k".repeat(STATE_KEY_MAX);
        assert_eq!(pages(&[long.as_str()]), Ok(()));
        let many: Vec<String> = (0..STATE_KEYS_MAX).map(|n| format!("k{n}")).collect();
        let many: Vec<&str> = many.iter().map(String::as_str).collect();
        assert_eq!(pages(&many), Ok(()));
        for (keys, why) in [
            (vec![""], r#"the key """#),
            (vec!["Tab"], r#"the key "Tab""#),
            (vec!["a b"], r#"the key "a b""#),
            (vec!["tab", "tab"], r#"the key "tab" twice"#),
        ] {
            let refused = pages(&keys).unwrap_err();
            assert!(
                refused.starts_with(r#"role "forge:desk"'s page "Desk" names "#),
                "{refused}"
            );
            assert!(refused.contains(why), "{refused}");
        }
        let longer = "k".repeat(STATE_KEY_MAX + 1);
        assert!(pages(&[longer.as_str()]).is_err());
        let more: Vec<String> = (0..=STATE_KEYS_MAX).map(|n| format!("k{n}")).collect();
        let more: Vec<&str> = more.iter().map(String::as_str).collect();
        assert_eq!(
            pages(&more).unwrap_err(),
            format!(
                "role \"forge:desk\"'s page \"Desk\" names {} keys of its view state; a page \
                 names at most {STATE_KEYS_MAX}",
                STATE_KEYS_MAX + 1
            )
        );
    }

    /// A claim's page crosses as its serde form and is left out when there
    /// is none, so a descriptor without one reads as before.
    #[test]
    fn a_claim_s_page_serializes_only_when_declared() {
        let bare = serde_json::to_value(RoleClaim::new("forge:desk", [])).unwrap();
        assert_eq!(bare, serde_json::json!({"role": "forge:desk", "reads": []}));
        let paged = RoleClaim::new("forge:desk", []).with_page("Desk");
        let json = serde_json::to_value(&paged).unwrap();
        assert_eq!(
            json,
            serde_json::json!({"role": "forge:desk", "reads": [], "page": {"name": "Desk"}})
        );
        assert_eq!(serde_json::from_value::<RoleClaim>(json).unwrap(), paged);
        let older: RoleClaim =
            serde_json::from_value(serde_json::json!({"role": "forge:desk"})).unwrap();
        assert_eq!(older.page, None);
        let keyed = RoleClaim::new("forge:desk", []).with_page_state_keys("Desk", &["tab"]);
        assert_eq!(
            serde_json::to_value(&keyed).unwrap()["page"],
            serde_json::json!({"name": "Desk", "state_keys": ["tab"]})
        );
        // The page's default pace (#2742): its short word, left out when unset.
        let paced = RoleClaim::new("forge:desk", [])
            .with_page("Desk")
            .with_page_pace(crate::page::Pace::FiveSeconds);
        let json = serde_json::to_value(&paced).unwrap();
        assert_eq!(
            json["page"],
            serde_json::json!({"name": "Desk", "pace": "5s"})
        );
        assert_eq!(serde_json::from_value::<RoleClaim>(json).unwrap(), paced);
        assert_eq!(
            RoleClaim::new("forge:desk", [])
                .with_page_pace(crate::page::Pace::Minute)
                .page,
            None,
            "a claim with no page has no pace"
        );
    }
}
