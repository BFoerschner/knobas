//! The manifest an external adapter is installed from, and the static checks
//! install runs on it (ADR-0028 *The checks*, issue #1202). Beside them, what
//! the local check reports of a passing descriptor ([`followed_kinds`]).
//!
//! A release names its adapter in `knobas-adapter.json`:
//!
//! ```json
//! {
//!   "adapter_kind": "wasm-fixture",
//!   "adapter_version": "0.1.0",
//!   "interface_version": "1.0.0",
//!   "artifact": { "file": "knobas_wasm_fixture.wasm", "sha256": "<64 hex digits>" },
//!   "hosts": ["{base_url}"],
//!   "limits": { "deadline_secs": 60, "memory_mib": 256, "kept_kib": 1024 }
//! }
//! ```
//!
//! [`check`] holds a manifest and the artifact it names to every static
//! check, in this order, and answers the first that fails as a [`Refusal`]
//! naming why: the manifest is well formed, its interface version is one this
//! knobas hosts, the artifact's hash is the manifest's, the artifact is a
//! knobas adapter built against that interface version, its descriptor is
//! well formed and names the manifest's kind and version, and every role it
//! claims is covered by its kinds, declared paths and reads
//! ([`knobas_source::role::check`]), it keeps every static [`Rule`] (write
//! ops, source actions, URL forms, code pages; #2658), and a docs-source
//! claim comes from a component that exports the docs projection
//! ([`check_docs`], #2442).
//!
//! `hosts` is the adapter's allowlist (#1203, [`crate::allow`]): each entry
//! is a fixed host or a whole-entry template `{key}`, and a template's key
//! must be `base_url` or a key the descriptor's `config_schema` declares.
//! `limits` ask for a per-call deadline and memory cap beyond the host's
//! defaults (#1204, [`crate::limits`]), and a bound on each source's kept
//! memory (#2665). One above the host's maximum, or
//! zero, is refused as not well formed.

use knobas_source::SourceDescriptor;
use knobas_source::role::ClaimError;
use sha2::Digest;

use crate::{INTERFACE_VERSION, LoadError, PACKAGE, Version, WasmAdapter};

/// The file name a release's manifest has.
pub const FILE_NAME: &str = "knobas-adapter.json";

/// A manifest, as written. Every field is required but `hosts` and `limits`,
/// and a field it does not know is refused: a misspelt `host` would
/// otherwise install an adapter whose allowlist is silently empty.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub adapter_kind: String,
    pub adapter_version: String,
    pub interface_version: String,
    pub artifact: Artifact,
    /// The hosts the adapter may reach, fixed (`api.example.com`) or as a
    /// template over its config (`{base_url}`): [`crate::allow`].
    #[serde(default)]
    pub hosts: Vec<String>,
    /// The limits the adapter asks for ([`Manifest::limits`]).
    #[serde(default)]
    pub limits: Limits,
    /// The permissions the adapter asks for (1.8.0, ADR-0065,
    /// [`crate::permission`]); absent asks for none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub permissions: Vec<crate::permission::Ask>,
}

/// The component a manifest names: a file beside the manifest, and its hash.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Artifact {
    /// A bare file name, as a release asset has: no directory in it.
    pub file: String,
    /// The SHA-256 of the file, as 64 lower-case hex digits.
    pub sha256: String,
}

/// What a manifest asks for beyond the host defaults. Absent asks for the
/// default.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Limits {
    /// A deadline per call into the component, in seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deadline_secs: Option<u32>,
    /// A memory cap per instance, in MiB.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_mib: Option<u32>,
    /// The bound of each source's kept memory, in KiB (#2665).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kept_kib: Option<u32>,
}

/// Why an install was refused: the static check that failed, and what it
/// found. The message is what the reader is shown.
#[derive(Debug, thiserror::Error)]
pub enum Refusal {
    #[error("the manifest is not well formed: {0}")]
    Manifest(String),
    #[error(
        "the manifest asks for {PACKAGE}@{found}, and this knobas hosts {PACKAGE}@{major}.x up \
         to {INTERFACE_VERSION}",
        major = INTERFACE_VERSION.major
    )]
    UnsupportedInterface { found: Version },
    #[error("cannot read the artifact {file}: {error}")]
    ArtifactUnreadable { file: String, error: std::io::Error },
    #[error("the artifact's SHA-256 is {found}, and the manifest names {expected}")]
    HashMismatch { expected: String, found: String },
    #[error("the artifact is not a knobas adapter: {0}")]
    NotAnAdapter(String),
    #[error(
        "the artifact is built against {PACKAGE}@{component}, and the manifest says {manifest}"
    )]
    InterfaceMismatch {
        manifest: Version,
        component: Version,
    },
    #[error("the adapter's descriptor is not well formed: {0}")]
    Descriptor(String),
    #[error("the descriptor names {field} {descriptor:?}, and the manifest {manifest:?}")]
    Disagrees {
        field: &'static str,
        manifest: String,
        descriptor: String,
    },
    #[error(
        "the manifest's host template {{{key}}} names no key the descriptor's config_schema \
         declares (nor base_url)"
    )]
    UndeclaredTemplate { key: String },
    #[error("the manifest's limits are refused: {0}")]
    Limits(String),
    #[error("the adapter's role claims are refused: {0}")]
    Role(#[from] ClaimError),
    #[error(
        "the adapter claims the {role} role, and its component exports no docs projection \
         ({PACKAGE}/docs, 1.5.0), so knobas could draw none of its pages"
    )]
    NoDocsProjection { role: &'static str },
    /// A component claims the passwords role (ADR-0056), and its manifest
    /// does not ask for the `passwords` permission (ADR-0065 *The two
    /// permissions*, #2668): the reader was never told that it reads
    /// passwords.
    #[error(
        "the adapter claims the passwords role, and its manifest does not ask for the \
         passwords permission, without which knobas lets no adapter read a password"
    )]
    PasswordsUnasked,
    /// The descriptor breaks one of the static [`Rule`]s (#2658).
    #[error("the adapter's descriptor breaks {0}")]
    Rule(Broken),
}

