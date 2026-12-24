//! **Live reads, kept cheap** (spec #2234, *Step 1*; ADR-0032): the built
//! source each live read is asked of, and the read cache in front of the
//! source view.
//!
//! # One source per source (#2240)
//!
//! A live read used to build its adapter afresh and ask the keychain for its
//! credential before it sent a single request. [`LiveSources::source`] builds
//! each configured source once and lends the same instance to every read
//! after. It is rebuilt when what it was built from changes: its
//! configuration row, read per call as before (kind, name, address,
//! authentication method, adapter config), or its credential, which the app
//! changes in one place each (*Re-enter*, *Remove*) and which calls
//! [`LiveSources::forget`]. A source whose row is gone is dropped and refused
//! as before.
//!
//! # The read cache (#2239)
//!
//! In memory, never in the mirror's tables; a page's reads are also held
//! between sessions (below, ADR-0042). A view that stands
//! [`Standing::Fixed`] (a file at a whole commit sha) is kept for the session, keyed by the built
//! instance, the entity and the section, and the same ask again is answered
//! from here with no request to the source. A [`Standing::Live`] view is
//! read every time and kept nowhere. The cache is bounded by the bytes its
//! views take as JSON, and drops the least recently used first; a dropped
//! view is read again on demand. A rebuilt source keys its views anew, and
//! the old instance's are dropped with it: a new address may be another
//! server, a new credential may read less.
//!
//! **A view's standing is kept beside it** (#2674, ADR-0065): a built-in
//! says it before the read (`Source::view_standing`), an external adapter
//! with its answer (`Source::view_with_standing`), and either way the cache
//! is looked in first, so nothing is asked of the source before the read.
//! A view held between sessions keeps the standing its source said with it.
//!
//! # Moving reads (#2242) and grants (#2241)
//!
//! A view the adapter says is [`Standing::Moving`] -- keyed by a branch name,
//! a branch list, a tree by branch -- is kept the same way, and the same ask
//! again is answered from here at once while it is read again behind the
//! answer: one read per view at a time, whose answer replaces the kept one
//! for the next ask. A read behind that fails leaves the kept answer and
//! says nothing; one whose answer differs tells [`LiveSources::on_fresh`]'s
//! listener, which tells the shell (`view:fresh`), so a page showing it
//! draws it again. [`LiveSources::refused`] keeps a write's grants the same
//! way where the adapter says they move (`Source::refusal_standing`): Gitea's
//! probe is asked once per repository, not once per file opened. An external
//! adapter says the standing with its answer instead
//! (`Source::refused_writes_with_standing`, #2652, ADR-0065), and the
//! standing is kept beside the answer, so nothing is asked before the read.
//!
//! # Pages show what knobas last read (ADR-0042)
//!
//! A page's view ([`LiveSources::shown`]) that is not fixed -- moving, or
//! live -- is answered from what knobas last read whenever it holds one: the
//! cache above first, then the held reads kept between sessions
//! (`sync.held_read`, [`super::held`]), each with when it was read; and read
//! again behind the answer, as a moving view is. Only a view knobas has never
//! read waits for the source. A read behind that lands is held for the next
//! session too. The shell is told (`view:fresh`) when the answer moved, and
//! also when an answer older than [`HELD_AFTER`] was confirmed or could not
//! be, with the source's failure, so the page can say from when it is.
//!
//! # Bytes (#2256)
//!
//! A file's bytes ([`LiveSources::bytes`]: a README's image, a PDF) are kept
//! the same way where the read stands fixed (at a whole sha:
//! `Source::bytes_standing` before the read for a built-in, the answer's own
//! standing for an external adapter, #2672), under the same bound,
//! measured by their length; a refusal over the cap is kept too, as the
//! nothing it holds. A byte read at a moving name is read every time.
//!
//! What is kept is the adapter's answer. The app's own work on it -- the
//! rule-7 check against the mirror, a row's commit hint -- is done on every
//! read, because the mirror moves under a fixed view.

use std::collections::{BTreeMap, HashMap};
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use chrono::{DateTime, Utc};

use knobas_secrets::SecretStore;
use knobas_source::grants::{RefusedWrite, WriteAsk};
use knobas_source::view::{FileBytes, LooseBytes, SourceView, Standing, WithStanding};
use knobas_source::{AuthMethod, Source, SourceError};
use knobas_sync::scheduler::AdapterRegistry;
use sqlx::PgPool;

use super::crud::{Credential, instance_from};
use super::{SecretInput, SourcesError};

/// How many bytes of answers the cache holds by default: a few hundred files
/// at the view's own one-megabyte cap, far more of ordinary ones, beside one
/// byte read at its 50 MiB cap ([`knobas_source::view::BYTES_CAP`], #2256)
/// -- which a 64 MiB bound would have kept by dropping nearly every view.
pub const DEFAULT_BOUND: usize = 128 * 1024 * 1024;

/// How an unchanging loose file's read under way landed (#2891): its bytes
/// are in the read cache, or the answer with no bytes to keep.
#[derive(Clone)]
enum LooseLanding {
    Kept,
    Said(Arc<Result<Option<LooseBytes>, SourceError>>),
}

/// What an asker of an unchanging loose file's bytes does next.
enum LooseTurn {
    Kept(Arc<LooseBytes>),
    Wait(tokio::sync::watch::Receiver<Option<LooseLanding>>),
    Ask(LooseAsking),
}

/// The one read of a loose file under way: told how it lands, and no longer
/// under way once dropped, answered or not.
struct LooseAsking {
    live: LiveSources,
    key: Key,
    tell: tokio::sync::watch::Sender<Option<LooseLanding>>,
}

impl Drop for LooseAsking {
    fn drop(&mut self) {
        let mut asking = self
            .live
            .0
            .loose
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        asking.remove(&self.key);
    }
}

/// `answer` once more, for another asker. An error is copied through its
/// JSON, the form it crosses from a component in.
fn again(
    answer: &Result<Option<LooseBytes>, SourceError>,
) -> Result<Option<LooseBytes>, SourceError> {
    match answer {
        Ok(read) => Ok(read.clone()),
        Err(error) => Err(serde_json::to_value(error)
            .and_then(serde_json::from_value)
            .unwrap_or_else(|_| SourceError::protocol(error.to_string()))),
    }
}

/// The built sources and the read cache, one per app (held by
/// [`SourcesState`](super::SourcesState)). Cheap to clone: clones share both.
#[derive(Clone)]
pub struct LiveSources(Arc<Inner>);

struct Inner {
    /// One slot per source id. The slot's own lock is held across a build,
    /// so two reads of one source do not both ask the keychain, and a slow
    /// keychain for one source holds up no other.
    built: Mutex<HashMap<String, Arc<tokio::sync::Mutex<Option<Built>>>>>,
    reads: Mutex<Reads>,
    /// The reads of an unchanging loose file's bytes under way, by its key
    /// ([`LiveSources::loose_once`]).
    loose: Mutex<HashMap<Key, tokio::sync::watch::Receiver<Option<LooseLanding>>>>,
    /// Each build's number, which the views read through it are keyed by.
    builds: AtomicU64,
    /// Advanced by every [`LiveSources::forget`]. A build that saw it move
    /// since it read the configuration row is lent to its own read only.
    forgets: AtomicU64,
    /// The keys a read behind is under way for: one at a time each, and
    /// whether it was asked for again meanwhile, so one more runs after it.
    behind: Mutex<HashMap<Key, bool>>,
    /// How many reads behind are under way, and their end's signal.
    pending: AtomicUsize,
    idle: tokio::sync::Notify,
    /// Told of a read behind whose answer moved.
    fresh: Mutex<Option<Listener>>,
    /// The keys a read behind just told the shell of, and when: the page's
    /// own read of the fresh answer, which follows within [`ECHO_WINDOW`],
    /// is answered from it with no read behind ([`LiveSources::echo`]).
    told: Mutex<HashMap<Key, std::time::Instant>>,
    /// Where reads are held between sessions, once the app says
    /// ([`LiveSources::hold_in`]); none in a test that does not.
    store: Mutex<Option<PgPool>>,
    /// By build: the source's id and what it was built from short of its
    /// credential, which a held read is keyed by.
    recipes: Mutex<HashMap<u64, (String, serde_json::Value)>>,
    /// The items a watch's catch-up refreshed that the mirror still does not
    /// hold as their rows show (#2746): not asked again while the row shows
    /// the same state.
    tried: Mutex<super::catch_up::Tried>,
    /// What a catch-up's refreshes left in the mirror (#2770): not a change
    /// that overtakes the read it followed.
    caught: Mutex<super::catch_up::Caught>,
    /// The mirror's reads of a draw under way (#3060, #3064): the rail and
    /// a list drawn at the same moment read them once.
    draw_reads: super::page_draw::DrawReads,
}

/// How old an answer a page was given from what knobas held must be for the
/// shell to be told how its read behind went (ADR-0042): a younger one is the
/// read a moment ago, and says nothing.
pub const HELD_AFTER: chrono::TimeDelta = chrono::TimeDelta::seconds(30);

/// How soon after a read behind told the shell its view moved or was
/// confirmed (`view:fresh`) the page's read of that view is its echo: the
/// page reading the answer it was just told of, which is answered from it
/// and not read behind again (the ux13 Windows pass, 2026-11-15: each such
/// tell cost a second read of the forge, the branch list twice a run).
pub const ECHO_WINDOW: std::time::Duration = std::time::Duration::from_secs(5);

/// How long a kept answer about what the credential may write is taken as it
/// is, with no read behind (the ux13 Windows pass, 2026-11-15): Gitea's is
/// two probes on the forge an ask, and grants change only when an
/// administrator acts. A write the source refuses drops them at once
/// ([`LiveSources::forget_grants`]), as a new credential does.
pub const GRANTS_FRESH: chrono::TimeDelta = chrono::TimeDelta::seconds(60);

type Listener = Arc<dyn Fn(ViewFresh) + Send + Sync>;

/// A moving read, made again behind its answer: the source asked once more,
/// its answer as JSON ([`LiveSources::moving_read`]).
pub(crate) type ReadAgain = Arc<
    dyn Fn() -> std::pin::Pin<
            Box<dyn std::future::Future<Output = Result<serde_json::Value, SourceError>> + Send>,
        > + Send
        + Sync,
>;

/// The payload of the shell's `view:fresh` event (#2242): a view the shell
/// was answered from memory was read again behind, and its answer moved, so
/// a page showing it reads it again (from memory, now the fresh answer).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct ViewFresh {
    pub entity_id: String,
    pub section: Option<String>,
    /// The source's failure, where the read behind an answer older than
    /// [`HELD_AFTER`] failed (ADR-0042): the page keeps what it drew, says
    /// from when it is and why it was not read now, and reads nothing again.
    /// Absent on every other telling.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub failed: Option<String>,
}

