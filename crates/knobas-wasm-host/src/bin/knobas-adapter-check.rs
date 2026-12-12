//! `knobas-adapter-check <knobas-adapter.json>`: a release's manifest and the
//! artifact beside it, held to install's static checks under this host
//! (#2651). It calls [`manifest::check`], the function install calls, and no
//! copy of it, so a rule install gains is a rule this holds.
//!
//! CI runs it over the XWiki adapter at a pinned ref
//! (`scripts/xwiki-adapter-check.sh`), so a host change that would refuse a
//! real adapter fails before a release does. An author can run it over their
//! own build too.
//!
//! Exit 0 with one line naming the adapter when install would take it, a line
//! for each page a custom role declares, which install's page rules held
//! (#2754), and a line for each kind a write is followed on, with the end it
//! is followed to, its resting states or a run's finish (#2805), and a line
//! for each source action sent directly, a check or a write (#2877); exit 1 naming the adapter (or the
//! manifest's path, before the manifest is read) and install's reason when it
//! would refuse, then, when the descriptor breaks a static rule install did
//! not name, every rule it breaks in install's words; exit 2 on a wrong call.

use std::path::Path;
use std::process::ExitCode;

use knobas_wasm_host::WasmAdapter;
use knobas_wasm_host::manifest::{self, Manifest, Refusal};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [path] = args.as_slice() else {
        eprintln!("usage: knobas-adapter-check <knobas-adapter.json>");
        return ExitCode::from(2);
    };
    let path = Path::new(path);
    let manifest = match read(path) {
        Ok(manifest) => manifest,
        Err(reason) => {
            eprintln!("knobas-adapter-check: {}: {reason}", path.display());
            return ExitCode::FAILURE;
        }
    };
    let name = format!("{} {}", manifest.adapter_kind, manifest.adapter_version);
    let interface = manifest.interface_version.clone();
    let artifact = match std::fs::read(path.with_file_name(&manifest.artifact.file)) {
        Ok(artifact) => artifact,
        Err(error) => {
            let file = manifest.artifact.file.clone();
            let refusal = Refusal::ArtifactUnreadable { file, error };
            eprintln!("knobas-adapter-check: {name} is refused: {refusal}");
            return ExitCode::FAILURE;
        }
    };
    match manifest::check(manifest, artifact.clone()) {
        Ok(checked) => {
            println!("{name} on knobas:adapter@{interface} passes install's checks");
            for claim in &checked.adapter.template().roles {
                if let Some(page) = &claim.page {
                    println!(
                        "page {:?} of role {} keeps the pages, expiry, opens at and nav counts rules",
                        page.name, claim.role
                    );
                }
            }
            for line in manifest::followed_kinds(&checked.adapter.template()) {
                println!("{line}");
            }
            for line in manifest::direct_lines(&checked.adapter.template()) {
                println!("{line}");
            }
            ExitCode::SUCCESS
        }
        Err(refusal) => {
            let said = refusal.to_string();
            eprintln!("knobas-adapter-check: {name} is refused: {said}");
            // Every static rule the descriptor breaks, as install would name
            // each, whatever install refused first: a role claim or the hash
            // refused before the rules would otherwise hide them.
            if let Ok(adapter) = WasmAdapter::from_bytes(&artifact) {
                let faults = manifest::descriptor_faults(&adapter.template());
                if faults.iter().any(|fault| *fault != said) {
                    eprintln!("knobas-adapter-check: every rule it breaks:");
                    for fault in faults {
                        eprintln!("  {fault}");
                    }
                }
            }
            ExitCode::FAILURE
        }
    }
}

fn read(path: &Path) -> Result<Manifest, String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    Manifest::parse(&text).map_err(|e| e.to_string())
}