/// A static rule install holds a descriptor to beside its role claims
/// (#2658): each is a contract battery clause's static half, or the check
/// function the battery calls, so install and the battery cannot drift.
///
/// An installed adapter is never held to them at load: a rule a knobas
/// release adds must not strand an adapter the reader already has. It
/// loads, and Settings names each rule it breaks ([`broken_rules`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rule {
    /// `write_ops` names only ops the SPI knows, and agrees with
    /// `Capability::Write` (battery clause 5).
    WriteOps,
    /// `source_actions` is declared exactly when `write_ops` lists
    /// `source_action`, each id once (battery clause 11).
    SourceActions,
    /// Each of `url_forms` names a declared kind and reads as the paste
    /// resolver needs (battery clause 12).
    UrlForms,
    /// Each of `code_pages` starts with `/` and carries only its page's
    /// placeholders (battery clause 14).
    CodePages,
    /// `credential_spelling` is one the host can attach, for a token
    /// method (battery clause 19, #2662).
    CredentialSpelling,
    /// Each of `undeclared_reasons` names a known op `write_ops` leaves out,
    /// with a non-blank reason (battery clause 20, #2663).
    UndeclaredReasons,
    /// Each of `mirror_listings` names declared kinds, and no section holds
    /// two kinds (battery clause 21's static half, #2677).
    MirrorListings,
    /// A `tree_shape` names declared kinds and its paths are keys (battery
    /// clause 22's static half, #2675).
    TreeShape,
    /// `tree_sections` names declared kinds, each once, with `dir` and
    /// `file` distinct and not blank (battery clause 23's static half,
    /// #2676).
    TreeSections,
    /// An `editor_name` path is declared on the `page` kind alone, never at
    /// the record itself (battery clause 24, #2654).
    EditorName,
    /// Each of `search_aliases` is spelled as an instance id, listed once
    /// (battery clause 25, #2654).
    SearchAliases,
    /// A `held_shape` names a declared kind, `section` and `open` are not
    /// blank, and its paths are keys (battery clause 26's static half,
    /// #2679).
    HeldShape,
    /// `config_projects` names an array property of `config_schema`, on a
    /// saved-view kind (battery clause 27, #2686).
    ConfigProjects,
    /// `view_kind`, `view_id`, `view_query`, `view_columns` and `view_keys`
    /// sit only on a saved-view kind, with non-blank keys (battery clause 28,
    /// #2709).
    SavedViewPaths,
    /// Each page is a custom role's of the adapter, one per role, named in
    /// at most 32 characters, none blank (battery clause 29, #2725).
    Pages,
    /// Each kind whose items expire declares where its finished instant
    /// is and which states of its map rest, and a group with a label and a
    /// path where it has one (battery clause 30, #2751, ADR-0068).
    Expiry,
    /// Each kind whose items leave with their parent is declared and says
    /// where its parent's key is (battery clause 56, #2855, ADR-0068).
    LeavesWithParent,
    /// Each kind that declares where its items open names a page the
    /// adapter brings and a path of plain segments holding `{key}` once
    /// (battery clause 31, #2740).
    OpensAt,
    /// Each tone a kind counts on the nav is drawn by its state map, named
    /// once (battery clause 32, #2741).
    NavCounts,
    /// Each tone a kind says its items can be read in is drawn by its state
    /// map, named once (battery clause 58's static half, #3020, ADR-0073).
    Unread,
    /// Each of `direct_actions` is a source action the descriptor declares,
    /// named once (battery clause 47's static half, #2877).
    DirectActions,
    /// Each of `compares_read` is a source action the descriptor declares,
    /// named once (battery clause 59, #2966).
    ComparesRead,
}

impl Rule {
    /// Every rule, in the order [`broken_rules`] checks them. Install checks
    /// [`Rule::Pages`] first, before the role claims, so a page's own fault
    /// is named (#2725); the others after the role claims, in this order.
    pub const ALL: [Self; 22] = [
        Self::WriteOps,
        Self::SourceActions,
        Self::UrlForms,
        Self::CodePages,
        Self::CredentialSpelling,
        Self::UndeclaredReasons,
        Self::MirrorListings,
        Self::TreeShape,
        Self::TreeSections,
        Self::EditorName,
        Self::SearchAliases,
        Self::HeldShape,
        Self::ConfigProjects,
        Self::SavedViewPaths,
        Self::Pages,
        Self::Expiry,
        Self::LeavesWithParent,
        Self::OpensAt,
        Self::NavCounts,
        Self::Unread,
        Self::DirectActions,
        Self::ComparesRead,
    ];

    /// The rule's name, as the reader is shown it.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::WriteOps => "write ops",
            Self::SourceActions => "source actions",
            Self::UrlForms => "URL forms",
            Self::CodePages => "code pages",
            Self::CredentialSpelling => "credential spelling",
            Self::UndeclaredReasons => "undeclared reasons",
            Self::MirrorListings => "mirror listings",
            Self::TreeShape => "tree shape",
            Self::TreeSections => "tree sections",
            Self::EditorName => "editor name",
            Self::SearchAliases => "search aliases",
            Self::HeldShape => "held shape",
            Self::ConfigProjects => "config projects",
            Self::SavedViewPaths => "saved view paths",
            Self::Pages => "pages",
            Self::Expiry => "expiry",
            Self::LeavesWithParent => "leaves with parent",
            Self::OpensAt => "opens at",
            Self::NavCounts => "nav counts",
            Self::Unread => "unread",
            Self::DirectActions => "direct actions",
            Self::ComparesRead => "compares read",
        }
    }

    /// The descriptor field the rule holds.
    #[must_use]
    pub fn declaration(self) -> &'static str {
        match self {
            Self::WriteOps => "write_ops",
            Self::SourceActions => "source_actions",
            Self::UrlForms => "url_forms",
            Self::CodePages => "code_pages",
            Self::CredentialSpelling => "credential_spelling",
            Self::UndeclaredReasons => "undeclared_reasons",
            Self::MirrorListings => "mirror_listings",
            Self::TreeShape => "tree_shape",
            Self::TreeSections => "tree_sections",
            Self::EditorName => "payload_paths",
            Self::SearchAliases => "search_aliases",
            Self::HeldShape => "held_shape",
            Self::ConfigProjects => "payload_paths",
            Self::SavedViewPaths => "payload_paths",
            Self::Pages => "roles",
            Self::Expiry => "payload_paths",
            Self::LeavesWithParent => "payload_paths",
            Self::OpensAt => "payload_paths",
            Self::NavCounts => "payload_paths",
            Self::Unread => "payload_paths",
            Self::DirectActions => "direct_actions",
            Self::ComparesRead => "compares_read",
        }
    }

    /// Whether `descriptor` keeps the rule, and if not, why.
    ///
    /// # Errors
    ///
    /// The sentence of the check that refused it.
    pub fn check(self, descriptor: &SourceDescriptor) -> Result<(), String> {
        match self {
            Self::WriteOps => knobas_source::contract::check_write_ops(descriptor),
            Self::SourceActions => knobas_source::contract::check_source_action_ids(descriptor),
            Self::UrlForms => knobas_source::url_forms::check(descriptor),
            Self::CodePages => descriptor
                .code_pages
                .as_ref()
                .map_or(Ok(()), knobas_source::code_pages::check),
            Self::CredentialSpelling => knobas_source::credential::check_descriptor(descriptor),
            Self::UndeclaredReasons => {
                knobas_source::contract::check_undeclared_reasons(descriptor)
            }
            Self::MirrorListings => {
                knobas_source::mirror::check(&descriptor.mirror_listings, &kind_ids(descriptor))
            }
            Self::TreeShape => descriptor.tree_shape.as_ref().map_or(Ok(()), |shape| {
                knobas_source::tree::check(shape, &kind_ids(descriptor))
            }),
            Self::TreeSections => descriptor
                .tree_sections
                .as_ref()
                .map_or(Ok(()), |sections| {
                    knobas_source::view::check_tree_sections(sections, &kind_ids(descriptor))
                }),
            Self::EditorName => {
                knobas_source::docs::check_editor_name(descriptor).map_err(|e| e.to_string())
            }
            Self::SearchAliases => {
                knobas_source::search_aliases::check(descriptor).map_err(|e| e.to_string())
            }
            Self::HeldShape => descriptor.held_shape.as_ref().map_or(Ok(()), |shape| {
                knobas_source::held::check(shape, &kind_ids(descriptor))
            }),
            Self::ConfigProjects => knobas_source::contract::check_config_projects(descriptor),
            Self::SavedViewPaths => knobas_source::contract::check_saved_view_paths(descriptor),
            Self::Pages => knobas_source::role::check_pages(descriptor),
            Self::Expiry => knobas_source::expiry::check(descriptor),
            Self::LeavesWithParent => knobas_source::expiry::check_leaves_with_parent(descriptor),
            Self::OpensAt => knobas_source::page::check_opens_at(descriptor),
            Self::NavCounts => knobas_source::contract::check_nav_counts(descriptor),
            Self::Unread => knobas_source::contract::check_unread(descriptor),
            // Clause 47's static half, then clause 49's (#2885): a
            // direct-only action is a write, never a check.
            Self::DirectActions => knobas_source::direct::check(descriptor)
                .and_then(|()| knobas_source::direct::check_only(descriptor)),
            Self::ComparesRead => knobas_source::contract::check_compares_read(descriptor),
        }
    }
}