/// A page's view as [`LiveSources::shown`] answers it (ADR-0042): the view,
/// and when it was read where it is what knobas held rather than a read made
/// now. On the wire it is the view's own object with `held_at` beside its
/// fields, absent for a read made now.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[cfg_attr(feature = "test-util", derive(serde::Deserialize))]
#[ts(export_to = "entity.ts")]
pub struct ShownView {
    #[serde(flatten)]
    pub view: SourceView,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub held_at: Option<DateTime<Utc>>,
    /// The rows ADR-0020 rule 7 drew as plain text because the mirror has not
    /// synced their entity yet, each with the id its adapter named for it
    /// (the third smoothness pass of PR #2479): a page may *read* through it,
    /// as the repository page reads a branch made on the forge since the last
    /// sync, but never link to it, since no item page holds it. Absent on the
    /// wire when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<Unsynced>>", optional)]
    pub unsynced: Vec<Unsynced>,
    /// Where the section is a branch's tree the sync does not store because
    /// it is past the cap (100,000 entries; the stored-trees pass of PR
    /// #2479), how many entries it holds at least: the page says so, and
    /// its folders are read from the source as before. Absent on the wire
    /// otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub tree_unkept: Option<u64>,
    /// Drawn from the mirror's records, not read (#2738, ADR-0042): the
    /// view an adapter's page draws with no network, as of the sync at
    /// `held_at`, which the page says, and whose actions it offers none of
    /// until the source has answered. Absent on the wire when not.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(as = "Option<bool>", optional)]
    pub drawn: bool,
}

/// What [`LiveSources::shown`] answers: the view, when knobas read what it
/// draws where that was earlier, and where the section is a branch's tree
/// past the stored cap, its entries.
pub(crate) type Shown = (Option<SourceView>, Option<DateTime<Utc>>, Option<u64>);

/// One row of a [`ShownView`] whose entity the mirror does not hold yet: its
/// section, its title as drawn, and the id the adapter named for it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "entity.ts")]
pub struct Unsynced {
    pub section: String,
    pub title: String,
    pub entity_id: String,
}

/// A source as built, and what it was built from.
struct Built {
    recipe: Recipe,
    generation: u64,
    source: Arc<dyn Source>,
}

/// What a built source was built from, short of its credential: the
/// configuration row's fields the build reads.
#[derive(Debug, PartialEq)]
struct Recipe {
    adapter_kind: String,
    display_name: String,
    base_url: String,
    method: Option<AuthMethod>,
    config: serde_json::Value,
}

/// A built source, lent to one read.
pub(crate) struct Lent {
    pub(crate) source: Arc<dyn Source>,
    generation: u64,
}

impl Default for LiveSources {
    fn default() -> Self {
        Self::with_bound(DEFAULT_BOUND)
    }
}

impl LiveSources {
    /// An empty set whose cache holds at most `bound` bytes of views.
    #[must_use]
    pub fn with_bound(bound: usize) -> Self {
        Self(Arc::new(Inner {
            built: Mutex::new(HashMap::new()),
            reads: Mutex::new(Reads::new(bound)),
            loose: Mutex::new(HashMap::new()),
            builds: AtomicU64::new(0),
            forgets: AtomicU64::new(0),
            behind: Mutex::new(HashMap::new()),
            pending: AtomicUsize::new(0),
            idle: tokio::sync::Notify::new(),
            fresh: Mutex::new(None),
            told: Mutex::new(HashMap::new()),
            store: Mutex::new(None),
            recipes: Mutex::new(HashMap::new()),
            tried: Mutex::new(super::catch_up::Tried::default()),
            caught: Mutex::new(super::catch_up::Caught::default()),
            draw_reads: super::page_draw::DrawReads::default(),
        }))
    }

    /// The mirror's reads of a draw under way (#3060, #3064,
    /// [`super::page_draw::DrawReads`]).
    pub(crate) fn draw_reads(&self) -> &super::page_draw::DrawReads {
        &self.0.draw_reads
    }

    /// What a watch's catch-up tried and the mirror still does not hold as
    /// its row showed (#2746, `catch_up`).
    pub(crate) fn tried(&self) -> std::sync::MutexGuard<'_, super::catch_up::Tried> {
        self.0
            .tried
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// What a watch's catch-up brought into the mirror (#2770, `catch_up`):
    /// `page_held` does not count it as the items changing since a read.
    pub(crate) fn caught(&self) -> std::sync::MutexGuard<'_, super::catch_up::Caught> {
        self.0
            .caught
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Tell `listener` of every read behind whose answer moved: the shell's
    /// `view:fresh`, where the app wires it.
    pub fn on_fresh(&self, listener: impl Fn(ViewFresh) + Send + Sync + 'static) {
        *self.0.fresh.lock().expect("the listener") = Some(Arc::new(listener));
    }

    /// Hold pages' reads between sessions in `pool`'s `sync.held_read`
    /// (ADR-0042): what the app does at bring-up.
    pub fn hold_in(&self, pool: PgPool) {
        *self.0.store.lock().expect("the store") = Some(pool);
    }

    fn store(&self) -> Option<PgPool> {
        self.0.store.lock().expect("the store").clone()
    }

    /// The view of `entity` at `section` read from `source`, build
    /// `generation`, with its standing: handed the payload the mirror holds
    /// live for the item where it holds one (#2808,
    /// `Source::view_with_standing_and_payload`), so a source that dropped
    /// the item draws it from there; asked without it otherwise, and where
    /// this holds no store.
    async fn read_view(
        &self,
        source: &dyn Source,
        generation: u64,
        entity: &str,
        section: Option<&str>,
    ) -> Result<WithStanding<Option<SourceView>>, SourceError> {
        let payload = match (self.store(), self.recipe_of(generation)) {
            (Some(pool), Some((source_id, _))) => {
                live_payload(&pool, &source_id, entity, None).await
            }
            _ => None,
        };
        match payload {
            Some(payload) => {
                source
                    .view_with_standing_and_payload(entity, section, &payload)
                    .await
            }
            None => source.view_with_standing(entity, section).await,
        }
    }

    /// The source id and recipe build `generation` was made from.
    fn recipe_of(&self, generation: u64) -> Option<(String, serde_json::Value)> {
        self.0
            .recipes
            .lock()
            .expect("the recipes")
            .get(&generation)
            .cloned()
    }

    /// Once every read behind under way has ended: for a test that counts
    /// them, and asks again after.
    pub async fn settled(&self) {
        loop {
            let idle = self.0.idle.notified();
            if self.0.pending.load(Ordering::SeqCst) == 0 {
                return;
            }
            idle.await;
        }
    }

    /// The built source that owns `entity_id`, built the way a scheduled run
    /// builds it the first time it is asked for, and lent again after.
    ///
    /// The **source is the entity's namespace** (interfaces §4.1). The
    /// keychain is asked only where the configuration says a credential is
    /// needed at all, which is `build_source`'s rule: a source that
    /// authenticates nothing -- the mock, `--demo` against an empty keychain
    /// -- must not be turned into a keychain prompt by a detail opening.
    ///
    /// # Errors
    ///
    /// [`SourcesError::Invalid`] for an id that is not one,
    /// [`SourcesError::NotFound`] for a namespace no source is configured
    /// under, the keychain's and the build's failures.
    pub(crate) async fn source(
        &self,
        pool: &PgPool,
        secrets: &Arc<dyn SecretStore>,
        registry: &Arc<dyn AdapterRegistry>,
        entity_id: &str,
    ) -> Result<Lent, SourcesError> {
        let parsed = knobas_core::entity::EntityRef::parse(entity_id)
            .map_err(|error| SourcesError::Invalid(error.to_string()))?;
        self.source_of(pool, secrets, registry, parsed.namespace)
            .await
    }

    /// Source `id`'s built instance, as [`source`](Self::source) lends an
    /// entity's: what a read that names a source and no entity asks, the
    /// view of an address on an adapter page (#2726).
    ///
    /// # Errors
    ///
    /// [`SourcesError::NotFound`] for an id no source is configured under,
    /// the keychain's and the build's failures.
    pub(crate) async fn source_of(
        &self,
        pool: &PgPool,
        secrets: &Arc<dyn SecretStore>,
        registry: &Arc<dyn AdapterRegistry>,
        id: String,
    ) -> Result<Lent, SourcesError> {
        // Read before the row: a *Remove* that lands between the row read and
        // the slot below would otherwise let this read put an instance built
        // from the removed source (its row, and its credential or none) into
        // a fresh slot, where a source added again under the id with the same
        // row would be lent it.
        let forgets = self.0.forgets.load(Ordering::SeqCst);
        let Some(cfg) = knobas_sync::config::get(pool, &id).await? else {
            self.forget(&id);
            return Err(SourcesError::NotFound(id));
        };
        let recipe = Recipe {
            adapter_kind: cfg.adapter_kind,
            display_name: cfg.display_name,
            base_url: cfg.base_url,
            method: cfg.auth_kind.method(),
            config: cfg.config,
        };
        let slot = {
            let mut built = self.0.built.lock().expect("the built sources");
            Arc::clone(built.entry(id.clone()).or_default())
        };
        let mut slot = slot.lock().await;
        if let Some(built) = slot.as_ref()
            && built.recipe == recipe
        {
            return Ok(Lent {
                source: Arc::clone(&built.source),
                generation: built.generation,
            });
        }
        if let Some(stale) = slot.take() {
            self.drop_reads(stale.generation);
        }
        let stored = match recipe.method {
            None => None,
            Some(_) => {
                knobas_secrets::spawn::get(secrets, &knobas_secrets::KeychainAccount::source(&id))
                    .await?
            }
        };
        let source: Arc<dyn Source> = knobas_sync::scheduler::build_off_runtime(
            registry,
            instance_from(
                &id,
                &recipe.adapter_kind,
                &recipe.display_name,
                &recipe.base_url,
                recipe.method,
                Credential::keeping(&SecretInput::default(), stored),
                recipe.config.clone(),
            ),
        )
        .await?
        .into();
        let generation = self.0.builds.fetch_add(1, Ordering::Relaxed);
        if self.0.forgets.load(Ordering::SeqCst) != forgets {
            return Ok(Lent { source, generation });
        }
        self.0.recipes.lock().expect("the recipes").insert(
            generation,
            (
                id.clone(),
                super::held::recipe(
                    &recipe.adapter_kind,
                    &recipe.base_url,
                    recipe.method,
                    &recipe.config,
                ),
            ),
        );
        *slot = Some(Built {
            recipe,
            generation,
            source: Arc::clone(&source),
        });
        Ok(Lent { source, generation })
    }

    /// Drop source `id`'s built instance and the views read through it: its
    /// credential changed or it was removed, so the next read builds it
    /// again and asks the keychain again.
    pub fn forget(&self, id: &str) {
        self.0.forgets.fetch_add(1, Ordering::SeqCst);
        self.tried().forget_source(id);
        self.caught().forget_source(id);
        self.draw_reads().forget_source(id);
        let slot = self.0.built.lock().expect("the built sources").remove(id);
        // A slot a build holds right now is let go: whatever it builds is
        // lent to that read alone, and the next read starts a slot anew.
        if let Some(built) = slot.and_then(|slot| slot.try_lock().ok().and_then(|mut s| s.take())) {
            self.drop_reads(built.generation);
        }
    }

