//! Progress is throttled on purpose: a 40,000-item Jira sync that reported per
//! item would push 40,000 messages across the IPC bridge for a progress bar
//! that can show at most a few hundred distinct states.

use std::sync::{Arc, Mutex};
use std::time::Instant;

use knobas_source::{
    Capability, ConnectionInfo, Cursor, KindInfo, Sink, Source, SourceDescriptor, SourceError,
    SyncItem, WriteOp,
};
use knobas_source_mock::MockSource;
use knobas_sync::progress::{Observed, ProgressSink, SyncProgress};

#[derive(Default)]
struct Recorder(Mutex<Vec<SyncProgress>>);

impl ProgressSink for Recorder {
    fn report(&self, progress: SyncProgress) {
        self.0.lock().unwrap().push(progress);
    }
}

/// A sink that counts what actually reached it, so the decorator can be proven
/// not to drop or duplicate an item.
#[derive(Default)]
struct Counting(Mutex<Vec<String>>);

#[async_trait::async_trait]
impl Sink for Counting {
    async fn item(&mut self, item: SyncItem) -> Result<(), SourceError> {
        self.0.lock().unwrap().push(item.entity.to_string());
        Ok(())
    }
}

/// An adapter that pushes `n` items as fast as it can.
struct Flood(usize);

#[async_trait::async_trait]
impl Source for Flood {
    /// Draws nothing: this fake has no source view (#661).
    async fn view(
        &self,
        _entity: &str,
        _section: Option<&str>,
    ) -> Result<Option<knobas_source::view::SourceView>, knobas_source::SourceError> {
        Ok(None)
    }

    fn descriptor(&self) -> SourceDescriptor {
        SourceDescriptor {
            id: "flood".into(),
            adapter_kind: "flood".into(),
            name: "Flood".into(),
            capabilities: Vec::<Capability>::new(),
            adapter_version: "0.1.0".into(),
            auth_methods: Vec::new(),
            accepts_account: false,
            min_sync_interval_secs: 60,
            roles: Vec::new(),
            source_actions: Vec::new(),
            clone_from: Vec::new(),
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
            write_ops: Vec::new(),
            entity_kinds: vec![KindInfo {
                id: "ticket".into(),
                label: "T".into(),
                plural: "T".into(),
                monogram: "FL".into(),
                full_sync_exhaustive: true,
                refreshes: true,
                title_stays_in_mirror: false,
                searchable: true,
            }],
            config_schema: serde_json::json!({ "type": "object", "properties": {} }),
            // Nothing declared: this stand-in has no payload shapes to
            // read, so every path-driven read misses on it (#277).
            payload_paths: Vec::new(),
        }
    }
    async fn test_connection(&self) -> Result<ConnectionInfo, SourceError> {
        Ok(ConnectionInfo::default())
    }
    async fn sync(
        &self,
        _c: Option<Cursor>,
        sink: &mut (dyn Sink + Send),
    ) -> Result<Cursor, SourceError> {
        for n in 0..self.0 {
            sink.item(SyncItem {
                entity: knobas_core::entity::EntityRef::new("flood", &format!("F-{n}")),
                kind: "ticket".into(),
                title: String::new(),
                body_text: String::new(),
                author: None,
                updated_at: None,
                payload: serde_json::json!({}),
                web_url: None,
                deleted: false,
            })
            .await?;
        }
        Ok("done".into())
    }
    async fn write(&self, _op: WriteOp) -> Result<knobas_source::WriteReceipt, SourceError> {
        Err(SourceError::protocol("read-only"))
    }

    /// No workflow: this fake declares no `transition` write op, which is the
    /// contract battery's rule for when the read is refused (#498).
    async fn reachable_transitions(
        &self,
        entity: &str,
    ) -> Result<Vec<String>, knobas_source::SourceError> {
        Err(knobas_source::SourceError::protocol(format!(
            "this fake has no workflow, so there are no reachable transitions for {entity:?}"
        )))
    }
}

