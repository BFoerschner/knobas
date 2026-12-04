//! `knobas-adapter-check`, the binary CI runs over a real external adapter
//! (#2651): a manifest and the artifact beside it, held to install's static
//! checks under this host. It passes what install would take and fails,
//! naming the adapter and the reason, what install would refuse.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use knobas_wasm_host::{fixture_component, fixture_component_v1_5, manifest};

/// A folder holding the 1.5.0 fixture as `fixture.wasm` and a manifest for
/// it, as a release's two assets lie side by side. `sha256` replaces the
/// artifact's own hash when given.
fn release(name: &str, sha256: Option<&str>) -> PathBuf {
    release_of(name, sha256, &fixture_component_v1_5(), "1.5.0")
}

/// [`release`] of the component at `component`, built against `interface`.
fn release_of(name: &str, sha256: Option<&str>, component: &Path, interface: &str) -> PathBuf {
    let bytes = std::fs::read(component)
        .expect("the 1.5.0 fixture is there; `just wasm-fixture` builds it");
    let dir = std::env::temp_dir().join(format!(
        "knobas-adapter-check-{name}-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("fixture.wasm"), &bytes).unwrap();
    let manifest = serde_json::json!({
        "adapter_kind": "wasm-fixture",
        "adapter_version": "0.1.0",
        "interface_version": interface,
        "artifact": {
            "file": "fixture.wasm",
            "sha256": sha256.map_or_else(|| manifest::sha256(&bytes), str::to_owned),
        },
        "hosts": ["{base_url}"],
    });
    std::fs::write(dir.join("knobas-adapter.json"), manifest.to_string()).unwrap();
    dir
}

fn run(manifest: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_knobas-adapter-check"))
        .arg(manifest)
        .output()
        .expect("the binary runs")
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[test]
fn an_adapter_install_would_take_passes_and_is_named() {
    let dir = release("passes", None);
    let out = run(&dir.join("knobas-adapter.json"));
    let stdout = text(&out.stdout);
    assert!(out.status.success(), "{stdout}{}", text(&out.stderr));
    assert!(
        stdout.contains("wasm-fixture 0.1.0 on knobas:adapter@1.5.0 passes install's checks"),
        "{stdout}"
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn an_adapter_install_would_refuse_fails_naming_it_and_the_reason() {
    let dir = release("refused", Some(&"0".repeat(64)));
    let out = run(&dir.join("knobas-adapter.json"));
    let stderr = text(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{stderr}");
    assert!(
        stderr.contains("wasm-fixture 0.1.0 is refused: the artifact's SHA-256 is "),
        "{stderr}"
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_manifest_that_does_not_parse_fails_naming_its_path() {
    let dir = std::env::temp_dir().join(format!(
        "knobas-adapter-check-unparsed-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("knobas-adapter.json");
    std::fs::write(&path, "{}").unwrap();
    let out = run(&path);
    let stderr = text(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{stderr}");
    assert!(stderr.contains(&path.display().to_string()), "{stderr}");
    assert!(stderr.contains("not well formed"), "{stderr}");
    std::fs::remove_dir_all(dir).unwrap();
}

/// The local check runs a page's static checks (#2754): over the 1.10.0
/// fixture, whose custom role declares a page, it passes and names the page
/// it held to install's page rules.
#[test]
fn an_adapter_with_a_page_passes_and_the_page_it_checked_is_named() {
    let dir = release_of("page", None, &fixture_component(), "1.10.0");
    let out = run(&dir.join("knobas-adapter.json"));
    let stdout = text(&out.stdout);
    assert!(out.status.success(), "{stdout}{}", text(&out.stderr));
    assert!(
        stdout.contains(
            "page \"Survey desk\" of role wasm-fixture:survey-desk keeps the pages, expiry, \
             opens at and nav counts rules"
        ),
        "{stdout}"
    );
    std::fs::remove_dir_all(dir).unwrap();
}