    /// The view of `entity` at `section`: from the cache where the answer
    /// kept there stands fixed or moving -- a moving one read again behind
    /// the answer -- and read live otherwise.
    ///
    /// **The standing is kept beside the answer** (#2674, ADR-0065): taken
    /// from the answer where the source says it with it, as an external
    /// adapter does, else from `Source::view_standing`, as a built-in says
    /// it ([`view_verdict`]). So the cache is looked in before the source is
    /// asked anything, and no call runs before the read.
    ///
    /// # Errors
    ///
    /// The adapter's; a failed read is never kept.
    pub(crate) async fn view(
        &self,
        lent: &Lent,
        entity: &str,
        section: Option<&str>,
    ) -> Result<Option<SourceView>, SourceError> {
        let key = Key::of_view(lent.generation, entity, section);
        match self.reads().get(&key) {
            Some(Answer::View(kept, Standing::Fixed)) => return Ok(kept),
            Some(Answer::View(kept, Standing::Moving)) => {
                if !self.echo(&key) {
                    self.read_behind(&lent.source, vec![key]);
                }
                return Ok(kept);
            }
            // A live answer a page's read kept (ADR-0042) is not this read's.
            _ => {}
        }
        let fresh = self
            .read_view(lent.source.as_ref(), lent.generation, entity, section)
            .await?;
        let (view, standing) = view_verdict(fresh, lent.source.as_ref(), entity, section);
        if standing != Standing::Live {
            self.reads().put(key, Answer::View(view.clone(), standing));
        }
        Ok(view)
    }

    /// The view of `entity` at `section` a page draws (ADR-0042): from what
    /// knobas last read when it holds one -- this cache first, then the reads
    /// held between sessions -- with when it was read, and read again behind
    /// the answer; a fixed one is never read behind nor said to be from
    /// earlier. A view never read is drawn from the mirror's record where the
    /// adapter draws anything from it (`Source::mirror_view`), as of the sync
    /// that wrote it, and read behind. Only a view knobas holds nothing of is
    /// read now, and waited for; its answer is kept, and held. A held read
    /// of a section that reads a branch's head gives way to the view at the
    /// head the mirror holds when it is older than the sync that saw that
    /// head (#2695).
    ///
    /// # Errors
    ///
    /// The adapter's, on a read made now; a failed read is never kept.
    pub(crate) async fn shown(
        &self,
        lent: &Lent,
        entity: &str,
        section: Option<&str>,
    ) -> Result<Shown, SourceError> {
        // A fixed view cannot move: kept and held like any other, never read
        // behind, and never said to be from earlier. Its standing is kept
        // beside it (#2674), so the cache is looked in first.
        let key = Key::of_view(lent.generation, entity, section);
        let store = self.store();
        let kept = self.reads().get_at(&key);
        if let Some((Answer::View(kept, standing), at)) = kept {
            if standing == Standing::Fixed {
                return Ok((kept, None, None));
            }
            // A tree past the stored cap says so on every answer of its top.
            let unkept = match store.as_ref() {
                Some(pool) => {
                    match super::stored_tree::stored(pool, lent.source.as_ref(), entity, section)
                        .await
                    {
                        Some(super::stored_tree::Stored::TooLarge(entries)) => Some(entries),
                        _ => None,
                    }
                }
                None => None,
            };
            if !self.echo(&key) && !self.on_press_pace(lent).await {
                self.read_behind(&lent.source, vec![key]);
            }
            return Ok((kept, Some(at), unkept));
        }
        // Nothing kept: what the source says before the read stands until it
        // answers -- a built-in's own standing; live for an external adapter,
        // which says it with its answer.
        let before = lent.source.view_standing(entity, section);
        let fixed = before == Standing::Fixed;
        // A tree section the sync stored the branch's tree for (the
        // stored-trees pass, 2026-11-14): at a commit its id names, fixed and
        // drawn as such; at the branch's head, as of the sync that last saw
        // it and read behind, unless a read held since is newer.
        let stored = match store.as_ref() {
            Some(pool) => {
                super::stored_tree::stored(pool, lent.source.as_ref(), entity, section).await
            }
            None => None,
        };
        let unkept = match &stored {
            Some(super::stored_tree::Stored::TooLarge(entries)) => Some(*entries),
            _ => None,
        };
        let drawn = match stored {
            Some(super::stored_tree::Stored::Drawn(view, at)) => Some((view, at)),
            _ => None,
        };
        if fixed && let Some((view, _)) = drawn.as_ref() {
            self.reads()
                .put(key, Answer::View(Some(view.clone()), Standing::Fixed));
            return Ok((Some(view.clone()), None, None));
        }
        let recipe = self.recipe_of(lent.generation);
        let held = match (store.as_ref(), recipe.as_ref()) {
            (Some(pool), Some((id, recipe))) => {
                super::held::get(pool, id, entity, &super::held::view_ask(section), recipe).await
            }
            _ => None,
        };
        if let Some((view, at)) = drawn
            && held.as_ref().is_none_or(|(held_at, _)| *held_at < at)
        {
            self.reads()
                .put_at(key.clone(), Answer::View(Some(view.clone()), before), at);
            if !self.on_press_pace(lent).await {
                self.read_behind(&lent.source, vec![key]);
            }
            return Ok((Some(view), Some(at), None));
        }
        // A held read of a section that reads a branch's head, older than the
        // sync that saw the head the mirror holds now, gives way to the view
        // at that head (#2695, ADR-0042 as amended 2026-11-29): it may stand
        // at a commit a push since left behind.
        let tip = match (store.as_ref(), &held) {
            (Some(pool), Some(_)) if !fixed => {
                super::stored_tree::mirror_tip(pool, lent.source.as_ref(), entity, section).await
            }
            _ => None,
        };
        if let Some((held_at, _)) = &held
            && let Some(tip) = &tip
            && *held_at < tip.synced_at
            && let Some((view, synced_at)) =
                super::stored_tree::at_mirror_tip(lent.source.as_ref(), entity, section, tip).await
        {
            self.reads().put_at(
                key.clone(),
                Answer::View(Some(view.clone()), before),
                synced_at,
            );
            if !self.on_press_pace(lent).await {
                self.read_behind(&lent.source, vec![key]);
            }
            return Ok((Some(view), Some(synced_at), unkept));
        }
        // Held with the standing its source said, it follows that standing as
        // a built-in's follows its own (#2674).
        if let Some((at, answer)) = held
            && let Some((view, said)) = held_view(answer)
        {
            let standing = said.unwrap_or(before);
            self.reads()
                .put_at(key.clone(), Answer::View(view.clone(), standing), at);
            if standing == Standing::Fixed {
                return Ok((view, None, unkept));
            }
            if !self.on_press_pace(lent).await {
                self.read_behind(&lent.source, vec![key]);
            }
            return Ok((view, Some(at), unkept));
        }
        // Never read: what the mirror's own record draws, where the adapter
        // draws anything from it, as of the sync that wrote it; never held.
        if !fixed
            && let Some(pool) = store.as_ref()
            && let Ok(Some((payload, synced_at))) =
                sqlx::query_as::<_, (serde_json::Value, DateTime<Utc>)>(
                    "select payload, synced_at from sync.item where entity_id = $1",
                )
                .bind(entity)
                .fetch_optional(pool)
                .await
            && let Some(view) = lent.source.mirror_view(entity, section, &payload)
        {
            self.reads().put_at(
                key.clone(),
                Answer::View(Some(view.clone()), before),
                synced_at,
            );
            if !self.on_press_pace(lent).await {
                self.read_behind(&lent.source, vec![key]);
            }
            return Ok((Some(view), Some(synced_at), unkept));
        }
        // Never read, and the record alone draws nothing: what the records
        // under it draw, a repository's branches (the inner-pages pass,
        // 2026-11-12), as of the newest sync among them; never held.
        if !fixed
            && let Some(pool) = store.as_ref()
            && let Some(kind) = lent.source.mirror_listing_kind(entity, section)
            && let Some((payload, under, synced_at)) = records_under(pool, entity, kind).await
            && let Some(view) = lent
                .source
                .mirror_listing(entity, section, &payload, &under)
        {
            self.reads().put_at(
                key.clone(),
                Answer::View(Some(view.clone()), before),
                synced_at,
            );
            if !self.on_press_pace(lent).await {
                self.read_behind(&lent.source, vec![key]);
            }
            return Ok((Some(view), Some(synced_at), unkept));
        }
        // Never read, and it reads a branch's head: read at the commit the
        // mirror holds there (the forge-rounds pass, 2026-11-15), one round
        // of the forge where learning the tip took two more, as of the sync
        // that saw it; read behind, and never held.
        let tip = match (tip, store.as_ref()) {
            (Some(tip), _) => Some(tip),
            (None, Some(pool)) if !fixed => {
                super::stored_tree::mirror_tip(pool, lent.source.as_ref(), entity, section).await
            }
            (None, _) => None,
        };
        if let Some(tip) = &tip
            && let Some((view, synced_at)) =
                super::stored_tree::at_mirror_tip(lent.source.as_ref(), entity, section, tip).await
        {
            self.reads().put_at(
                key.clone(),
                Answer::View(Some(view.clone()), before),
                synced_at,
            );
            if !self.on_press_pace(lent).await {
                self.read_behind(&lent.source, vec![key]);
            }
            return Ok((Some(view), Some(synced_at), unkept));
        }
        let fresh = self
            .read_view(lent.source.as_ref(), lent.generation, entity, section)
            .await?;
        let read_at = Utc::now();
        let said = fresh.standing;
        let (view, standing) = view_verdict(fresh, lent.source.as_ref(), entity, section);
        self.reads()
            .put(key.clone(), Answer::View(view.clone(), standing));
        self.hold_behind(key, view.clone(), said, read_at);
        Ok((view, None, unkept))
    }

    /// [`Self::hold`] behind the answer (the ux18 pass, 2026-11-17): a page
    /// opened on a read the forge answers waited for its answer to be
    /// serialized and written to the store too, a file's whole text among
    /// it. The session's next ask is answered from [`Self::reads`] meanwhile,
    /// and a hold never replaces a newer one (`knobas_sync::held_read::put`).
    /// Counted with the reads behind, so [`Self::settled`] waits for it.
    fn hold_behind(
        &self,
        key: Key,
        view: Option<SourceView>,
        said: Option<Standing>,
        read_at: DateTime<Utc>,
    ) {
        if self.store().is_none() {
            return;
        }
        self.0.pending.fetch_add(1, Ordering::SeqCst);
        let this = self.clone();
        tokio::spawn(async move {
            this.hold(&key, &view, said, read_at).await;
            if this.0.pending.fetch_sub(1, Ordering::SeqCst) == 1 {
                this.0.idle.notify_waiters();
            }
        });
    }

    /// Hold `view`, read at `read_at` under `key`, for the next session,
    /// where the app holds reads at all; with the standing its source `said`
    /// with it, where it said one (#2674), which [`held_view`] reads back.
    async fn hold(
        &self,
        key: &Key,
        view: &Option<SourceView>,
        said: Option<Standing>,
        read_at: DateTime<Utc>,
    ) {
        let Ask::View(section) = &key.ask else {
            return;
        };
        let (Some(pool), Some((id, recipe))) = (self.store(), self.recipe_of(key.generation))
        else {
            return;
        };
        let answer = match said {
            Some(standing) => serde_json::to_value(WithStanding::at(view, standing)),
            None => serde_json::to_value(view),
        };
        let Ok(answer) = answer else {
            return;
        };
        super::held::put(
            &pool,
            &id,
            &key.entity,
            &super::held::view_ask(section.as_deref()),
            &recipe,
            read_at,
            &answer,
        )
        .await;
    }