#[tokio::test]
async fn the_decorator_forwards_every_item_untouched_and_returns_the_adapters_cursor() {
    let inner = MockSource::new();
    let recorder: Arc<dyn ProgressSink> = Arc::new(Recorder::default());
    let observed = Observed::new(&inner, "mock", 7, Instant::now(), Arc::clone(&recorder));

    let mut direct = Counting::default();
    let direct_cursor: Cursor = inner.sync(None, &mut direct).await.unwrap();

    let mut through = Counting::default();
    let through_cursor: Cursor = observed.sync(None, &mut through).await.unwrap();

    assert_eq!(
        through.0.lock().unwrap().clone(),
        direct.0.lock().unwrap().clone()
    );
    assert_eq!(through_cursor, direct_cursor);
    // And it is transparent in the other direction too: the engine reads the
    // descriptor off it to build the namespace guard, so a decorator that
    // reported a different id would make every item fail the guard.
    assert_eq!(observed.descriptor().id, inner.descriptor().id);
    let sweep_gate = |d: knobas_source::SourceDescriptor| {
        d.entity_kinds
            .into_iter()
            .map(|k| (k.id, k.full_sync_exhaustive))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        sweep_gate(observed.descriptor()),
        sweep_gate(inner.descriptor()),
        "the sweep gate is read off the decorated descriptor"
    );
}

/// An adapter that says it walked its one kind whole and can't go on from its
/// position, and pushes nothing.
struct Whole;

#[async_trait::async_trait]
impl Source for Whole {
    async fn view(
        &self,
        entity: &str,
        section: Option<&str>,
    ) -> Result<Option<knobas_source::view::SourceView>, SourceError> {
        Flood(0).view(entity, section).await
    }
    fn descriptor(&self) -> SourceDescriptor {
        Flood(0).descriptor()
    }
    async fn test_connection(&self) -> Result<ConnectionInfo, SourceError> {
        Ok(ConnectionInfo::default())
    }
    async fn sync(
        &self,
        _c: Option<Cursor>,
        sink: &mut (dyn Sink + Send),
    ) -> Result<Cursor, SourceError> {
        sink.walked_whole("ticket").await;
        sink.position_refused("journal 4711 is gone").await;
        Ok("done".into())
    }
    async fn write(&self, op: WriteOp) -> Result<knobas_source::WriteReceipt, SourceError> {
        Flood(0).write(op).await
    }
    async fn reachable_transitions(&self, entity: &str) -> Result<Vec<String>, SourceError> {
        Flood(0).reachable_transitions(entity).await
    }
}

/// A sink that keeps the kinds it heard were walked whole, and the position it
/// heard was refused.
#[derive(Default)]
struct HearsWhole(Vec<String>);

#[async_trait::async_trait]
impl Sink for HearsWhole {
    async fn item(&mut self, _item: SyncItem) -> Result<(), SourceError> {
        Ok(())
    }
    async fn walked_whole(&mut self, kind: &str) {
        self.0.push(kind.to_owned());
    }
    async fn position_refused(&mut self, why: &str) {
        self.0.push(why.to_owned());
    }
}

/// The engine reads a kind walked whole (#2186) and a refused position (#3145)
/// off its own sink, so the progress decorator that the scheduler wraps every
/// run in hands both on.
#[tokio::test]
async fn the_decorator_hands_on_a_kind_walked_whole_and_a_refused_position() {
    let recorder: Arc<dyn ProgressSink> = Arc::new(Recorder::default());
    let observed = Observed::new(&Whole, "flood", 8, Instant::now(), recorder);
    let mut sink = HearsWhole::default();
    observed.sync(Some("at".into()), &mut sink).await.unwrap();
    assert_eq!(sink.0, ["ticket", "journal 4711 is gone"]);
}