/// The ids of `descriptor`'s entity kinds, which the rules on kinds check
/// names against.
pub(crate) fn kind_ids(descriptor: &SourceDescriptor) -> Vec<&str> {
    descriptor
        .entity_kinds
        .iter()
        .map(|kind| kind.id.as_str())
        .collect()
}

/// A [`Rule`] a descriptor breaks, and why. Reads "the write ops rule
/// (write_ops): ...", naming the rule and the declaration.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the {} rule ({}): {reason}", rule.name(), rule.declaration())]
pub struct Broken {
    pub rule: Rule,
    pub reason: String,
}

/// Every [`Rule`] `descriptor` breaks, in [`Rule::ALL`]'s order; empty when
/// it keeps them all. Install refuses on the first; Settings lists them all
/// for an adapter installed before a rule existed.
#[must_use]
pub fn broken_rules(descriptor: &SourceDescriptor) -> Vec<Broken> {
    Rule::ALL
        .into_iter()
        .filter_map(|rule| {
            rule.check(descriptor)
                .err()
                .map(|reason| Broken { rule, reason })
        })
        .collect()
}

/// Every static [`Rule`] `descriptor` breaks, each in the words install
/// refuses it with (#2754), in the order install checks them: a page's own
/// fault first, then [`Rule::ALL`]'s. Install names the first; the local
/// check (`knobas-adapter-check`) names them all, so an author fixes a
/// page's declaration from one run. Empty when it keeps them all.
#[must_use]
pub fn descriptor_faults(descriptor: &SourceDescriptor) -> Vec<String> {
    let mut broken = broken_rules(descriptor);
    if let Some(at) = broken.iter().position(|b| b.rule == Rule::Pages) {
        let pages = broken.remove(at);
        broken.insert(0, pages);
    }
    broken
        .into_iter()
        .map(|b| Refusal::Rule(b).to_string())
        .collect()
}

/// Each source action the descriptor declares in `direct_actions`, as the
/// local check (`knobas-adapter-check`) says it (#2877): a check, which a
/// form's *Test* names, or a write, which a form's *Save* that changes a
/// secret is sent as. "May": the same write is still queued where the
/// reader typed no secret. A write declared direct only (#2882, #2885) is
/// never queued, and its line says so. Read off the descriptor as the host
/// loads it, which drops the declaration of a component that exports no
/// `direct-action`, and `only` before 1.16.0, so an author sees that theirs
/// survived. No install check.
#[must_use]
pub fn direct_lines(descriptor: &SourceDescriptor) -> Vec<String> {
    descriptor
        .direct_actions
        .iter()
        .map(|decl| {
            if decl.only && !decl.check {
                return format!(
                    "source action {} is sent only directly, as a write, and never queued",
                    decl.id
                );
            }
            let what = if decl.check {
                "a check that changes nothing"
            } else {
                "a write"
            };
            format!("source action {} may be sent directly, as {what}", decl.id)
        })
        .collect()
}

/// Each kind a write is followed on until it comes to rest, as the local
/// check (`knobas-adapter-check`) says it (#2805): one line a kind, with the
/// end it is followed to. No install check: install refuses nothing here. Read off the descriptor alone, so it holds before
/// any sync. The app's follow (`knobas-app`'s `sources::follow_run`) decides
/// the same way: a source that writes and reads the kind's items one by one
/// ([`SourceDescriptor::refreshes_kind`]); a run kind until it finishes,
/// whatever resting states it declares; else a kind with resting states
/// (`expiry.rest`) until it rests in one. A kind with neither is read back
/// once and not named.
#[must_use]
pub fn followed_kinds(descriptor: &SourceDescriptor) -> Vec<String> {
    use knobas_source::Capability;
    use knobas_spi_types::payload::Frame;
    if !descriptor.capabilities.contains(&Capability::Write) {
        return Vec::new();
    }
    descriptor
        .payload_paths
        .iter()
        .filter(|paths| descriptor.refreshes_kind(&paths.kind))
        .filter_map(|paths| {
            let kind = &paths.kind;
            if paths.frame == Some(Frame::Run) {
                return Some(format!(
                    "kind {kind} is followed after a write until it finishes"
                ));
            }
            let rest: Vec<&str> = paths
                .expiry
                .iter()
                .flat_map(|expiry| expiry.rest.iter().map(|rest| rest.value.as_str()))
                .collect();
            let (last, before) = rest.split_last()?;
            let states = if before.is_empty() {
                (*last).to_owned()
            } else {
                format!("{} or {last}", before.join(", "))
            };
            Some(format!(
                "kind {kind} is followed after a write until it rests in {states}"
            ))
        })
        .collect()
}

/// A manifest and its artifact that passed every static check.
#[derive(Debug, Clone)]
pub struct Checked {
    pub manifest: Manifest,
    pub adapter: WasmAdapter,
    /// The artifact's bytes, for the store.
    pub artifact: Vec<u8>,
}

/// The SHA-256 of `bytes`, as 64 lower-case hex digits.
#[must_use]
pub fn sha256(bytes: &[u8]) -> String {
    format!("{:x}", sha2::Sha256::digest(bytes))
}

impl Manifest {
    /// Read a manifest's JSON and check what it says on its own: the kind
    /// is an adapter kind, the versions are versions, the artifact is a bare
    /// file name with a well-formed hash.
    ///
    /// # Errors
    ///
    /// [`Refusal::Manifest`] naming the first thing wrong.
    pub fn parse(text: &str) -> Result<Self, Refusal> {
        let manifest: Self =
            serde_json::from_str(text).map_err(|e| Refusal::Manifest(e.to_string()))?;
        knobas_source::instance::validate_instance_id(&manifest.adapter_kind).map_err(|e| {
            Refusal::Manifest(format!(
                "adapter_kind {:?} is not an adapter kind: {e}",
                manifest.adapter_kind
            ))
        })?;
        if manifest.adapter_version.trim().is_empty() {
            return Err(Refusal::Manifest("adapter_version is empty".to_owned()));
        }
        manifest.interface()?;
        manifest.host_patterns()?;
        manifest.limits()?;
        manifest.check_kept()?;
        manifest.check_permissions()?;
        let file = &manifest.artifact.file;
        // One normal component, and no `:`: on Windows `C:x.wasm` is a
        // drive-relative path, which `Path::join` would follow off the release.
        let bare = std::path::Path::new(file).file_name() == Some(std::ffi::OsStr::new(file));
        if !bare || file.contains(['/', '\\', ':', '\0']) {
            return Err(Refusal::Manifest(format!(
                "artifact.file {file:?} must be a file name beside the manifest"
            )));
        }
        let hash = &manifest.artifact.sha256;
        if hash.len() != 64 || !hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
            return Err(Refusal::Manifest(format!(
                "artifact.sha256 {hash:?} is not 64 lower-case hex digits"
            )));
        }
        Ok(manifest)
    }

    /// The `hosts` entries, read.
    ///
    /// # Errors
    ///
    /// [`Refusal::Manifest`] naming the first entry that is neither a fixed
    /// host nor a whole-entry template.
    pub fn host_patterns(&self) -> Result<Vec<crate::allow::HostPattern>, Refusal> {
        self.hosts
            .iter()
            .map(|entry| crate::allow::HostPattern::parse(entry).map_err(Refusal::Manifest))
            .collect()
    }

    /// The limits every call into the adapter is held to: what it asks
    /// for, each absent one at the host's default.
    ///
    /// # Errors
    ///
    /// [`Refusal::Limits`] for one that is zero or above the host's maximum.
    pub fn limits(&self) -> Result<crate::limits::Limits, Refusal> {
        crate::limits::Limits::from_manifest(&self.limits).map_err(Refusal::Limits)
    }

    /// A kept-memory bound comes from a manifest of 1.8.0 or later, whose
    /// component can import `memory` (#2665): an older one would show the
    /// reader a bound it can never use.
    fn check_kept(&self) -> Result<(), Refusal> {
        let interface = self.interface()?;
        if self.limits.kept_kib.is_some() && interface.before(crate::FAMILIES_FROM) {
            return Err(Refusal::Manifest(format!(
                "limits.kept_kib is asked for from {PACKAGE}@{}, and the manifest names \
                 {interface}",
                crate::FAMILIES_FROM
            )));
        }
        Ok(())
    }

    /// The permission list holds no id twice and no blank sentence, and
    /// comes from a manifest of 1.8.0 or later, whose component can ask what
    /// it holds. An unknown id or a missing field never decodes.
    fn check_permissions(&self) -> Result<(), Refusal> {
        if !self.permissions.is_empty() {
            let interface = self.interface()?;
            if interface.before(crate::FAMILIES_FROM) {
                return Err(Refusal::Manifest(format!(
                    "permissions are asked for from {PACKAGE}@{}, and the manifest names \
                     {interface}",
                    crate::FAMILIES_FROM
                )));
            }
        }
        for (at, ask) in self.permissions.iter().enumerate() {
            if ask.without.trim().is_empty() {
                return Err(Refusal::Manifest(format!(
                    "permission {:?} says nothing on what stops working without it",
                    ask.id.id()
                )));
            }
            if self.permissions[..at]
                .iter()
                .any(|earlier| earlier.id == ask.id)
            {
                return Err(Refusal::Manifest(format!(
                    "permission {:?} is asked for twice",
                    ask.id.id()
                )));
            }
        }
        Ok(())
    }

    /// The interface version the manifest names.
    ///
    /// # Errors
    ///
    /// [`Refusal::Manifest`] when it is not `major.minor.patch`.
    pub fn interface(&self) -> Result<Version, Refusal> {
        Version::parse(&self.interface_version).ok_or_else(|| {
            Refusal::Manifest(format!(
                "interface_version {:?} is not major.minor.patch",
                self.interface_version
            ))
        })
    }
}