    /// What knobas last read of `ask` about `entity` through the source
    /// `lent` names, held between sessions (ADR-0042), and when it was read;
    /// `None` where nothing is held, it was read through another recipe, or
    /// the app holds reads nowhere. A compare's list of files by two branch
    /// names (the forge-waits pass of PR #2479, 2026-11-13), which the page
    /// draws at once and checks behind.
    pub(crate) async fn held_answer(
        &self,
        lent: &Lent,
        entity: &str,
        ask: &str,
    ) -> Option<(DateTime<Utc>, serde_json::Value)> {
        let (pool, (id, recipe)) = (self.store()?, self.recipe_of(lent.generation)?);
        super::held::get(&pool, &id, entity, ask, &recipe).await
    }

    /// Hold `answer` to `ask` about `entity`, read at `read_at` through the
    /// source `lent` names, for the next visit and session
    /// ([`Self::held_answer`]). Best effort, as every hold.
    pub(crate) async fn hold_answer(
        &self,
        lent: &Lent,
        entity: &str,
        ask: &str,
        read_at: DateTime<Utc>,
        answer: &serde_json::Value,
    ) {
        let (Some(pool), Some((id, recipe))) = (self.store(), self.recipe_of(lent.generation))
        else {
            return;
        };
        super::held::put(&pool, &id, entity, ask, &recipe, read_at, answer).await;
    }

    /// Hold `view`, read at `read_at` for `address` through the source
    /// `lent` names (#2730), under each address it answers
    /// ([`knobas_sync::held_read::held_addresses`]), and keep that page's
    /// held answers within [`super::held::PAGE_HELD_COUNT`] and
    /// [`super::held::PAGE_HELD_BYTES`], the oldest going first: **behind
    /// the read** (#3056), which answers first. Serialized, written and
    /// pruned on a task of its own; a hold never replaces a newer one
    /// (`knobas_sync::held_read::put`), so two reads of one address leave the
    /// newer held whichever lands last. Best effort, as every hold. Counted
    /// with the reads behind, so [`Self::settled`] waits for it.
    pub(crate) fn hold_page_behind(
        &self,
        lent: &Lent,
        address: &knobas_source::page::PageAddress,
        read_at: DateTime<Utc>,
        view: SourceView,
    ) {
        let (Some(pool), Some((id, recipe))) = (self.store(), self.recipe_of(lent.generation))
        else {
            return;
        };
        self.0.pending.fetch_add(1, Ordering::SeqCst);
        let this = self.clone();
        let address = address.clone();
        tokio::spawn(async move {
            if let Ok(answer) = serde_json::to_value(&view) {
                for held in knobas_sync::held_read::held_addresses(&address, &view) {
                    let ask = super::held::page_ask(&held);
                    super::held::put(&pool, &id, &address.page, &ask, &recipe, read_at, &answer)
                        .await;
                    super::held::bound_entity(
                        &pool,
                        &id,
                        &address.page,
                        super::held::PAGE_ASK,
                        super::held::PAGE_HELD_COUNT,
                        super::held::PAGE_HELD_BYTES,
                    )
                    .await;
                }
            }
            if this.0.pending.fetch_sub(1, Ordering::SeqCst) == 1 {
                this.0.idle.notify_waiters();
            }
        });
    }

    /// Hold a call-tree branch's rows (`page_branch`) in `sync.held_read`
    /// behind the read, bounded per page per source by [`super::held::BRANCH_HELD_COUNT`]
    /// and [`super::held::BRANCH_HELD_BYTES`].
    pub(crate) fn hold_branch_behind(
        &self,
        lent: &Lent,
        address: &knobas_source::page::PageAddress,
        key: &str,
        read_at: DateTime<Utc>,
        rows: Vec<knobas_source::call_tree::CallRow>,
    ) {
        let (Some(pool), Some((id, recipe))) = (self.store(), self.recipe_of(lent.generation))
        else {
            return;
        };
        self.0.pending.fetch_add(1, Ordering::SeqCst);
        let this = self.clone();
        let page = address.page.clone();
        let ask = super::held::branch_ask(address, key);
        tokio::spawn(async move {
            if let Ok(answer) = serde_json::to_value(&rows) {
                super::held::put(&pool, &id, &page, &ask, &recipe, read_at, &answer).await;
                super::held::bound_entity(
                    &pool,
                    &id,
                    &page,
                    super::held::BRANCH_ASK,
                    super::held::BRANCH_HELD_COUNT,
                    super::held::BRANCH_HELD_BYTES,
                )
                .await;
            }
            if this.0.pending.fetch_sub(1, Ordering::SeqCst) == 1 {
                this.0.idle.notify_waiters();
            }
        });
    }

    /// A source read other than a view, named `ask` (`run:log`, an
    /// attachment's id), that cannot change once `fixed` says so -- a finished
    /// run's log -- answered from what knobas kept or held when it has it, with
    /// no request, and read with `read` otherwise, then kept and held
    /// (ADR-0042). Not fixed, it is read every time and kept nowhere.
    ///
    /// # Errors
    ///
    /// `read`'s; a failed read is never kept.
    pub(crate) async fn fixed_read<T, F>(
        &self,
        lent: &Lent,
        entity: &str,
        ask: &str,
        fixed: bool,
        read: F,
    ) -> Result<T, SourceError>
    where
        T: serde::Serialize + serde::de::DeserializeOwned,
        F: std::future::Future<Output = Result<T, SourceError>>,
    {
        if !fixed {
            return read.await;
        }
        let key = Key {
            generation: lent.generation,
            entity: entity.to_owned(),
            ask: Ask::Read(ask.to_owned()),
        };
        if let Some(Answer::Json(kept)) = self.reads().get(&key)
            && let Ok(answer) = serde_json::from_value::<T>((*kept).clone())
        {
            return Ok(answer);
        }
        let recipe = self.recipe_of(lent.generation);
        if let (Some(pool), Some((id, recipe))) = (self.store(), recipe.as_ref())
            && let Some((at, json)) = super::held::get(&pool, id, entity, ask, recipe).await
            && let Ok(answer) = serde_json::from_value::<T>(json.clone())
        {
            self.reads().put_at(key, Answer::Json(Arc::new(json)), at);
            return Ok(answer);
        }
        let answer = read.await?;
        if let Ok(json) = serde_json::to_value(&answer) {
            self.reads()
                .put(key.clone(), Answer::Json(Arc::new(json.clone())));
            self.hold_json(&key, ask, &json, Utc::now()).await;
        }
        Ok(answer)
    }

    /// A source read other than a view, named `ask`, that moves (a run's
    /// chain, a pipeline's settings): answered from what knobas kept or held
    /// when it has it, with when it was read, and read again behind with
    /// `read`, as a moving view is (ADR-0042). The shell is told on
    /// `view:fresh`, with `ask` as the section, as for a view. Held nothing of,
    /// it is read now and waited for.
    ///
    /// # Errors
    ///
    /// `read`'s, on a read made now; a failed read is never kept.
    pub(crate) async fn moving_read<T>(
        &self,
        lent: &Lent,
        entity: &str,
        ask: &str,
        read: ReadAgain,
    ) -> Result<(T, Option<DateTime<Utc>>), SourceError>
    where
        T: serde::de::DeserializeOwned,
    {
        let key = Key {
            generation: lent.generation,
            entity: entity.to_owned(),
            ask: Ask::Read(ask.to_owned()),
        };
        let kept = self.reads().get_at(&key);
        if let Some((Answer::Json(kept), at)) = kept
            && let Ok(answer) = serde_json::from_value::<T>((*kept).clone())
        {
            if !self.echo(&key) && !self.on_press_pace(lent).await {
                self.read_again_behind(key, read);
            }
            return Ok((answer, Some(at)));
        }
        let recipe = self.recipe_of(lent.generation);
        if let (Some(pool), Some((id, recipe))) = (self.store(), recipe.as_ref())
            && let Some((at, json)) = super::held::get(&pool, id, entity, ask, recipe).await
            && let Ok(answer) = serde_json::from_value::<T>(json.clone())
        {
            self.reads()
                .put_at(key.clone(), Answer::Json(Arc::new(json)), at);
            if !self.on_press_pace(lent).await {
                self.read_again_behind(key, read);
            }
            return Ok((answer, Some(at)));
        }
        let json = read().await?;
        let answer = serde_json::from_value::<T>(json.clone())
            .map_err(|error| SourceError::protocol(format!("{ask}: {error}")))?;
        self.reads()
            .put(key.clone(), Answer::Json(Arc::new(json.clone())));
        self.hold_json(&key, ask, &json, Utc::now()).await;
        Ok((answer, None))
    }

    /// [`Self::moving_read`]'s read behind: one per key at a time, as a
    /// view's; a moved answer, or one older than [`HELD_AFTER`] confirmed or
    /// failed, is told.
    fn read_again_behind(&self, key: Key, read: ReadAgain) {
        {
            let mut behind = self.0.behind.lock().expect("the reads behind");
            if let Some(again) = behind.get_mut(&key) {
                *again = true;
                return;
            }
            behind.insert(key.clone(), false);
        }
        self.0.pending.fetch_add(1, Ordering::SeqCst);
        let this = self.clone();
        let lately = written_lately(&key.entity);
        let work = async move {
            while let Ask::Read(ask) = &key.ask {
                let held = this
                    .reads()
                    .at_of(&key)
                    .is_some_and(|at| Utc::now() - at > HELD_AFTER);
                let told = |failed| ViewFresh {
                    entity_id: key.entity.clone(),
                    section: Some(ask.clone()),
                    failed,
                };
                match read().await {
                    Ok(json) => {
                        let moved = this
                            .reads()
                            .replace(&key, Answer::Json(Arc::new(json.clone())));
                        this.hold_json(&key, ask, &json, Utc::now()).await;
                        if moved || held {
                            this.told(&key);
                            this.tell(told(None));
                        }
                    }
                    Err(error) => {
                        tracing::debug!(entity = %key.entity, %error, "a read behind failed; the kept answer stands");
                        if held {
                            this.tell(told(Some(error.to_string())));
                        }
                    }
                }
                let again = {
                    let mut behind = this.0.behind.lock().expect("the reads behind");
                    match behind.get_mut(&key) {
                        Some(again) if *again => {
                            *again = false;
                            true
                        }
                        _ => {
                            behind.remove(&key);
                            false
                        }
                    }
                };
                if !again {
                    break;
                }
            }
            if this.0.pending.fetch_sub(1, Ordering::SeqCst) == 1 {
                this.0.idle.notify_waiters();
            }
        };
        #[cfg(feature = "test-util")]
        let work = knobas_http::counted::inherit(work);
        // Nobody waits on it: behind a person's reads of the source ([`behind_lane`]).
        if lately {
            tokio::spawn(work);
        } else {
            tokio::spawn(behind_lane(work));
        }
    }

    /// Hold a read's JSON `answer` to `ask`, read at `read_at` under `key`.
    async fn hold_json(
        &self,
        key: &Key,
        ask: &str,
        answer: &serde_json::Value,
        read_at: DateTime<Utc>,
    ) {
        let (Some(pool), Some((id, recipe))) = (self.store(), self.recipe_of(key.generation))
        else {
            return;
        };
        super::held::put(&pool, &id, &key.entity, ask, &recipe, read_at, answer).await;
    }