/// The progress decorator hands a code key on to the engine's sink
/// (ADR-0056): the scheduler keeps the run's keys from there. A wrapper that
/// kept the trait's default dropped every one of them.
#[tokio::test]
async fn the_decorator_hands_code_keys_on() {
    struct Keyed;
    #[async_trait::async_trait]
    impl Source for Keyed {
        async fn view(
            &self,
            _entity: &str,
            _section: Option<&str>,
        ) -> Result<Option<knobas_source::view::SourceView>, knobas_source::SourceError> {
            Ok(None)
        }
        fn descriptor(&self) -> SourceDescriptor {
            Flood(0).descriptor()
        }
        async fn test_connection(&self) -> Result<ConnectionInfo, SourceError> {
            Ok(ConnectionInfo::default())
        }
        async fn sync(
            &self,
            _c: Option<Cursor>,
            sink: &mut (dyn Sink + Send),
        ) -> Result<Cursor, SourceError> {
            sink.otp_key(
                &knobas_core::entity::EntityRef::new("flood", "F-0"),
                knobas_source::passwords::OtpKey {
                    secret: knobas_source::passwords::SecretText::new("GEZDGNBVGY3TQOJQ"),
                    digits: 6,
                    period: 30,
                    algorithm: knobas_source::passwords::OtpAlgorithm::Sha1,
                },
            )
            .await;
            Ok("done".into())
        }
        async fn write(
            &self,
            _op: knobas_source::WriteOp,
        ) -> Result<knobas_source::WriteReceipt, SourceError> {
            Err(SourceError::protocol("no writes"))
        }
        async fn reachable_transitions(&self, _entity: &str) -> Result<Vec<String>, SourceError> {
            Ok(Vec::new())
        }
    }
    let inner = Keyed;
    let observed = Observed::new(
        &inner,
        "flood",
        1,
        Instant::now(),
        Arc::new(Recorder::default()),
    );
    let mut sink = knobas_source::contract::KeySink::default();
    observed.sync(None, &mut sink).await.unwrap();
    assert_eq!(
        sink.keys.len(),
        1,
        "the code key did not reach the engine's sink"
    );
    assert_eq!(sink.keys[0].0, "flood:F-0");
}

/// An adapter whose backfill walk hands one item and says which position it
/// was handed in the cursor it returns.
struct Anew;

#[async_trait::async_trait]
impl Source for Anew {
    async fn view(
        &self,
        entity: &str,
        section: Option<&str>,
    ) -> Result<Option<knobas_source::view::SourceView>, SourceError> {
        Flood(0).view(entity, section).await
    }
    fn descriptor(&self) -> SourceDescriptor {
        Flood(0).descriptor()
    }
    async fn test_connection(&self) -> Result<ConnectionInfo, SourceError> {
        Ok(ConnectionInfo::default())
    }
    async fn sync(
        &self,
        _c: Option<Cursor>,
        _sink: &mut (dyn Sink + Send),
    ) -> Result<Cursor, SourceError> {
        Ok("walked without the position".into())
    }
    async fn sync_anew(
        &self,
        discarded: Cursor,
        sink: &mut (dyn Sink + Send),
    ) -> Result<Cursor, SourceError> {
        Flood(1).sync(None, sink).await?;
        Ok(format!("handed {discarded}"))
    }
    async fn write(&self, op: WriteOp) -> Result<knobas_source::WriteReceipt, SourceError> {
        Flood(0).write(op).await
    }
    async fn reachable_transitions(&self, entity: &str) -> Result<Vec<String>, SourceError> {
        Flood(0).reachable_transitions(entity).await
    }
}

/// The scheduler wraps a backfill in the progress decorator too, so it
/// hands the discarded position on to the adapter's `sync_anew` (#2821),
/// and reports what that walk pushes as it reports a run's. A wrapper that
/// kept the trait's default would walk without the position.
#[tokio::test]
async fn the_decorator_hands_a_backfill_the_position_it_discards() {
    let recorder = Arc::new(Recorder::default());
    let reports: Arc<dyn ProgressSink> = Arc::clone(&recorder) as Arc<dyn ProgressSink>;
    let observed = Observed::new(&Anew, "flood", 9, Instant::now(), reports);
    let mut sink = Counting::default();
    let cursor = observed.sync_anew("P-1".into(), &mut sink).await.unwrap();
    assert_eq!(cursor, "handed P-1");
    assert_eq!(sink.0.lock().unwrap().clone(), ["flood:F-0"]);
    assert!(
        !recorder.0.lock().unwrap().is_empty(),
        "the backfill's walk is reported"
    );
}