/// Run every static check on `manifest` and the artifact bytes it names.
///
/// Blocks while the component describes itself (see
/// [`WasmAdapter::from_bytes`]).
///
/// # Errors
///
/// The [`Refusal`] of the first check that fails.
pub fn check(manifest: Manifest, artifact: Vec<u8>) -> Result<Checked, Refusal> {
    let interface = manifest.interface()?;
    if !interface.is_hosted() {
        return Err(Refusal::UnsupportedInterface { found: interface });
    }
    let found = sha256(&artifact);
    if found != manifest.artifact.sha256 {
        return Err(Refusal::HashMismatch {
            expected: manifest.artifact.sha256.clone(),
            found,
        });
    }
    let adapter = WasmAdapter::from_bytes(&artifact).map_err(|e| match e {
        LoadError::Unsupported { found } => Refusal::InterfaceMismatch {
            manifest: interface,
            component: found,
        },
        LoadError::Descriptor(reason) => Refusal::Descriptor(reason),
        other => Refusal::NotAnAdapter(other.to_string()),
    })?;
    if adapter.version() != interface {
        return Err(Refusal::InterfaceMismatch {
            manifest: interface,
            component: adapter.version(),
        });
    }
    check_descriptor(&manifest, &adapter.template())?;
    check_docs(&adapter.template(), adapter.projects())?;
    let adapter = adapter
        .with_hosts(manifest.host_patterns()?)
        .with_limits(manifest.limits()?);
    Ok(Checked {
        manifest,
        adapter,
        artifact,
    })
}

/// The descriptor's half of the static checks: it names the manifest's
/// kind and version, every host template names a key its `config_schema`
/// declares (or `base_url`), its role claims hold, it claims the passwords
/// role only under the passwords permission, and it keeps every static
/// [`Rule`] (#2658).
///
/// # Errors
///
/// [`Refusal::Disagrees`], [`Refusal::Manifest`],
/// [`Refusal::UndeclaredTemplate`], [`Refusal::Role`],
/// [`Refusal::PasswordsUnasked`] or [`Refusal::Rule`].
pub fn check_descriptor(manifest: &Manifest, descriptor: &SourceDescriptor) -> Result<(), Refusal> {
    let disagrees = |field, manifest: &str, descriptor: &str| Refusal::Disagrees {
        field,
        manifest: manifest.to_owned(),
        descriptor: descriptor.to_owned(),
    };
    if descriptor.adapter_kind != manifest.adapter_kind {
        return Err(disagrees(
            "adapter_kind",
            &manifest.adapter_kind,
            &descriptor.adapter_kind,
        ));
    }
    if descriptor.adapter_version != manifest.adapter_version {
        return Err(disagrees(
            "adapter_version",
            &manifest.adapter_version,
            &descriptor.adapter_version,
        ));
    }
    let declared = crate::allow::declared_keys(&descriptor.config_schema);
    for pattern in manifest.host_patterns()? {
        if let Some(key) = pattern.template_key()
            && !crate::allow::resolvable(key, &declared)
        {
            return Err(Refusal::UndeclaredTemplate {
                key: key.to_owned(),
            });
        }
    }
    // A page's own fault first (#2725): the role check would refuse a page
    // on another adapter's role, or on a role claimed twice, for the claim.
    if let Err(reason) = Rule::Pages.check(descriptor) {
        return Err(Refusal::Rule(Broken {
            rule: Rule::Pages,
            reason,
        }));
    }
    knobas_source::role::check(descriptor)?;
    check_passwords_permission(manifest, descriptor)?;
    match broken_rules(descriptor).into_iter().next() {
        Some(broken) => Err(Refusal::Rule(broken)),
        None => Ok(()),
    }
}

/// A component may claim the passwords role (ADR-0056) only when its
/// manifest asks for the `passwords` permission, required or optional
/// (ADR-0065 *The two permissions*, #2668): the install dialog then says, in
/// plain words, that it reads passwords. Whether the reader holds it is the
/// confirm's to say; a source of an adapter that does not fills nothing of
/// the role, which the host enforces.
///
/// # Errors
///
/// [`Refusal::PasswordsUnasked`].
pub fn check_passwords_permission(
    manifest: &Manifest,
    descriptor: &SourceDescriptor,
) -> Result<(), Refusal> {
    let claims = descriptor
        .roles
        .iter()
        .any(|claim| claim.role == knobas_source::role::PASSWORDS);
    let asks = manifest
        .permissions
        .iter()
        .any(|ask| ask.id == crate::permission::Permission::Passwords);
    if (claims || descriptor.passwords.is_some()) && !asks {
        return Err(Refusal::PasswordsUnasked);
    }
    Ok(())
}

/// The docs half of the static checks (ADR-0040, #2442): a descriptor that
/// claims the wiki role is accepted only from a component that exports the
/// docs projection (`projects`), since its pages are drawn and indexed from
/// nothing else.
///
/// # Errors
///
/// [`Refusal::NoDocsProjection`].
pub fn check_docs(descriptor: &SourceDescriptor, projects: bool) -> Result<(), Refusal> {
    let role = knobas_source::role::WIKI;
    let claims = descriptor.roles.iter().any(|claim| claim.role == role);
    if claims && !projects {
        return Err(Refusal::NoDocsProjection { role });
    }
    Ok(())
}

#[cfg(test)]
mod interface_tests {
    use super::*;