    /// The bytes of the file at `path` in `entity`'s tree, at `commit`, as
    /// `Source::file_bytes` answers them under `cap`: from the cache where a
    /// read stood fixed and the cache holds it, read live otherwise (#2256).
    /// `None` is an adapter that reads no bytes.
    ///
    /// # Errors
    ///
    /// The adapter's; a failed read is never kept.
    pub(crate) async fn bytes(
        &self,
        lent: &Lent,
        entity: &str,
        path: &str,
        commit: Option<&str>,
        cap: u64,
    ) -> Result<Option<Arc<FileBytes>>, SourceError> {
        Ok(self
            .bytes_with_standing(lent, entity, path, commit, cap)
            .await?
            .0)
    }

    /// [`Self::bytes`], and what the read stands at.
    ///
    /// **Only a fixed read is kept, and its standing comes with it** (#2672,
    /// ADR-0065): taken from the answer where the source says it with it, as
    /// an external adapter does, else from `Source::bytes_standing`, as a
    /// built-in says it. So the cache is looked in before the source is
    /// asked anything, and whatever it holds stands fixed. A read at a
    /// moving name is read every time.
    ///
    /// # Errors
    ///
    /// The adapter's; a failed read is never kept.
    pub(crate) async fn bytes_with_standing(
        &self,
        lent: &Lent,
        entity: &str,
        path: &str,
        commit: Option<&str>,
        cap: u64,
    ) -> Result<(Option<Arc<FileBytes>>, Standing), SourceError> {
        let key = Key {
            generation: lent.generation,
            entity: entity.to_owned(),
            ask: Ask::Bytes {
                path: path.to_owned(),
                commit: commit.map(str::to_owned),
                cap,
            },
        };
        if let Some(Answer::Bytes(kept)) = self.reads().get(&key) {
            return Ok((kept, Standing::Fixed));
        }
        let fresh = lent
            .source
            .file_bytes_with_standing(entity, path, commit, cap)
            .await?;
        let standing = bytes_verdict(fresh.standing, lent.source.as_ref(), entity, path, commit);
        let answer = fresh.answer.map(Arc::new);
        if standing == Standing::Fixed {
            self.reads().put(key, Answer::Bytes(answer.clone()));
        }
        Ok((answer, standing))
    }

    /// A pipeline's kept run over the file at `path`: kept only where the
    /// bytes it ran over stood fixed (#2264, [`Self::keep_run`]). `pipeline`
    /// names the steps and their limits.
    pub(crate) fn kept_run(
        &self,
        lent: &Lent,
        entity: &str,
        path: &str,
        commit: Option<&str>,
        pipeline: &str,
    ) -> Option<Arc<crate::file_pipeline::PipeRun>> {
        let key = Self::piped_key(lent, entity, path, commit, pipeline);
        match self.reads().get(&key) {
            Some(Answer::Piped(kept)) => Some(kept),
            _ => None,
        }
    }

