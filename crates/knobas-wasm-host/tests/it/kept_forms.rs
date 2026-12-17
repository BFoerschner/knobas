//! A component's compiled form, kept between starts (#3059): the first load
//! of an artifact compiles it and keeps the result under the artifact's
//! digest and the engine's version; a later load reads it back instead.

use knobas_wasm_host::{Compiled, KeptForms, WasmAdapter};

fn fixture_bytes() -> Vec<u8> {
    std::fs::read(knobas_wasm_host::fixture_component()).expect("the fixture is built")
}

fn load(bytes: &[u8], kept: &KeptForms) -> WasmAdapter {
    match WasmAdapter::from_bytes_kept(bytes, kept) {
        Ok(adapter) => adapter,
        Err(e) => panic!("the fixture must load: {e}"),
    }
}

#[test]
fn a_second_load_of_the_same_artifact_reads_the_kept_form_without_compiling() {
    let dir = tempfile::tempdir().unwrap();
    let kept = KeptForms::new(dir.path());
    let bytes = fixture_bytes();

    let first = load(&bytes, &kept);
    let second = load(&bytes, &kept);

    assert_eq!(first.compiled(), Compiled::Anew);
    assert_eq!(second.compiled(), Compiled::Kept);
    assert_eq!(second.kind(), "wasm-fixture");
    assert_eq!(second.version(), first.version());
}