    fn asking_for(version: &str) -> Manifest {
        Manifest::parse(&format!(
            r#"{{"adapter_kind": "vault", "adapter_version": "1.0.0",
                "interface_version": "{version}", "hosts": [],
                "artifact": {{"file": "vault.wasm", "sha256": "{}"}}}}"#,
            "a".repeat(64)
        ))
        .unwrap()
    }

    /// A manifest that asks for 1.21.0 or 1.22.0 gets past the interface
    /// check (to the hash, which the empty artifact fails); 1.23.0 and 2.0.0
    /// are refused, naming what this knobas hosts (#2648, #2721, #2778,
    /// #2787, #2825, #2839, #2858, #2871, #2937, #2935, #3019, #3039, #3050, #2855,
    /// #3145).
    #[test]
    fn a_manifest_asking_for_1_22_is_hosted_and_1_23_or_2_0_refused() {
        for version in ["1.21.0", "1.22.0"] {
            let hosted = check(asking_for(version), Vec::new()).err();
            assert!(
                matches!(hosted, Some(Refusal::HashMismatch { .. })),
                "{version}: {hosted:?}"
            );
        }
        for version in ["1.23.0", "2.0.0"] {
            let refused = check(asking_for(version), Vec::new()).unwrap_err();
            assert!(
                matches!(refused, Refusal::UnsupportedInterface { .. }),
                "{refused:?}"
            );
            assert_eq!(
                refused.to_string(),
                format!(
                    "the manifest asks for knobas:adapter@{version}, and this knobas hosts \
                     knobas:adapter@1.x up to 1.22.0"
                )
            );
        }
    }
}

#[cfg(test)]
mod password_tests {
    use super::*;

    fn descriptor(extra: serde_json::Value) -> SourceDescriptor {
        let mut wire = serde_json::json!({
            "id": "vault", "adapter_kind": "vault", "name": "Vault",
            "capabilities": [], "adapter_version": "1.0.0", "auth_methods": [],
            "write_ops": [], "entity_kinds": [], "config_schema": {}
        });
        for (key, value) in extra.as_object().unwrap() {
            wire[key] = value.clone();
        }
        serde_json::from_value(wire).unwrap()
    }

    /// The descriptor must name the manifest's kind and version; a host
    /// template must name a key its config declares (the final suite's
    /// mutants: the whole check replaced by `Ok` went unseen in this crate).
    #[test]
    fn a_descriptor_that_disagrees_with_its_manifest_is_refused() {
        let manifest = |hosts: &str| {
            Manifest::parse(&format!(
                r#"{{"adapter_kind": "vault", "adapter_version": "1.0.0",
                    "interface_version": "1.7.0", "hosts": [{hosts}],
                    "artifact": {{"file": "vault.wasm", "sha256": "{}"}}}}"#,
                "a".repeat(64)
            ))
            .unwrap()
        };
        let agrees = descriptor(serde_json::json!({}));
        assert!(check_descriptor(&manifest(""), &agrees).is_ok());
        let other_kind = descriptor(serde_json::json!({ "adapter_kind": "safe" }));
        assert!(matches!(
            check_descriptor(&manifest(""), &other_kind),
            Err(Refusal::Disagrees {
                field: "adapter_kind",
                ..
            })
        ));
        let other_version = descriptor(serde_json::json!({ "adapter_version": "2.0.0" }));
        assert!(matches!(
            check_descriptor(&manifest(""), &other_version),
            Err(Refusal::Disagrees {
                field: "adapter_version",
                ..
            })
        ));
        assert!(matches!(
            check_descriptor(&manifest(r#""{tenant}""#), &agrees),
            Err(Refusal::UndeclaredTemplate { .. })
        ));
    }

    fn manifest(permissions: &str) -> Manifest {
        Manifest::parse(&format!(
            r#"{{"adapter_kind": "vault", "adapter_version": "1.0.0",
                "interface_version": "1.8.0",
                "artifact": {{"file": "vault.wasm", "sha256": "{}"}},
                "permissions": {permissions}}}"#,
            "a".repeat(64)
        ))
        .unwrap()
    }

    /// ADR-0056 as ADR-0065 amends it (#2668): a component that claims the
    /// passwords role, or says what it offers as one, installs only from a
    /// manifest that asks for the `passwords` permission, required or not; one
    /// that asks for another, or none, is refused by this sentence.
    #[test]
    fn a_passwords_claim_installs_only_under_the_passwords_permission() {
        let plain = descriptor(serde_json::json!({}));
        assert!(check_passwords_permission(&manifest("[]"), &plain).is_ok());
        let claimed = descriptor(serde_json::json!({
            "roles": [{"role": "passwords", "reads": ["read_secret"]}]
        }));
        let offers = descriptor(serde_json::json!({
            "passwords": {"one_time_codes": true, "expiry": false, "usage_comments": false,
                          "audit_log": false, "history": null, "attachments": false,
                          "access_requests": false}
        }));
        let credential =
            manifest(r#"[{"id": "credential", "required": true, "without": "No sign-in."}]"#);
        for unasked in [manifest("[]"), credential] {
            for d in [&claimed, &offers] {
                let refused = check_passwords_permission(&unasked, d).unwrap_err();
                assert!(matches!(refused, Refusal::PasswordsUnasked), "{refused:?}");
                assert_eq!(
                    refused.to_string(),
                    "the adapter claims the passwords role, and its manifest does not ask for \
                     the passwords permission, without which knobas lets no adapter read a \
                     password"
                );
            }
        }
        for required in ["true", "false"] {
            let asked = manifest(&format!(
                r#"[{{"id": "passwords", "required": {required}, "without": "No secret shows."}}]"#
            ));
            assert!(check_passwords_permission(&asked, &claimed).is_ok());
            assert!(check_passwords_permission(&asked, &offers).is_ok());
        }
    }
}

#[cfg(test)]
mod permission_tests {
    use super::*;
    use crate::permission::{Ask, Permission};