    /// Keep `run` as [`Self::kept_run`] finds it, where the bytes it ran
    /// over stood fixed (`standing`, as [`Self::bytes_with_standing`]
    /// answered it); over moving bytes, nothing.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn keep_run(
        &self,
        lent: &Lent,
        entity: &str,
        path: &str,
        commit: Option<&str>,
        pipeline: &str,
        standing: Standing,
        run: Arc<crate::file_pipeline::PipeRun>,
    ) {
        if standing == Standing::Fixed {
            let key = Self::piped_key(lent, entity, path, commit, pipeline);
            self.reads().put(key, Answer::Piped(run));
        }
    }

    fn piped_key(
        lent: &Lent,
        entity: &str,
        path: &str,
        commit: Option<&str>,
        pipeline: &str,
    ) -> Key {
        Key {
            generation: lent.generation,
            entity: entity.to_owned(),
            ask: Ask::Piped {
                path: path.to_owned(),
                commit: commit.map(str::to_owned),
                pipeline: pipeline.to_owned(),
            },
        }
    }

    /// The bytes of the unchanging loose file keyed `key` (#2844, ADR-0032):
    /// what was kept of it through this build of the source, the second kind
    /// of kept read by key beside a file's at a commit, else what `ask`
    /// answers. **Asked once** (#2891): a default's chain and the plain read
    /// ask in the same moment when the file is first opened, and the second
    /// waits for the first one's answer, an error too.
    ///
    /// # Errors
    ///
    /// What `ask` answered.
    pub(crate) async fn loose_once(
        &self,
        lent: &Lent,
        key: &str,
        ask: impl AsyncFnOnce() -> Result<Option<LooseBytes>, SourceError>,
    ) -> Result<Option<LooseBytes>, SourceError> {
        self.loose_once_at(&Self::loose_key(lent, key, None), ask)
            .await
    }

    /// [`Self::loose_once`] at its key in the read cache.
    async fn loose_once_at(
        &self,
        at: &Key,
        ask: impl AsyncFnOnce() -> Result<Option<LooseBytes>, SourceError>,
    ) -> Result<Option<LooseBytes>, SourceError> {
        loop {
            match self.loose_turn(at) {
                LooseTurn::Kept(kept) => return Ok(Some(kept.as_ref().clone())),
                LooseTurn::Wait(mut asked) => {
                    let landed = match asked.wait_for(Option::is_some).await {
                        Ok(landed) => landed.clone(),
                        // Whoever asked went away with no answer: ask anew.
                        Err(_) => None,
                    };
                    match landed {
                        Some(LooseLanding::Said(answer)) => return again(&answer),
                        Some(LooseLanding::Kept) | None => {}
                    }
                }
                LooseTurn::Ask(asking) => {
                    let answer = ask().await;
                    let landing = match &answer {
                        Ok(Some(read @ (LooseBytes::Read(_) | LooseBytes::Kept { .. }))) => {
                            self.keep_loose(at, read);
                            LooseLanding::Kept
                        }
                        said => LooseLanding::Said(Arc::new(again(said))),
                    };
                    asking.tell.send_replace(Some(landing));
                    return answer;
                }
            }
        }
    }

    /// Whose turn the read at `key` is. What is kept is looked up while the
    /// reads under way are held still: one that lands keeps its bytes before
    /// it leaves them, so no asker finds neither.
    fn loose_turn(&self, key: &Key) -> LooseTurn {
        let mut asking = self
            .0
            .loose
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(asked) = asking.get(key) {
            return LooseTurn::Wait(asked.clone());
        }
        if let Some(Answer::Loose(kept)) = self.reads().get(key) {
            return LooseTurn::Kept(kept);
        }
        let (tell, asked) = tokio::sync::watch::channel(None);
        asking.insert(key.clone(), asked);
        LooseTurn::Ask(LooseAsking {
            live: self.clone(),
            key: key.clone(),
            tell,
        })
    }

    /// Keep `read`, the bytes of a loose file its view marks as never
    /// changing, for the session, at its key (#2844): only bytes, read now or
    /// kept by the source; an answer with none (too large, gone) is asked
    /// again. Held in memory alone, never on disk, and dropped with the built
    /// source, as every kept read is.
    fn keep_loose(&self, key: &Key, read: &LooseBytes) {
        self.reads()
            .put(key.clone(), Answer::Loose(Arc::new(read.clone())));
    }

    /// A pipeline's kept run over the loose file keyed `key` (#2844):
    /// `pipeline` names the steps and their limits, as for a file's.
    pub(crate) fn kept_loose_run(
        &self,
        lent: &Lent,
        key: &str,
        pipeline: &str,
    ) -> Option<Arc<crate::file_pipeline::PipeRun>> {
        match self
            .reads()
            .get(&Self::loose_key(lent, key, Some(pipeline)))
        {
            Some(Answer::Piped(kept)) => Some(kept),
            _ => None,
        }
    }

    /// Keep `run` over an unchanging loose file's bytes as
    /// [`Self::kept_loose_run`] finds it.
    pub(crate) fn keep_loose_run(
        &self,
        lent: &Lent,
        key: &str,
        pipeline: &str,
        run: Arc<crate::file_pipeline::PipeRun>,
    ) {
        self.reads().put(
            Self::loose_key(lent, key, Some(pipeline)),
            Answer::Piped(run),
        );
    }

    /// A loose file's kept bytes, or with `pipeline` a run over them: by the
    /// build, the file's key and the steps.
    fn loose_key(lent: &Lent, key: &str, pipeline: Option<&str>) -> Key {
        Key {
            generation: lent.generation,
            entity: key.to_owned(),
            ask: Ask::Loose {
                pipeline: pipeline.map(str::to_owned),
            },
        }
    }

    /// The asks among `asks` the source's credential cannot make, as
    /// `Source::refused_writes` answers: each ask whose kept answer stands
    /// fixed or moving is answered from the cache, and a moving one asked
    /// again behind; the rest are asked now, together.
    ///
    /// **The standing is kept beside the answer** (#2652, ADR-0065): taken
    /// from the answer where the source says it with it, as an external
    /// adapter does, else from `Source::refusal_standing`, as a built-in
    /// says it. So the cache is looked in before the source is asked
    /// anything, and no call runs before the read.
    ///
    /// **A read that fails is never drawn as allowed** (#2306). Asked now,
    /// each of its asks is refused with [`unasked`]'s reason and nothing is
    /// kept, so the next ask asks again; read behind, the kept answer stands
    /// and nothing is said, as for a view.
    pub(crate) async fn refused(&self, lent: &Lent, asks: &[WriteAsk]) -> Vec<RefusedWrite> {
        let mut answered: Vec<RefusedWrite> = Vec::new();
        let mut kept_keys = Vec::new();
        let mut ask_now: Vec<WriteAsk> = Vec::new();
        // A write this instance does not declare, with its reason (#2663):
        // refused in those words, and nothing asked of the source.
        let descriptor = lent.source.descriptor();
        let store = self.store();
        let recipe = self.recipe_of(lent.generation);
        for ask in asks {
            if !descriptor.write_ops.contains(&ask.op)
                && let Some(reason) = descriptor.undeclared_reasons.get(&ask.op)
            {
                answered.push(RefusedWrite::of(ask, reason.clone()));
                continue;
            }
            let key = Key::of_ask(lent.generation, ask);
            let kept = self.reads().get_at(&key);
            if let Some((Answer::Refused(kept, standing), at)) = kept {
                answered.extend(kept);
                if standing == Standing::Moving && Utc::now() - at >= GRANTS_FRESH {
                    kept_keys.push(key);
                }
                continue;
            }
            let held_ask = super::held::write_ask(&ask.op, ask.field.as_deref());
            if let (Some(pool), Some((id, recipe))) = (store.as_ref(), recipe.as_ref())
                && let Some((at, json)) =
                    super::held::get(pool, id, &ask.entity, &held_ask, recipe).await
                && let Ok(held) = serde_json::from_value::<WithStanding<Option<RefusedWrite>>>(json)
            {
                let standing = held
                    .standing
                    .unwrap_or_else(|| lent.source.refusal_standing(ask));
                self.reads().put_at(
                    key.clone(),
                    Answer::Refused(held.answer.clone(), standing),
                    at,
                );
                answered.extend(held.answer);
                if standing == Standing::Moving && Utc::now() - at >= GRANTS_FRESH {
                    kept_keys.push(key);
                }
                continue;
            }
            ask_now.push(ask.clone());
        }
        if !kept_keys.is_empty() && !self.on_press_pace(lent).await {
            self.read_behind(&lent.source, kept_keys);
        }
        if !ask_now.is_empty() {
            let fresh = match lent.source.refused_writes_with_standing(&ask_now).await {
                Ok(fresh) => fresh,
                Err(error) => {
                    tracing::debug!(%error, "grants asked now failed; refused, kept nowhere");
                    let why = unasked(&error);
                    answered.extend(ask_now.iter().map(|ask| RefusedWrite::of(ask, why.clone())));
                    ask_now.clear();
                    WithStanding::unsaid(Vec::new())
                }
            };
            let mut to_hold = Vec::new();
            let now = Utc::now();
            {
                let mut reads = self.reads();
                for ask in &ask_now {
                    let (refusal, standing) = verdict(&fresh, lent.source.as_ref(), ask);
                    if standing != Standing::Live {
                        let key = Key::of_ask(lent.generation, ask);
                        reads.put(key.clone(), Answer::Refused(refusal.clone(), standing));
                        if let Ok(json) = serde_json::to_value(WithStanding::at(&refusal, standing))
                        {
                            to_hold.push((
                                key,
                                super::held::write_ask(&ask.op, ask.field.as_deref()),
                                json,
                            ));
                        }
                    }
                    answered.extend(refusal);
                }
            }
            for (key, held_ask, json) in to_hold {
                self.hold_json(&key, &held_ask, &json, now).await;
            }
        }
        asks.iter()
            .filter_map(|ask| answered.iter().find(|r| r.refuses(ask)).cloned())
            .collect()
    }

    /// Read `keys` again behind the answer just given from the cache: a
    /// view's own read, or the writes' asks together, as they were asked. An
    /// answer replaces the kept one where the cache still holds it, and a
    /// moved view is told.
    ///
    /// One read per key at a time. A key asked for while its read is under
    /// way is read once more after it, however often it was asked: the read
    /// under way may have been sent before what the later ask comes after (a
    /// write's echo), and must not stand for it.
    fn read_behind(&self, source: &Arc<dyn Source>, keys: Vec<Key>) {
        let keys: Vec<Key> = {
            let mut behind = self.0.behind.lock().expect("the reads behind");
            keys.into_iter()
                .filter(|key| match behind.get_mut(key) {
                    Some(again) => {
                        *again = true;
                        false
                    }
                    None => {
                        behind.insert(key.clone(), false);
                        true
                    }
                })
                .collect()
        };
        if keys.is_empty() {
            return;
        }
        self.0.pending.fetch_add(1, Ordering::SeqCst);
        let this = self.clone();
        let source = Arc::clone(source);
        let lately = keys.iter().any(|key| written_lately(&key.entity));
        let work = async move {
            let mut views = Vec::new();
            let mut asks = Vec::new();
            for key in &keys {
                match &key.ask {
                    Ask::View(section) => views.push((key, section.clone())),
                    Ask::Write { op, field } => asks.push((
                        key,
                        WriteAsk {
                            entity: key.entity.clone(),
                            op: op.clone(),
                            field: field.clone(),
                        },
                    )),
                    // Kept only where fixed, so never read behind; a read
                    // other than a view is read behind by its own closure.
                    Ask::Bytes { .. } | Ask::Piped { .. } | Ask::Loose { .. } | Ask::Read(_) => {}
                }
            }
            for (key, section) in views {
                // An answer older than `HELD_AFTER` was drawn with when it was
                // read: its page is told how this read went, either way.
                let held = this
                    .reads()
                    .at_of(key)
                    .is_some_and(|at| Utc::now() - at > HELD_AFTER);
                match this
                    .read_view(
                        source.as_ref(),
                        key.generation,
                        &key.entity,
                        section.as_deref(),
                    )
                    .await
                {
                    Ok(fresh) => {
                        let read_at = Utc::now();
                        let said = fresh.standing;
                        let (view, standing) =
                            view_verdict(fresh, source.as_ref(), &key.entity, section.as_deref());
                        let moved = this
                            .reads()
                            .replace(key, Answer::View(view.clone(), standing));
                        this.hold(key, &view, said, read_at).await;
                        if moved || held {
                            this.told(key);
                            this.tell(ViewFresh {
                                entity_id: key.entity.clone(),
                                section,
                                failed: None,
                            });
                        }
                    }
                    Err(error) => {
                        tracing::debug!(entity = %key.entity, %error, "a read behind failed; the kept answer stands");
                        if held {
                            this.tell(ViewFresh {
                                entity_id: key.entity.clone(),
                                section,
                                failed: Some(error.to_string()),
                            });
                        }
                    }
                }
            }
            if !asks.is_empty() {
                let of: Vec<WriteAsk> = asks.iter().map(|(_, ask)| ask.clone()).collect();
                match source.refused_writes_with_standing(&of).await {
                    Ok(fresh) => {
                        let mut to_hold = Vec::new();
                        let now = Utc::now();
                        {
                            let mut reads = this.reads();
                            for (key, ask) in &asks {
                                let (refusal, standing) = verdict(&fresh, source.as_ref(), ask);
                                // An answer that now says it is live is kept no
                                // more: the next ask asks.
                                if standing == Standing::Live {
                                    reads.remove(key);
                                } else {
                                    reads.replace(key, Answer::Refused(refusal.clone(), standing));
                                    if let Ok(json) =
                                        serde_json::to_value(WithStanding::at(&refusal, standing))
                                    {
                                        to_hold.push((
                                            (*key).clone(),
                                            super::held::write_ask(&ask.op, ask.field.as_deref()),
                                            json,
                                        ));
                                    }
                                }
                            }
                        }
                        for (key, held_ask, json) in to_hold {
                            this.hold_json(&key, &held_ask, &json, now).await;
                        }
                    }
                    Err(error) => {
                        tracing::debug!(%error, "grants asked behind failed; the kept answer stands");
                    }
                }
            }
            let again: Vec<Key> = {
                let mut behind = this.0.behind.lock().expect("the reads behind");
                keys.into_iter()
                    .filter(|key| behind.remove(key) == Some(true))
                    .collect()
            };
            // Started before this one counts as ended, so `settled` waits
            // for it too.
            if !again.is_empty() {
                this.read_behind(&source, again);
            }
            if this.0.pending.fetch_sub(1, Ordering::SeqCst) == 1 {
                this.0.idle.notify_waiters();
            }
        };
        // A test's request counter counts the read behind as the ask's own.
        #[cfg(feature = "test-util")]
        let work = knobas_http::counted::inherit(work);
        // Nobody waits on it: behind a person's reads of the source ([`behind_lane`]).
        if lately {
            tokio::spawn(work);
        } else {
            tokio::spawn(behind_lane(work));
        }
    }

    /// Whether the source `lent` belongs to uses *Only when I press R*
    /// (`Pace::OnPress` or the unset default `None`), in which case
    /// cached/held/mirror views, moving reads and grants are returned directly
    /// without firing background re-checks. Only an explicit non-`OnPress` pace
    /// opts into background re-checks.
    async fn on_press_pace(&self, lent: &Lent) -> bool {
        let (Some(pool), Some((id, _))) = (self.store(), self.recipe_of(lent.generation)) else {
            return false;
        };
        !matches!(
            super::pace::page_pace(&pool, &id).await,
            Ok(Some(pace)) if pace != knobas_source::page::Pace::OnPress
        )
    }

    /// A source read other than a view, named `ask` (e.g. `ticket:transitions`,
    /// `ticket:fields`), cached in memory and `sync.held_read` for as long as
    /// `stamp` matches the mirror's current payload digest. When `stamp` moves
    /// (after a sync or refresh) or [`Self::forget_entity`] drops the entity
    /// (after a write or explicit `R`), `read` runs live and overwrites the
    /// single stored row.
    ///
    /// # Errors
    ///
    /// `read`'s; a failed read is never kept.
    pub(crate) async fn stamped_read<T, F>(
        &self,
        lent: &Lent,
        entity: &str,
        ask: &str,
        stamp: &str,
        read: F,
    ) -> Result<T, SourceError>
    where
        T: serde::Serialize + serde::de::DeserializeOwned,
        F: std::future::Future<Output = Result<T, SourceError>>,
    {
        #[derive(serde::Serialize, serde::Deserialize)]
        struct Stamped<V> {
            v: String,
            data: V,
        }
        let key = Key {
            generation: lent.generation,
            entity: entity.to_owned(),
            ask: Ask::Read(ask.to_owned()),
        };
        if let Some(Answer::Json(kept)) = self.reads().get(&key)
            && let Ok(entry) = serde_json::from_value::<Stamped<T>>((*kept).clone())
            && entry.v == stamp
        {
            return Ok(entry.data);
        }
        let recipe = self.recipe_of(lent.generation);
        if let (Some(pool), Some((id, recipe))) = (self.store(), recipe.as_ref())
            && let Some((at, json)) = super::held::get(&pool, id, entity, ask, recipe).await
            && let Ok(entry) = serde_json::from_value::<Stamped<T>>(json.clone())
            && entry.v == stamp
        {
            self.reads().put_at(key, Answer::Json(Arc::new(json)), at);
            return Ok(entry.data);
        }
        let answer = read.await?;
        let wrapped = Stamped {
            v: stamp.to_owned(),
            data: &answer,
        };
        if let Ok(json) = serde_json::to_value(&wrapped) {
            self.reads()
                .put(key.clone(), Answer::Json(Arc::new(json.clone())));
            self.hold_json(&key, ask, &json, Utc::now()).await;
        }
        Ok(answer)
    }

    /// Drop mutable cached views and reads for `entity` (and its branch-scoped
    /// keys `{entity}@*`) in memory and in `sync.held_read`, keeping immutable
    /// fixed views, bytes, logs, tests and attachments. Called on an explicit
    /// user refresh (`R`) and when a write lands on `entity`.
    pub async fn forget_entity(&self, entity: &str) {
        fn is_immutable_read(ask: &str) -> bool {
            matches!(ask, "run:log" | "run:tests" | "run:artifacts")
                || ask.starts_with("attachment:")
                || ask.starts_with("artifact:")
        }
        let branch_prefix = format!("{entity}@");
        {
            let mut reads = self.reads();
            let gone: Vec<Key> = reads
                .entries
                .iter()
                .filter(|(key, kept)| {
                    (key.entity == entity || key.entity.starts_with(&branch_prefix))
                        && match (&key.ask, &kept.answer) {
                            (Ask::View(_), Answer::View(_, Standing::Fixed)) => false,
                            (Ask::View(_), _) => true,
                            (Ask::Write { .. }, Answer::Refused(_, standing)) => {
                                *standing != Standing::Fixed
                            }
                            (Ask::Read(ask), Answer::Json(_)) => !is_immutable_read(ask),
                            _ => false,
                        }
                })
                .map(|(key, _)| key.clone())
                .collect();
            for key in gone {
                reads.remove(&key);
            }
        }
        if let Some(pool) = self.store() {
            super::held::forget_entity(&pool, entity).await;
        }
    }

    /// Drop what is kept of `source`'s grants: a write it refused says the
    /// kept answer may be wrong, so the next ask asks the source.
    pub fn forget_grants(&self, source: &str) {
        let generations: Vec<u64> = self
            .0
            .recipes
            .lock()
            .expect("the recipes")
            .iter()
            .filter(|(_, (id, _))| id == source)
            .map(|(generation, _)| *generation)
            .collect();
        let mut reads = self.reads();
        let gone: Vec<Key> = reads
            .entries
            .keys()
            .filter(|key| {
                generations.contains(&key.generation) && matches!(key.ask, Ask::Write { .. })
            })
            .cloned()
            .collect();
        for key in gone {
            reads.remove(&key);
        }
        if let Some(pool) = self.store()
            && let Ok(handle) = tokio::runtime::Handle::try_current()
        {
            let source = source.to_owned();
            handle.spawn(async move {
                super::held::forget_source_prefix(&pool, &source, "write:").await;
            });
        }
    }

    /// Every kept answer as read `by` earlier: a test's stand-in for time
    /// passing.
    #[cfg(feature = "test-util")]
    pub fn age_reads(&self, by: chrono::TimeDelta) {
        for kept in self.reads().entries.values_mut() {
            kept.at -= by;
        }
    }

    /// Note that a read behind of `key` is about to tell the shell its
    /// answer: the page's read of it within [`ECHO_WINDOW`] is its echo.
    fn told(&self, key: &Key) {
        let mut told = self.0.told.lock().expect("the told keys");
        let now = std::time::Instant::now();
        told.retain(|_, at| now.duration_since(*at) < ECHO_WINDOW);
        told.insert(key.clone(), now);
    }

    /// Whether this ask of `key` is the page's echo of a tell
    /// ([`ECHO_WINDOW`]): the answer kept was read a moment ago, and the
    /// page reads it because it was told so, so it is not read behind
    /// again. Once a tell: the next ask is read behind as any other.
    fn echo(&self, key: &Key) -> bool {
        let mut told = self.0.told.lock().expect("the told keys");
        told.remove(key)
            .is_some_and(|at| at.elapsed() < ECHO_WINDOW)
    }

    fn tell(&self, fresh: ViewFresh) {
        let listener = self.0.fresh.lock().expect("the listener").clone();
        if let Some(listener) = listener {
            listener(fresh);
        }
    }

    fn reads(&self) -> std::sync::MutexGuard<'_, Reads> {
        self.0.reads.lock().expect("the read cache")
    }

    fn drop_reads(&self, generation: u64) {
        self.0
            .recipes
            .lock()
            .expect("the recipes")
            .remove(&generation);
        self.0
            .reads
            .lock()
            .expect("the read cache")
            .drop_generation(generation);
    }
}

