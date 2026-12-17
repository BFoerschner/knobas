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

/// What an install does: the static check compiles, and the form it
/// compiled is kept, so the first start after it compiles nothing.
#[test]
fn a_form_kept_from_a_checked_load_is_read_back_without_compiling() {
    let dir = tempfile::tempdir().unwrap();
    let kept = KeptForms::new(dir.path());
    let bytes = fixture_bytes();
    let checked = WasmAdapter::from_bytes(&bytes).unwrap();

    checked.keep(&kept);
    let started = load(&bytes, &kept);

    assert_eq!(started.compiled(), Compiled::Kept);
    assert_eq!(started.kind(), "wasm-fixture");
}

#[test]
fn another_artifact_is_compiled_and_not_handed_a_form_kept_for_the_first() {
    let dir = tempfile::tempdir().unwrap();
    let kept = KeptForms::new(dir.path());
    let current = fixture_bytes();
    let older = std::fs::read(knobas_wasm_host::fixture_component_v1_18()).unwrap();

    load(&current, &kept);
    let other = load(&older, &kept);

    assert_eq!(other.compiled(), Compiled::Anew);
    assert_eq!(other.version().to_string(), "1.18.0");
    assert_eq!(load(&older, &kept).compiled(), Compiled::Kept);
    assert_eq!(load(&current, &kept).version(), fixture_version());
}

/// A form kept under the artifact's digest that holds another artifact's
/// code (a file copied or renamed by hand) is never read back as this one.
#[test]
fn a_form_kept_under_the_digest_for_other_bytes_is_compiled_anew() {
    let dir = tempfile::tempdir().unwrap();
    let kept = KeptForms::new(dir.path());
    let current = fixture_bytes();
    let older = std::fs::read(knobas_wasm_host::fixture_component_v1_18()).unwrap();
    load(&older, &kept);
    std::fs::copy(
        KeptForms::path(dir.path(), &knobas_wasm_host::manifest::sha256(&older)),
        KeptForms::path(dir.path(), &knobas_wasm_host::manifest::sha256(&current)),
    )
    .unwrap();

    let adapter = load(&current, &kept);

    assert_eq!(adapter.compiled(), Compiled::Anew);
    assert_eq!(adapter.version(), fixture_version());
}

#[test]
fn a_form_kept_by_another_engine_version_is_compiled_again_and_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = fixture_bytes();
    load(
        &bytes,
        &KeptForms::for_engine(dir.path(), "an-older-wasmtime"),
    );
    let kept = KeptForms::new(dir.path());

    let after_upgrade = load(&bytes, &kept);
    let next_start = load(&bytes, &kept);

    assert_eq!(after_upgrade.compiled(), Compiled::Anew);
    assert_eq!(next_start.compiled(), Compiled::Kept);
}

#[test]
fn a_corrupt_kept_form_is_compiled_anew_and_the_load_succeeds() {
    let bytes = fixture_bytes();
    let digest = knobas_wasm_host::manifest::sha256(&bytes);
    let corruptions: [(&str, Corrupt); 5] = [
        // Inside the compiled code, which wasmtime reads back as it finds it:
        // only the form's own hash in the header sees this one.
        ("a byte of the code flipped", |file| {
            let at = file.len() / 2;
            file[at] ^= 0xff;
        }),
        ("a byte of its tail flipped", |file| {
            let at = file.len() - 100;
            file[at] ^= 0xff;
        }),
        ("cut short", |file| file.truncate(file.len() / 2)),
        ("emptied", Vec::clear),
        ("its header torn", |file| file.drain(..10).for_each(drop)),
    ];
    for (how, corrupt) in corruptions {
        let dir = tempfile::tempdir().unwrap();
        let kept = KeptForms::new(dir.path());
        load(&bytes, &kept);
        let path = KeptForms::path(dir.path(), &digest);
        let mut file = std::fs::read(&path).unwrap();
        corrupt(&mut file);
        std::fs::write(&path, file).unwrap();

        let adapter = load(&bytes, &kept);

        assert_eq!(adapter.compiled(), Compiled::Anew, "{how}");
        assert_eq!(adapter.kind(), "wasm-fixture", "{how}");
        assert_eq!(
            load(&bytes, &kept).compiled(),
            Compiled::Kept,
            "{how}: replaced"
        );
    }
}

/// The current fixture's world, as its own load reads it.
fn fixture_version() -> knobas_wasm_host::Version {
    knobas_wasm_host::load_fixture().version()
}

/// One way a kept form's file is spoiled.
type Corrupt = fn(&mut Vec<u8>);