    fn asking(interface: &str, permissions: &str) -> Result<Manifest, Refusal> {
        Manifest::parse(&format!(
            r#"{{"adapter_kind": "vault", "adapter_version": "1.0.0",
                "interface_version": "{interface}",
                "artifact": {{"file": "vault.wasm", "sha256": "{}"}},
                "permissions": {permissions}}}"#,
            "a".repeat(64)
        ))
    }

    fn refusal(interface: &str, permissions: &str) -> String {
        asking(interface, permissions).unwrap_err().to_string()
    }

    /// The manifest lists each permission with its id, whether it is
    /// required, and the author's sentence; a manifest without the list asks
    /// for none (#2659).
    #[test]
    fn a_manifest_reads_each_permission_it_asks_for() {
        let manifest = asking(
            "1.8.0",
            r#"[{"id": "credential", "required": true, "without": "Nothing signs in."},
                {"id": "passwords", "required": false, "without": "No secret shows."}]"#,
        )
        .unwrap();
        assert_eq!(
            manifest.permissions,
            [
                Ask {
                    id: Permission::Credential,
                    required: true,
                    without: "Nothing signs in.".to_owned(),
                },
                Ask {
                    id: Permission::Passwords,
                    required: false,
                    without: "No secret shows.".to_owned(),
                },
            ]
        );
        let none = Manifest::parse(&format!(
            r#"{{"adapter_kind": "vault", "adapter_version": "1.0.0",
                "interface_version": "1.7.0",
                "artifact": {{"file": "vault.wasm", "sha256": "{}"}}}}"#,
            "a".repeat(64)
        ))
        .unwrap();
        assert!(none.permissions.is_empty());
    }

    /// An id the host does not know, a permission without its sentence, one
    /// asked twice, and a list from a manifest older than 1.8.0 (whose
    /// component could not ask what it holds) are refused at install.
    #[test]
    fn an_unknown_id_or_a_permission_without_its_sentence_is_refused() {
        let unknown = refusal(
            "1.8.0",
            r#"[{"id": "disk", "required": true, "without": "No files."}]"#,
        );
        assert!(
            unknown.starts_with("the manifest is not well formed: "),
            "{unknown}"
        );
        assert!(
            unknown.contains(
                "permission \"disk\" is not one this knobas knows (credential, passwords)"
            ),
            "{unknown}"
        );
        let unsaid = refusal("1.8.0", r#"[{"id": "credential", "required": true}]"#);
        assert!(unsaid.contains("missing field `without`"), "{unsaid}");
        let blank = refusal(
            "1.8.0",
            r#"[{"id": "credential", "required": true, "without": "  "}]"#,
        );
        assert_eq!(
            blank,
            "the manifest is not well formed: permission \"credential\" says nothing on what \
             stops working without it"
        );
        let undecided = refusal("1.8.0", r#"[{"id": "credential", "without": "x"}]"#);
        assert!(
            undecided.contains("missing field `required`"),
            "{undecided}"
        );
        let twice = refusal(
            "1.8.0",
            r#"[{"id": "credential", "required": true, "without": "a"},
                {"id": "credential", "required": false, "without": "b"}]"#,
        );
        assert_eq!(
            twice,
            "the manifest is not well formed: permission \"credential\" is asked for twice"
        );
        let older = refusal(
            "1.7.0",
            r#"[{"id": "credential", "required": true, "without": "a"}]"#,
        );
        assert_eq!(
            older,
            "the manifest is not well formed: permissions are asked for from \
             knobas:adapter@1.8.0, and the manifest names 1.7.0"
        );
    }

    /// The kept memory's bound is a 1.8.0 key, gated as the permissions are:
    /// a component built against 1.7.0 or earlier cannot import `memory`, so
    /// install would show a bound it can never use.
    #[test]
    fn a_kept_memory_bound_is_refused_below_1_8() {
        let kept = |interface: &str| {
            Manifest::parse(&format!(
                r#"{{"adapter_kind": "vault", "adapter_version": "1.0.0",
                    "interface_version": "{interface}",
                    "artifact": {{"file": "vault.wasm", "sha256": "{}"}},
                    "limits": {{"kept_kib": 2048}}}}"#,
                "a".repeat(64)
            ))
        };
        assert_eq!(kept("1.8.0").unwrap().limits.kept_kib, Some(2048));
        assert_eq!(
            kept("1.5.0").unwrap_err().to_string(),
            "the manifest is not well formed: limits.kept_kib is asked for from \
             knobas:adapter@1.8.0, and the manifest names 1.5.0"
        );
    }
}

#[cfg(test)]
mod rule_tests {
    use super::*;