/// A read behind a drawn answer, in the background lane (the ux16 overs
/// pass, 2026-11-17): its requests stand aside while a person's reads of the
/// same server wait or are out ([`knobas_http::Lane::Background`]), as the
/// sync's do. Nobody waits on it: the page drew what knobas held and is told
/// if this one differs. On Björn's PC a compare's first open waited 450 ms
/// for Gitea's answer where Gitea answers it in 40 to 90 ms alone: the
/// branch view the page drew from what knobas held was read again behind it
/// at the same moment, eight requests (every commit with its files, all
/// branches, the open pull requests, the statuses) on the server beside the
/// compare's two, and the server answered all of them at once.
///
/// Not after a person's write: a read behind a view of the repository (or
/// item) a write of theirs landed on in the last [`WRITTEN_FOR`] goes as a
/// person's read, since it is what shows them the write took (a merge, a
/// comment, a branch made) once the page's own echo of it goes.
fn behind_lane<F: std::future::Future>(work: F) -> impl std::future::Future<Output = F::Output> {
    knobas_http::behind(work)
}

/// How long after a person's write lands its repository's or item's reads
/// behind go as a person's ([`behind_lane`]): the write's read back and the
/// source's run after it are seconds; a page left open longer reads behind
/// as any other.
pub const WRITTEN_FOR: std::time::Duration = std::time::Duration::from_secs(30);

fn written() -> &'static Mutex<Vec<(String, std::time::Instant)>> {
    static WRITTEN: std::sync::OnceLock<Mutex<Vec<(String, std::time::Instant)>>> =
        std::sync::OnceLock::new();
    WRITTEN.get_or_init(Mutex::default)
}

/// A repository or item as far as a write's reach goes: the id up to a
/// branch, commit (`@`) or pull request (`#`), so a merge of `repo#12`
/// reaches the repository's branches and `repo@refs/heads/x`'s view.
fn reach(entity: &str) -> &str {
    entity.find(['@', '#']).map_or(entity, |at| &entity[..at])
}

/// A person's write landed on `entity` (the write queue's
/// `FollowLandings`): its repository's or item's reads behind go as a
/// person's for [`WRITTEN_FOR`].
pub fn note_write(entity: &str) {
    let mut all = written().lock().expect("the writes noted");
    all.retain(|(_, at)| at.elapsed() < WRITTEN_FOR);
    all.push((reach(entity).to_owned(), std::time::Instant::now()));
}

/// Whether a write of a person's landed on `entity`'s reach within
/// [`WRITTEN_FOR`].
fn written_lately(entity: &str) -> bool {
    let reach = reach(entity);
    written()
        .lock()
        .expect("the writes noted")
        .iter()
        .any(|(noted, at)| noted == reach && at.elapsed() < WRITTEN_FOR)
}

/// Why a write is drawn disabled when its grants could not be read (#2306):
/// a write is never drawn as allowed on a failed read, and the reader is told
/// it is knobas that does not know, not the source that refused.
fn unasked(error: &SourceError) -> String {
    format!(
        "knobas could not ask whether this credential may make this write ({error}); \
         it asks again when the write is drawn again"
    )
}

/// What is kept, by the build it was read through and the entity.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Key {
    generation: u64,
    entity: String,
    ask: Ask,
}

/// A view's section, a write's grants, or a file's bytes under a cap.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Ask {
    View(Option<String>),
    Write {
        op: String,
        field: Option<String>,
    },
    Bytes {
        path: String,
        commit: Option<String>,
        cap: u64,
    },
    /// A pipeline's run over a file (#2264): `pipeline` is its steps and
    /// limits, written out.
    Piped {
        path: String,
        commit: Option<String>,
        pipeline: String,
    },
    /// A source read other than a view, by its name (ADR-0042).
    Read(String),
    /// A loose file's bytes, keyed by its key in `Key::entity` (#2844), or
    /// with `pipeline` a run over them.
    Loose {
        pipeline: Option<String>,
    },
}

impl Key {
    fn of_view(generation: u64, entity: &str, section: Option<&str>) -> Self {
        Self {
            generation,
            entity: entity.to_owned(),
            ask: Ask::View(section.map(str::to_owned)),
        }
    }

    fn of_ask(generation: u64, ask: &WriteAsk) -> Self {
        Self {
            generation,
            entity: ask.entity.clone(),
            ask: Ask::Write {
                op: ask.op.clone(),
                field: ask.field.clone(),
            },
        }
    }
}

/// A view's answer and what it stands at: the standing said with the
/// answer, else the source's own `view_standing` for the pair (#2674).
fn view_verdict(
    fresh: WithStanding<Option<SourceView>>,
    source: &dyn Source,
    entity: &str,
    section: Option<&str>,
) -> (Option<SourceView>, Standing) {
    let standing = fresh
        .standing
        .unwrap_or_else(|| source.view_standing(entity, section));
    (fresh.answer, standing)
}

/// What a byte read stands at: the standing said with the answer, else the
/// source's own `bytes_standing` for the read (#2672).
fn bytes_verdict(
    said: Option<Standing>,
    source: &dyn Source,
    entity: &str,
    path: &str,
    commit: Option<&str>,
) -> Standing {
    said.unwrap_or_else(|| source.bytes_standing(entity, path, commit))
}

/// A view held between sessions, and the standing its source said with it
/// where it said one: [`LiveSources::hold`] writes such a view as
/// `WithStanding`'s JSON (#2674), and every other as the view alone.
fn held_view(answer: serde_json::Value) -> Option<(Option<SourceView>, Option<Standing>)> {
    let said = answer
        .as_object()
        .is_some_and(|held| held.contains_key("answer") && held.contains_key("standing"));
    if said {
        let held: WithStanding<Option<SourceView>> = serde_json::from_value(answer).ok()?;
        return Some((held.answer, held.standing));
    }
    serde_json::from_value(answer).ok().map(|view| (view, None))
}

/// One ask's verdict in a refused-writes answer, and what it stands at:
/// the standing said with the answer, else the source's own
/// `refusal_standing` for the ask (#2652).
fn verdict(
    fresh: &WithStanding<Vec<RefusedWrite>>,
    source: &dyn Source,
    ask: &WriteAsk,
) -> (Option<RefusedWrite>, Standing) {
    let refusal = fresh.answer.iter().find(|r| r.refuses(ask)).cloned();
    let standing = fresh
        .standing
        .unwrap_or_else(|| source.refusal_standing(ask));
    (refusal, standing)
}

/// A kept answer: a view, whether one write is refused and why, or a file's
/// bytes.
#[derive(Clone)]
enum Answer {
    /// A view, and what it stands at, kept beside it (#2674).
    View(Option<SourceView>, Standing),
    /// Whether one write is refused and why, and what the answer stands
    /// at, kept beside it (#2652).
    Refused(Option<RefusedWrite>, Standing),
    Bytes(Option<Arc<FileBytes>>),
    Piped(Arc<crate::file_pipeline::PipeRun>),
    /// A loose file's bytes (#2844).
    Loose(Arc<LooseBytes>),
    /// A read other than a view, as JSON (ADR-0042).
    Json(Arc<serde_json::Value>),
}

impl Answer {
    /// The bytes it takes and the digest a moved one is told by: a view's and
    /// a grant's from their JSON, the measure of their size the app already
    /// has; a file's by its length, since its JSON would be four times it,
    /// with no digest, since a byte read is kept only where it cannot move.
    fn measure(&self) -> Option<(usize, u64)> {
        let json = match self {
            // A standing that moved is a moved answer, as for a refusal.
            Self::View(view, standing) => [
                serde_json::to_vec(view).ok()?,
                format!(" {standing:?}").into_bytes(),
            ]
            .concat(),
            Self::Json(json) => serde_json::to_vec(json.as_ref()).ok()?,
            // Refused with no words is not the same answer as taken, and a
            // standing that moved is a moved answer, so a read behind keeps
            // the new one.
            Self::Refused(refused, standing) => [
                refused.as_ref().map_or_else(
                    || b"taken".to_vec(),
                    |r| [b"refused:", r.reason.as_bytes()].concat(),
                ),
                format!(" {standing:?}").into_bytes(),
            ]
            .concat(),
            Self::Bytes(read) => {
                let bytes = match read.as_deref() {
                    Some(FileBytes::Read(bytes)) => bytes.len(),
                    Some(FileBytes::TooLarge { .. }) | None => 0,
                };
                return Some((bytes, 0));
            }
            // Kept only over fixed bytes, so never compared either.
            Self::Piped(run) => return Some((run.weight(), 0)),
            // Kept only where it never changes, so never compared either.
            Self::Loose(read) => {
                let bytes = match read.as_ref() {
                    LooseBytes::Read(bytes) | LooseBytes::Kept { bytes, .. } => bytes.len(),
                    LooseBytes::TooLarge { .. } | LooseBytes::Gone => 0,
                };
                return Some((bytes, 0));
            }
        };
        Some((json.len(), digest(&json)))
    }
}

