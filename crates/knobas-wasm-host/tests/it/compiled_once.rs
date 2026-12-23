//! A test process compiles each artifact once (#2954): what `from_bytes`
//! remembers, and what it must never hand out for other bytes.

use knobas_wasm_host::{Compiled, WasmAdapter, forget_compiled, patched_fixture, times_compiled};

/// The fixture under another adapter kind, as long a name as its own. Each
/// test has a kind of its own, so no other test has compiled its bytes.
fn fixture_called(kind: &str) -> Vec<u8> {
    patched_fixture("wasm-fixture", kind)
}

fn load(bytes: &[u8]) -> WasmAdapter {
    WasmAdapter::from_bytes(bytes).unwrap_or_else(|e| panic!("the component must load: {e}"))
}

/// **A changed artifact is compiled for itself**, however much of it is the
/// fixture's: as long, and different in one name.
#[test]
fn a_changed_artifact_answers_for_itself_and_not_for_the_one_before() {
    let fixture = std::fs::read(knobas_wasm_host::fixture_component()).unwrap();
    let changed = fixture_called("wasm-changed");
    assert_eq!(fixture.len(), changed.len());
    for (bytes, kind) in [
        (&fixture, "wasm-fixture"),
        (&changed, "wasm-changed"),
        (&fixture, "wasm-fixture"),
    ] {
        assert_eq!(load(bytes).kind(), kind);
    }
}

/// The same bytes are compiled once, also where two ask at once, and each load
/// is still one that compiled, as far as anybody can tell. Forgotten, they are
/// compiled again, which is what a run that times a load needs.
#[test]
fn the_same_bytes_are_compiled_once() {
    let bytes = fixture_called("wasm-onlyone");
    assert_eq!(times_compiled(&bytes), 0);
    std::thread::scope(|scope| {
        for _ in 0..2 {
            scope.spawn(|| assert_eq!(load(&bytes).compiled(), Compiled::Anew));
        }
    });
    assert_eq!(load(&bytes).kind(), "wasm-onlyone");
    assert_eq!(times_compiled(&bytes), 1);
    forget_compiled(&bytes);
    assert_eq!(load(&bytes).kind(), "wasm-onlyone");
    assert_eq!(times_compiled(&bytes), 2);
}

/// Bytes that don't compile are tried and refused each time.
#[test]
fn bytes_that_do_not_compile_are_tried_again() {
    let bytes = b"no component, and nobody else's bytes";
    for tries in 1..=2 {
        assert!(WasmAdapter::from_bytes(bytes).is_err());
        assert_eq!(times_compiled(bytes), tries);
    }
}
