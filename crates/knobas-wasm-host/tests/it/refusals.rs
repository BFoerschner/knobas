//! Refused writes cross the boundary (#2652, ADR-0065 *How a pure answer
//! crosses*): a component built against `knobas:adapter@1.8.0` answers
//! `refusals.refused-writes` with the writes its login cannot make, each with
//! its reason, and says what the answer stands at. It may send requests of
//! any method while it finds out. A component built against 1.7.0 or earlier
//! has no such export, loads, and refuses nothing, as before.

use knobas_source::grants::{RefusedWrite, WriteAsk};
use knobas_source::instance::SourceInstance;
use knobas_source::view::Standing;
use knobas_wasm_host::load_fixture;
use serde_json::json;

fn instance(base_url: &str, config: serde_json::Value) -> SourceInstance {
    SourceInstance {
        id: "wiki".to_owned(),
        kind: "wasm-fixture".to_owned(),
        display_name: "Harbour wiki".to_owned(),
        base_url: base_url.to_owned(),
        auth: None,
        secret: None,
        account: None,
        config,
    }
}

fn edit(key: &str) -> WriteAsk {
    WriteAsk::new(format!("wiki:{key}"), "update_page")
}

/// The reason the fixture gives for the rules page, which its login may not
/// edit: written out here, not read from the fixture.
const RULES_REASON: &str =
    "Only the harbour master may edit Berthing rules; this login is a deckhand's.";

/// The rules page's edit is refused with its reason; the handbook's and a
/// create under the rules are not. The answer says it moves, and the
/// standing asked before the read says nothing of it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_1_8_component_refuses_the_writes_its_login_cannot_make_and_says_it_moves() {
    let source = load_fixture()
        .build(instance("", json!({})))
        .expect("the fixture builds");
    let asks = [
        edit("page-rules"),
        edit("page-handbook"),
        WriteAsk::new("wiki:page-rules", "create_page"),
    ];
    let answer = source
        .refused_writes_with_standing(&asks)
        .await
        .expect("the read crosses");
    assert_eq!(
        answer.answer,
        [RefusedWrite::of(&edit("page-rules"), RULES_REASON)]
    );
    assert_eq!(answer.standing, Some(Standing::Moving));
    assert_eq!(
        source
            .refused_writes(&asks)
            .await
            .expect("the read crosses"),
        answer.answer,
        "the answer without its standing"
    );
    assert_eq!(
        source.refusal_standing(&edit("page-rules")),
        Standing::Live,
        "no guest call runs before the read: the standing comes with the answer"
    );
}