/// The kept views, least recently used first by `order`.
struct Reads {
    bound: usize,
    held: usize,
    /// Advanced on every use; an entry's last use is its place in `order`.
    clock: u64,
    entries: HashMap<Key, Kept>,
    order: BTreeMap<u64, Key>,
}

struct Kept {
    answer: Answer,
    /// When the answer was read: now for a read made now, a held read's own
    /// time for one taken from `sync.held_read`.
    at: DateTime<Utc>,
    bytes: usize,
    /// Its JSON's hash, against which a read behind is compared.
    digest: u64,
    used: u64,
}

fn digest(json: &[u8]) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    json.hash(&mut hasher);
    hasher.finish()
}

impl Reads {
    fn new(bound: usize) -> Self {
        Self {
            bound,
            held: 0,
            clock: 0,
            entries: HashMap::new(),
            order: BTreeMap::new(),
        }
    }

    fn tick(&mut self) -> u64 {
        self.clock += 1;
        self.clock
    }

    fn get(&mut self, key: &Key) -> Option<Answer> {
        self.get_at(key).map(|(answer, _)| answer)
    }

    /// [`Self::get`], and when the answer was read.
    fn get_at(&mut self, key: &Key) -> Option<(Answer, DateTime<Utc>)> {
        let now = self.tick();
        let kept = self.entries.get_mut(key)?;
        self.order.remove(&kept.used);
        kept.used = now;
        self.order.insert(now, key.clone());
        Some((kept.answer.clone(), kept.at))
    }

    /// When `key`'s answer was read, where it is kept; its use unchanged.
    fn at_of(&self, key: &Key) -> Option<DateTime<Utc>> {
        self.entries.get(key).map(|kept| kept.at)
    }

    /// Replace `key`'s answer where it is still kept (a forget or the bound
    /// may have dropped it since), and say whether the answer moved. An
    /// answer that did not move is read now all the same.
    fn replace(&mut self, key: &Key, answer: Answer) -> bool {
        let Some(before) = self.entries.get(key).map(|kept| kept.digest) else {
            return false;
        };
        let moved = answer.measure().map(|(_, digest)| digest) != Some(before);
        if moved {
            self.put(key.clone(), answer);
        } else if let Some(kept) = self.entries.get_mut(key) {
            kept.at = Utc::now();
        }
        moved
    }

    fn put(&mut self, key: Key, answer: Answer) {
        self.put_at(key, answer, Utc::now());
    }

    /// [`Self::put`], read at `at`.
    fn put_at(&mut self, key: Key, answer: Answer, at: DateTime<Utc>) {
        let Some((bytes, digest)) = answer.measure() else {
            return;
        };
        if bytes > self.bound {
            self.remove(&key);
            return;
        }
        self.remove(&key);
        let used = self.tick();
        self.held += bytes;
        self.order.insert(used, key.clone());
        self.entries.insert(
            key,
            Kept {
                answer,
                at,
                bytes,
                digest,
                used,
            },
        );
        while self.held > self.bound {
            let Some((_, oldest)) = self.order.pop_first() else {
                break;
            };
            if let Some(dropped) = self.entries.remove(&oldest) {
                self.held -= dropped.bytes;
            }
        }
    }

    fn remove(&mut self, key: &Key) {
        if let Some(kept) = self.entries.remove(key) {
            self.order.remove(&kept.used);
            self.held -= kept.bytes;
        }
    }

    fn drop_generation(&mut self, generation: u64) {
        let gone: Vec<Key> = self
            .entries
            .keys()
            .filter(|key| key.generation == generation)
            .cloned()
            .collect();
        for key in gone {
            self.remove(&key);
        }
    }
}

/// `entity`'s record, the records of every live entity of `kind` of its
/// source whose stored parents name it (the stored parents
/// `EntityFilter.parent` reads, `sync.item_parent`), and the newest sync
/// among them: what `Source::mirror_listing` draws from. `None` where the
/// mirror does not hold `entity` or the read fails, which draws nothing.
pub(crate) async fn records_under(
    pool: &PgPool,
    entity: &str,
    kind: &str,
) -> Option<(serde_json::Value, Vec<serde_json::Value>, DateTime<Utc>)> {
    let (payload, synced_at, source_id, title) =
        sqlx::query_as::<_, (serde_json::Value, DateTime<Utc>, String, String)>(
            "select payload, synced_at, source_id, title from sync.item where entity_id = $1",
        )
        .bind(entity)
        .fetch_optional(pool)
        .await
        .ok()??;
    let under: Vec<(serde_json::Value, DateTime<Utc>)> = sqlx::query_as(
        "select c.payload, c.synced_at
           from sync.item c
           join knobas.entity e on e.id = c.entity_id and e.deleted_at is null
          where c.source_id = $1 and c.kind = $2
            and c.entity_id in (select ip.entity_id from sync.item_parent ip
                                  join knobas.source_config s on s.id = $1 and s.kind = ip.adapter_kind
                                 where lower(ip.name) = lower($3))",
    )
    .bind(&source_id)
    .bind(kind)
    .bind(&title)
    .fetch_all(pool)
    .await
    .ok()?;
    let newest = under
        .iter()
        .map(|(_, at)| *at)
        .fold(synced_at, DateTime::max);
    Some((
        payload,
        under.into_iter().map(|(payload, _)| payload).collect(),
        newest,
    ))
}

/// The payload the mirror holds live for `entity` of source `source_id`,
/// of `kind` where it names one (#2808): as the last sync or refresh wrote
/// it, read as a refresh reads it (`knobas_sync::refresh`, #2778). `None`
/// for an id it holds nothing live of: never held, tombstoned or expired. A
/// failed read is logged and is `None`, so the view is asked as before.
pub(crate) async fn live_payload(
    pool: &PgPool,
    source_id: &str,
    entity: &str,
    kind: Option<&str>,
) -> Option<serde_json::Value> {
    sqlx::query_scalar(
        "select i.payload
           from sync.item i join knobas.entity e on e.id = i.entity_id
          where i.entity_id = $1 and i.source_id = $2 and e.deleted_at is null
            and ($3::text is null or i.kind = $3)",
    )
    .bind(entity)
    .bind(source_id)
    .bind(kind)
    .fetch_optional(pool)
    .await
    .unwrap_or_else(|error| {
        tracing::debug!(%entity, %error, "the mirror's payload did not read; the view is asked without it");
        None
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A held view row reads back in both shapes (#2674): a plain view, as
    /// every built-in's row and every row held before #2674 is, with no
    /// standing; and `WithStanding`'s JSON, as `hold` writes an external
    /// adapter's that said one. A plain view decodes as a `WithStanding` with
    /// nothing in it, so the shape is told by both keys, never by trying.
    #[test]
    fn a_held_view_reads_back_plain_or_with_the_standing_said() {
        let view = SourceView {
            zone: None,
            sections: Vec::new(),
            actions: Vec::new(),
        };
        let plain = serde_json::to_value(Some(&view)).unwrap();
        assert_eq!(held_view(plain), Some((Some(view.clone()), None)));
        assert_eq!(held_view(serde_json::Value::Null), Some((None, None)));
        for standing in [Standing::Live, Standing::Fixed, Standing::Moving] {
            let said = serde_json::to_value(WithStanding::at(Some(&view), standing)).unwrap();
            assert_eq!(held_view(said), Some((Some(view.clone()), Some(standing))));
        }
        let none_said = serde_json::to_value(WithStanding::at(None::<SourceView>, Standing::Fixed));
        assert_eq!(
            held_view(none_said.unwrap()),
            Some((None, Some(Standing::Fixed)))
        );
        assert_eq!(held_view(serde_json::json!({ "sections": 3 })), None);
    }

    fn loose_at(key: &str) -> Key {
        Key {
            generation: 1,
            entity: key.to_owned(),
            ask: Ask::Loose { pipeline: None },
        }
    }

    /// **One read of an unchanging loose file** (#2891, spec #2838 story 62):
    /// a default's chain and the plain read ask in the same moment, the
    /// source is asked once, and both get its bytes. A press after it is
    /// answered from what was kept.
    #[tokio::test]
    async fn two_askers_of_a_loose_file_ask_its_source_once() {
        let (live, at) = (LiveSources::default(), loose_at("m-1"));
        let asks = AtomicUsize::new(0);
        let answered = tokio::sync::Notify::new();
        let ask = async || {
            asks.fetch_add(1, Ordering::Relaxed);
            answered.notified().await;
            Ok(Some(LooseBytes::Read(b"<a/>".to_vec())))
        };
        let (first, second, ()) = tokio::join!(
            live.loose_once_at(&at, ask),
            live.loose_once_at(&at, ask),
            async {
                tokio::task::yield_now().await;
                answered.notify_waiters();
            }
        );
        let bytes = Some(LooseBytes::Read(b"<a/>".to_vec()));
        assert_eq!(
            (first.unwrap(), second.unwrap()),
            (bytes.clone(), bytes.clone())
        );
        assert_eq!(live.loose_once_at(&at, ask).await.unwrap(), bytes);
        assert_eq!(asks.load(Ordering::Relaxed), 1);
    }

    /// An answer with no bytes is every waiting asker's, an error in full,
    /// and is asked for anew by the next.
    #[tokio::test]
    async fn a_loose_read_that_failed_fails_its_askers_and_is_asked_again() {
        let (live, at) = (LiveSources::default(), loose_at("m-1"));
        let asks = AtomicUsize::new(0);
        let ask = async || {
            asks.fetch_add(1, Ordering::Relaxed);
            tokio::task::yield_now().await;
            Err(SourceError::Unreachable("no answer within 30 s".into()))
        };
        let (first, second) =
            tokio::join!(live.loose_once_at(&at, ask), live.loose_once_at(&at, ask));
        for answer in [first, second] {
            assert!(
                matches!(&answer, Err(SourceError::Unreachable(why)) if why == "no answer within 30 s"),
                "{answer:?}"
            );
        }
        assert_eq!(asks.load(Ordering::Relaxed), 1);
        live.loose_once_at(&at, ask).await.unwrap_err();
        assert_eq!(asks.load(Ordering::Relaxed), 2);
    }

    /// Whoever asked went away before the answer: the one waiting asks.
    #[tokio::test]
    async fn an_asker_that_went_away_leaves_the_read_to_the_next() {
        let (live, at) = (LiveSources::default(), loose_at("m-1"));
        let gone = async {
            let never = live.loose_once_at(&at, async || std::future::pending().await);
            tokio::select! {
                biased;
                _ = never => unreachable!(),
                () = async { for _ in 0..3 { tokio::task::yield_now().await; } } => {}
            }
        };
        let next = live.loose_once_at(&at, async || Ok(Some(LooseBytes::Gone)));
        let ((), answer) = tokio::join!(gone, next);
        assert_eq!(answer.unwrap(), Some(LooseBytes::Gone));
        assert!(live.0.loose.lock().unwrap().is_empty());
    }
}
