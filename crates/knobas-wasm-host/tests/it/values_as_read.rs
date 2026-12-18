//! A queued form *Save* hands each changed field's value as read (#2935,
//! `knobas:adapter@1.17.0`): the fixture refuses one whose changed field
//! moved on the yard since the form was read, and the host never hands the
//! values to a component built before 1.17.0. Nor does it hand any component
//! the changed fields' labels (#2967), which are for the write queue's panel.
//! The fixture says it compares them (#2966, `knobas:adapter@1.21.0`), so the
//! queue leaves the hold to it.

use crate::pages::{at_noon, yard};
use knobas_source::{LABELS_FIELD, READ_FIELD, SourceError, WriteOp};

/// The feeder lane's *Save* with its speed limit set to 30 and its mode
/// to steady, made against a form that read `speed` and `mode`.
fn save(speed: &str, mode: &str) -> WriteOp {
    WriteOp::SourceAction {
        entity: "yard:lane-feeder".into(),
        id: "save_lane_settings".into(),
        fields: [
            ("speed".to_owned(), "30".to_owned()),
            ("mode".to_owned(), "steady".to_owned()),
            (
                READ_FIELD.to_owned(),
                format!(r#"{{"mode":"{mode}","speed":"{speed}"}}"#),
            ),
        ]
        .into(),
    }
}

/// The feeder lane starts at 40 km/h in rush hours. A save made against
/// those values lands; one made against a form that read 35 km/h is
/// refused as moved, naming the speed limit as the yard holds it, with
/// every changed field's value now as the base *Apply anyway* sends again
/// against, and that send lands.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_queued_save_over_a_field_that_moved_is_refused_as_moved() {
    let source = yard(&knobas_wasm_host::load_fixture(), at_noon());
    let error = source
        .write(save("35", "rush"))
        .await
        .expect_err("the speed limit moved");
    let SourceError::Moved { base, current } = error else {
        panic!("moved: {error:?}");
    };
    assert_eq!(current, "Speed limit: 40");
    assert_eq!(base, r#"{"mode":"rush","speed":"40"}"#);

    let WriteOp::SourceAction {
        entity,
        id,
        mut fields,
    } = save("35", "rush")
    else {
        unreachable!()
    };
    fields.insert(READ_FIELD.to_owned(), base);
    source
        .write(WriteOp::SourceAction { entity, id, fields })
        .await
        .expect("sent again against what the reader saw");

    // The lane holds 30 km/h, steady, now: the values to store.
    source
        .write(save("40", "rush"))
        .await
        .expect("a save delivered again, its values stored, lands");
}

/// A component built against 1.16.0 is never handed the values as read:
/// the same save over a moved speed limit reaches the 1.16.0 build without
/// them, so it stores it rather than refusing it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_component_before_1_17_is_never_handed_the_values_as_read() {
    let older = knobas_wasm_host::load_fixture_at(&knobas_wasm_host::fixture_component_v1_16());
    assert_eq!(older.version().to_string(), "1.16.0");
    let source = yard(&older, at_noon());
    source
        .write(save("35", "rush"))
        .await
        .expect("handed no values as read, the 1.16.0 build stores it");
}

/// The fixture declares that it compares the values its lanes' *Save* was
/// read as (#2966), and does: one made against values the yard doesn't hold
/// is refused as moved. The 1.20.0 build says the same in its descriptor,
/// and the host drops it, so its saves hold on the whole record.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_component_from_1_21_says_which_save_it_compares() {
    use knobas_spi_types::delivery::Projection;
    let source = yard(&knobas_wasm_host::load_fixture(), at_noon());
    let descriptor = source.descriptor();
    assert_eq!(descriptor.compares_read, ["save_lane_settings"]);
    assert_eq!(
        knobas_source::contract::check_compares_read(&descriptor),
        Ok(())
    );
    assert_eq!(
        save("40", "rush").projection(Some(&descriptor)),
        Projection::Liveness
    );
    knobas_source::contract::refuses_a_moved_save(&*source, save("40", "rush")).await;

    let older = knobas_wasm_host::load_fixture_at(&knobas_wasm_host::fixture_component_v1_20());
    assert_eq!(older.version().to_string(), "1.20.0");
    let descriptor = yard(&older, at_noon()).descriptor();
    assert!(descriptor.compares_read.is_empty());
    assert_eq!(
        save("40", "rush").projection(Some(&descriptor)),
        Projection::WHOLE
    );
}

/// No component is handed the changed fields' labels (#2967), the current
/// one included. The fixture refuses a save with a field its form doesn't
/// draw, as it refuses one named nearly the same here, so the save that
/// carries the labels lands only because the host dropped them.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn no_component_is_handed_a_save_s_labels() {
    let with = |key: &str| {
        let mut op = save("40", "rush");
        let WriteOp::SourceAction { fields, .. } = &mut op else {
            unreachable!()
        };
        fields.insert(
            key.to_owned(),
            r#"{"mode":"Mode","speed":"Speed limit"}"#.to_owned(),
        );
        op
    };
    for adapter in [
        knobas_wasm_host::load_fixture(),
        knobas_wasm_host::load_fixture_at(&knobas_wasm_host::fixture_component_v1_16()),
    ] {
        let source = yard(&adapter, at_noon());
        let error = source
            .write(with("knobas:labelled"))
            .await
            .expect_err("a field the form doesn't draw");
        assert!(error.to_string().contains("knobas:labelled"), "{error}");
        source
            .write(with(LABELS_FIELD))
            .await
            .unwrap_or_else(|error| panic!("{}: {error}", adapter.version()));
    }
}