    fn manifest() -> Manifest {
        Manifest::parse(&format!(
            r#"{{"adapter_kind": "harbour", "adapter_version": "1.0.0",
                "interface_version": "1.7.0",
                "artifact": {{"file": "harbour.wasm", "sha256": "{}"}}}}"#,
            "a".repeat(64)
        ))
        .unwrap()
    }

    /// A descriptor that keeps every rule, with `extra` laid over it.
    fn descriptor(extra: serde_json::Value) -> SourceDescriptor {
        let mut wire = serde_json::json!({
            "id": "harbour", "adapter_kind": "harbour", "name": "Harbour",
            "capabilities": ["Write"], "adapter_version": "1.0.0", "auth_methods": [],
            "write_ops": ["comment", "source_action"], "source_actions": ["book_repair"],
            "entity_kinds": [], "config_schema": {}
        });
        for (key, value) in extra.as_object().unwrap() {
            wire[key] = value.clone();
        }
        serde_json::from_value(wire).unwrap()
    }

    fn breaking(rule: Rule) -> SourceDescriptor {
        descriptor(match rule {
            Rule::WriteOps => serde_json::json!({ "capabilities": [] }),
            Rule::SourceActions => {
                serde_json::json!({ "source_actions": ["book_repair", "book_repair"] })
            }
            Rule::UrlForms => serde_json::json!({
                "url_forms": [{ "kind": "berth", "template": "/berths/{}", "fields": [] }]
            }),
            Rule::CodePages => serde_json::json!({
                "code_pages": { "repository": "{repo}", "file": "/{repo}/src/{ref}/{path}",
                                "commit": "/{repo}/commit/{sha}",
                                "range": "/{repo}/compare/{base}...{head}",
                                "pull_request": "/{repo}/pulls/{pr}" }
            }),
            Rule::CredentialSpelling => serde_json::json!({
                "auth_methods": ["Pat"], "credential_spelling": { "query": "api key" }
            }),
            Rule::UndeclaredReasons => serde_json::json!({
                "undeclared_reasons": { "comment": "Add an account." }
            }),
            Rule::EditorName => serde_json::json!({
                "payload_paths": [{ "kind": "berth", "editor_name": [["by", "name"]] }]
            }),
            Rule::SearchAliases => serde_json::json!({ "search_aliases": ["hb", "Harbour"] }),
            Rule::MirrorListings => serde_json::json!({
                "entity_kinds": [{ "id": "berth", "label": "Berth", "plural": "Berths",
                                   "monogram": "B", "full_sync_exhaustive": true }],
                "mirror_listings": [{ "kind": "berth", "section": " ", "holds": "berth" }]
            }),
            Rule::TreeShape => serde_json::json!({
                "tree_shape": { "repository": "dock", "default_branch": ["default_branch"],
                                "branch": "berth", "branch_name": ["name"],
                                "branch_commit": ["commit", "id"] }
            }),
            Rule::TreeSections => serde_json::json!({
                "entity_kinds": [{ "id": "berth", "label": "Berth", "plural": "Berths",
                                   "monogram": "B", "full_sync_exhaustive": true }],
                "tree_sections": { "kinds": ["berth"], "dir": "files", "file": "files" }
            }),
            Rule::HeldShape => serde_json::json!({
                "held_shape": { "kind": "dock", "section": "diff", "state": ["state"],
                                "open": "open", "base": ["base_sha"], "head": ["head_sha"] }
            }),
            Rule::ConfigProjects => serde_json::json!({
                "config_schema": { "properties": { "harbours": { "type": "array" } } },
                "payload_paths": [{ "kind": "board", "frame": "saved_view",
                                    "config_projects": "harbors" }]
            }),
            Rule::SavedViewPaths => serde_json::json!({
                "payload_paths": [{ "kind": "berth", "view_kind": [["shape"]] }]
            }),
            Rule::Pages => serde_json::json!({
                "roles": [{ "role": "harbour:desk", "page": { "name": " " } }]
            }),
            Rule::Expiry => serde_json::json!({
                "payload_paths": [{ "kind": "berth", "expiry": {
                    "finished": [], "rest": [{ "value": "done", "keep": "1d" }] } }]
            }),
            Rule::LeavesWithParent => serde_json::json!({
                "payload_paths": [{ "kind": "berth", "leaves_with_parent": true }]
            }),
            Rule::OpensAt => serde_json::json!({
                "payload_paths": [{ "kind": "berth", "opens_at": {
                    "page": "harbour:desk", "path": "berth" } }]
            }),
            Rule::NavCounts => serde_json::json!({
                "payload_paths": [{ "kind": "berth", "nav_counts": ["warn"], "state": [
                    { "at": ["state"], "values": [{ "value": "failed", "tone": "err" }] }] }]
            }),
            Rule::Unread => serde_json::json!({
                "payload_paths": [{ "kind": "berth", "unread": ["warn"], "state": [
                    { "at": ["state"], "values": [{ "value": "failed", "tone": "err" }] }] }]
            }),
            Rule::DirectActions => {
                serde_json::json!({ "direct_actions": [{ "id": "test_berth" }] })
            }
            Rule::ComparesRead => serde_json::json!({ "compares_read": ["save_berth"] }),
        })
    }

    /// Install's *opens at* rule holds a kind's `with` (#2937): a kind it
    /// names that the descriptor does not declare is refused, naming both;
    /// one it declares, under the kind and named and keyed, installs.
    #[test]
    fn install_refuses_a_kind_handing_one_the_descriptor_does_not_declare() {
        let handing = |with: &str| {
            descriptor(serde_json::json!({
                "roles": [{ "role": "harbour:desk", "page": { "name": "Desk" } }],
                "entity_kinds": [
                    { "id": "berth", "label": "Berth", "plural": "Berths",
                      "monogram": "B", "full_sync_exhaustive": true },
                    { "id": "log", "label": "Log", "plural": "Logs",
                      "monogram": "L", "full_sync_exhaustive": false }
                ],
                "payload_paths": [
                    { "kind": "berth", "opens_at": {
                        "page": "harbour:desk", "path": "berth/{key}", "with": [with] } },
                    { "kind": "log", "parent": [{ "kind": "berth", "at": ["berth"],
                        "names": [["name"]], "key": [["key"]] }] }
                ]
            }))
        };
        assert!(check_descriptor(&manifest(), &handing("log")).is_ok());
        let refused = check_descriptor(&manifest(), &handing("trace"))
            .unwrap_err()
            .to_string();
        assert!(
            refused.contains("opens at rule")
                && refused.contains("\"berth\" hands \"trace\"")
                && refused.contains("does not declare"),
            "{refused}"
        );
    }

    /// Install refuses each fault of a page's declaration (#2725) naming
    /// it, before the role check could name the claim instead: a page on a
    /// built-in role, on a role that is no custom role of the adapter, two
    /// on one role, and a name that is blank or too long. A custom role's
    /// page with a good name installs.
    #[test]
    fn install_refuses_each_fault_of_a_page_naming_it() {
        let roles = |roles: serde_json::Value| descriptor(serde_json::json!({ "roles": roles }));
        let desk =
            |name: &str| serde_json::json!({ "role": "harbour:desk", "page": { "name": name } });
        assert!(check_descriptor(&manifest(), &roles(serde_json::json!([desk("Desk")]))).is_ok());
        let long = "x".repeat(33);
        for (claims, says) in [
            (
                serde_json::json!([{ "role": "monitoring", "page": { "name": "Lamps" } }]),
                r#"role "monitoring" declares the page "Lamps", and only a custom role has a page"#,
            ),
            (
                serde_json::json!([{ "role": "quay:desk", "page": { "name": "Desk" } }]),
                r#"role "quay:desk" declares the page "Desk", and it is no custom role of adapter "harbour""#,
            ),
            (
                serde_json::json!([desk("Desk"), desk("Counter")]),
                r#"role "harbour:desk" declares two pages, "Desk" and "Counter""#,
            ),
            (
                serde_json::json!([desk("")]),
                r#"role "harbour:desk" declares a page with a blank name"#,
            ),
            (
                serde_json::json!([desk(&long)]),
                "whose name is 33 characters; a page's name is at most 32",
            ),
        ] {
            let refused = check_descriptor(&manifest(), &roles(claims)).unwrap_err();
            assert!(
                matches!(&refused, Refusal::Rule(broken) if broken.rule == Rule::Pages),
                "{says}: {refused:?}"
            );
            let message = refused.to_string();
            assert!(
                message.starts_with("the adapter's descriptor breaks the pages rule (roles): ")
                    && message.contains(says),
                "{message:?}"
            );
        }
    }

    /// Install refuses a descriptor that breaks any of the rules, and
    /// its sentence names the rule and the declaration (#2658).
    #[test]
    fn install_refuses_a_descriptor_that_breaks_a_rule_naming_it() {
        assert!(check_descriptor(&manifest(), &descriptor(serde_json::json!({}))).is_ok());
        for (rule, says) in [
            (
                Rule::WriteOps,
                "the adapter's descriptor breaks the write ops rule (write_ops): descriptor lists \
                 write_ops",
            ),
            (
                Rule::SourceActions,
                "the adapter's descriptor breaks the source actions rule (source_actions): \
                 descriptor.source_actions has a blank or repeated id \"book_repair\"",
            ),
            (
                Rule::UrlForms,
                "the adapter's descriptor breaks the URL forms rule (url_forms): \"/berths/{}\" \
                 names kind \"berth\"",
            ),
            (
                Rule::CodePages,
                "the adapter's descriptor breaks the code pages rule (code_pages): ",
            ),
            (
                Rule::CredentialSpelling,
                "the adapter's descriptor breaks the credential spelling rule \
                 (credential_spelling): the query parameter \"api key\"",
            ),
            (
                Rule::UndeclaredReasons,
                "the adapter's descriptor breaks the undeclared reasons rule \
                 (undeclared_reasons): descriptor.undeclared_reasons gives a reason for \
                 \"comment\", which write_ops declares",
            ),
            (
                Rule::LeavesWithParent,
                "the adapter's descriptor breaks the leaves with parent rule (payload_paths): \
                 kind \"berth\" leaves with its parent, and ",
            ),
            (
                Rule::Unread,
                "the adapter's descriptor breaks the unread rule (payload_paths): kind \"berth\" ",
            ),
            (
                Rule::EditorName,
                "the adapter's descriptor breaks the editor name rule (payload_paths): kind \
                 \"berth\" declares an `editor_name`",
            ),
            (
                Rule::SearchAliases,
                "the adapter's descriptor breaks the search aliases rule (search_aliases): alias \
                 \"Harbour\"",
            ),
            (
                Rule::MirrorListings,
                "the adapter's descriptor breaks the mirror listings rule (mirror_listings): a \
                 listing of kind \"berth\" names a blank section",
            ),
            (
                Rule::TreeShape,
                "the adapter's descriptor breaks the tree shape rule (tree_shape): ",
            ),
            (
                Rule::TreeSections,
                "the adapter's descriptor breaks the tree sections rule (tree_sections): ",
            ),
            (
                Rule::HeldShape,
                "the adapter's descriptor breaks the held shape rule (held_shape): kind \"dock\" \
                 is not one of the descriptor's entity_kinds",
            ),
            (
                Rule::ConfigProjects,
                "the adapter's descriptor breaks the config projects rule (payload_paths): kind \
                 \"board\" declares config_projects \"harbors\", which is not a property of \
                 config_schema",
            ),
            (
                Rule::SavedViewPaths,
                "the adapter's descriptor breaks the saved view paths rule (payload_paths): kind \
                 \"berth\" declares view_kind, which only a saved_view kind declares",
            ),
            (
                Rule::Pages,
                "the adapter's descriptor breaks the pages rule (roles): role \"harbour:desk\" \
                 declares a page with a blank name",
            ),
            (
                Rule::DirectActions,
                "the adapter's descriptor breaks the direct actions rule (direct_actions): direct \
                 action \"test_berth\" is no source action the descriptor declares",
            ),
            (
                Rule::ComparesRead,
                "the adapter's descriptor breaks the compares read rule (compares_read): \
                 `compares_read` names \"save_berth\", which is no source action the descriptor \
                 declares",
            ),
        ] {
            let refused = check_descriptor(&manifest(), &breaking(rule)).unwrap_err();
            assert!(
                matches!(&refused, Refusal::Rule(broken) if broken.rule == rule),
                "{rule:?}: {refused:?}"
            );
            let message = refused.to_string();
            assert!(message.starts_with(says), "{rule:?}: {message:?}");
        }
    }

    /// The local check fails a component whose `direct_actions` break
    /// battery clause 47's static half (#2877), as install refuses it: one
    /// that is no source action it declares, and one named twice; and,
    /// clause 49's static half (#2885), one declared direct only and a check.
    /// A check and a write it declares, each a source action, install, and so
    /// does a write declared direct only.
    #[test]
    fn install_refuses_a_direct_action_that_is_no_source_action_or_is_named_twice() {
        let direct = |actions: serde_json::Value, ids: serde_json::Value| {
            descriptor(serde_json::json!({ "source_actions": actions, "direct_actions": ids }))
        };
        let both = serde_json::json!(["save_berth", "test_berth"]);
        let kept = direct(
            both.clone(),
            serde_json::json!([{ "id": "test_berth", "check": true }, { "id": "save_berth" }]),
        );
        assert!(check_descriptor(&manifest(), &kept).is_ok());
        let only = direct(
            both.clone(),
            serde_json::json!([{ "id": "test_berth", "check": true }, { "id": "save_berth", "only": true }]),
        );
        assert!(check_descriptor(&manifest(), &only).is_ok());
        for (ids, says) in [
            (
                serde_json::json!([{ "id": "test_berth", "check": true, "only": true }]),
                "direct action \"test_berth\" is declared direct only and a check",
            ),
            (
                serde_json::json!([{ "id": "test_bearth", "check": true }]),
                "direct action \"test_bearth\" is no source action the descriptor declares",
            ),
            (
                serde_json::json!([{ "id": "save_berth" }, { "id": "save_berth" }]),
                "direct action \"save_berth\" is declared twice in `direct_actions`",
            ),
        ] {
            let message = check_descriptor(&manifest(), &direct(both.clone(), ids))
                .expect_err(says)
                .to_string();
            assert!(
                message.starts_with(
                    "the adapter's descriptor breaks the direct actions rule (direct_actions): "
                ) && message.contains(says),
                "{message:?}"
            );
        }
    }

    /// A write op the SPI does not know breaks the write-ops rule too, and
    /// the source-action op with no action breaks the source-actions rule.
    #[test]
    fn an_unknown_write_op_and_an_empty_source_action_list_break_their_rules() {
        let unknown =
            descriptor(serde_json::json!({ "write_ops": ["comment", "source_action", "commnet"] }));
        assert_eq!(
            broken_rules(&unknown)
                .iter()
                .map(|b| b.rule)
                .collect::<Vec<_>>(),
            [Rule::WriteOps]
        );
        let none = descriptor(serde_json::json!({ "source_actions": [] }));
        assert_eq!(
            broken_rules(&none)
                .iter()
                .map(|b| b.rule)
                .collect::<Vec<_>>(),
            [Rule::SourceActions]
        );
    }

    /// `config_projects` names an array property of `config_schema`, on a
    /// saved-view kind: a typo would find no projects and warn of none.
    #[test]
    fn config_projects_names_an_array_property_on_a_saved_view_kind() {
        let declaring = |schema: serde_json::Value, frame: serde_json::Value| {
            descriptor(serde_json::json!({
                "config_schema": { "properties": schema },
                "payload_paths": [{ "kind": "board", "frame": frame,
                                    "config_projects": "harbours" }]
            }))
        };
        let array = serde_json::json!({ "harbours": { "type": "array" } });
        assert_eq!(
            broken_rules(&declaring(array.clone(), serde_json::json!("saved_view"))),
            []
        );
        for (schema, frame, says) in [
            (
                serde_json::json!({ "harbours": { "type": "string" } }),
                serde_json::json!("saved_view"),
                "which config_schema does not type as an array",
            ),
            (
                serde_json::json!({}),
                serde_json::json!("saved_view"),
                "which is not a property of config_schema",
            ),
            (
                array,
                serde_json::json!("pipeline"),
                "which only a saved_view kind declares",
            ),
        ] {
            let broken = broken_rules(&declaring(schema, frame));
            assert_eq!(broken.len(), 1, "{broken:?}");
            assert_eq!(broken[0].rule, Rule::ConfigProjects);
            assert!(broken[0].reason.contains(says), "{}", broken[0].reason);
        }
    }

    /// The guide names every rule install checks, by the name the reader is
    /// shown, in its count: testing.md's static list, the checklist's gate
    /// and its refusal table (the final review of #2638, finding 2: each
    /// ticket edited the list nearest to it, and the checklist fell a rule
    /// behind).
    #[test]
    fn the_guide_names_every_rule_install_checks() {
        const TESTING: &str = include_str!("../../../docs/adapters/testing.md");
        const CHECKLIST: &str = include_str!("../../../docs/adapters/checklist.md");
        const COUNTS: [&str; 23] = [
            "",
            "one",
            "two",
            "three",
            "four",
            "five",
            "six",
            "seven",
            "eight",
            "nine",
            "ten",
            "eleven",
            "twelve",
            "thirteen",
            "fourteen",
            "fifteen",
            "sixteen",
            "seventeen",
            "eighteen",
            "nineteen",
            "twenty",
            "twenty-one",
            "twenty-two",
        ];
        let count = COUNTS[Rule::ALL.len()];
        let opening = format!("the descriptor keeps the {count} static rules (");
        let listed = TESTING
            .split_once(opening.as_str())
            .and_then(|(_, rest)| rest.split_once(':'))
            .map(|(list, _)| list.split(", ").collect::<Vec<_>>())
            .unwrap_or_else(|| panic!("testing.md does not count {count} rules"));
        assert_eq!(
            listed,
            Rule::ALL.map(Rule::name),
            "testing.md's static list, in install's order"
        );
        assert!(
            CHECKLIST.contains(&format!("holds the descriptor to {count} rules")),
            "checklist.md does not count {count} rules"
        );
        for rule in Rule::ALL {
            let (name, declaration) = (rule.name(), rule.declaration());
            assert!(
                CHECKLIST.contains(&format!("**{name}**")),
                "checklist.md's gate leaves out {name}"
            );
            assert!(
                CHECKLIST.contains(&format!(
                    "`the adapter's descriptor breaks the {name} rule ({declaration}): …`"
                )),
                "checklist.md's refusal table has no row for {name}"
            );
        }
    }

    /// What the local check says of a write's follow (#2805): a source that
    /// writes and refreshes the kind by id follows a run until it finishes,
    /// whatever it rests in, and any other kind until it rests in a declared
    /// state; without the write, the refresh or a resting state, no line.
    #[test]
    fn a_kind_is_followed_where_it_is_written_refreshed_and_rests() {
        let kinds = |refreshes: bool| {
            serde_json::json!(["run", "transfer", "berth"].map(|id| serde_json::json!({
                "id": id, "label": id, "plural": id, "monogram": "K",
                "full_sync_exhaustive": true, "refreshes": refreshes
            })))
        };
        let expiry = serde_json::json!({
            "finished": [["finished"]],
            "rest": [{ "value": "done", "keep": "1d" }, { "value": "failed", "keep": "7d" }]
        });
        let paths = serde_json::json!([
            { "kind": "run", "frame": "run", "expiry": expiry },
            { "kind": "transfer", "expiry": expiry },
            { "kind": "berth" }
        ]);
        let source = |capabilities: serde_json::Value, refreshes: bool| {
            descriptor(serde_json::json!({
                "capabilities": capabilities,
                "entity_kinds": kinds(refreshes),
                "payload_paths": paths,
            }))
        };
        assert_eq!(
            followed_kinds(&source(serde_json::json!(["Write", "Refresh"]), true)),
            [
                "kind run is followed after a write until it finishes",
                "kind transfer is followed after a write until it rests in done or failed",
            ]
        );
        assert!(followed_kinds(&source(serde_json::json!(["Write", "Refresh"]), false)).is_empty());
        assert!(followed_kinds(&source(serde_json::json!(["Write"]), true)).is_empty());
        assert!(followed_kinds(&source(serde_json::json!(["Refresh"]), true)).is_empty());
    }
}
