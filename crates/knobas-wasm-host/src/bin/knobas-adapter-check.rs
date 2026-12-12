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
//!
//! `knobas-adapter-check <knobas-adapter.json> --views <instance.json>` does
//! that, then builds the adapter on the instance the file describes and
//! reads its pages as the battery's view clauses do (spec #2870, Björn's
//! ruling of 2026-12-12): `knobas_source::contract::walk_page_views`, the
//! battery's own walk, with no sync, so no item's address. It holds each view
//! it reads to the view clauses (33, 35 to 39, 41 and 43 to 46: a form's
//! shape among them). Exit 0 with a line for each address it read; exit 1
//! with every fault, each naming the clause and the address, where a view
//! breaks one or a read fails, an instance it can't reach included, and
//! exit 1 where it read no view at all.

use std::path::Path;
use std::process::ExitCode;

use knobas_source::instance::{Account, SourceInstance};
use knobas_source::{AuthMethod, Source};
use knobas_wasm_host::WasmAdapter;
use knobas_wasm_host::manifest::{self, Manifest, Refusal};

const USAGE: &str = "usage: knobas-adapter-check <knobas-adapter.json> [--views <instance.json>]";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (path, views) = match args.as_slice() {
        [path] => (path, None),
        [path, flag, instance] if flag == "--views" => (path, Some(Path::new(instance))),
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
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
    let kind = manifest.adapter_kind.clone();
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
            match views {
                Some(instance) => read_views(&name, &kind, &checked.adapter, instance),
                None => ExitCode::SUCCESS,
            }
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

/// An instance of the adapter, as `--views` reads it from a JSON file: what
/// the sources view stores for one, its secret beside it. Only `base_url` is
/// needed; `config` is the adapter's own, shaped by its `config_schema`.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Instance {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    display_name: Option<String>,
    base_url: String,
    #[serde(default)]
    auth: Option<AuthMethod>,
    #[serde(default)]
    secret: Option<String>,
    #[serde(default)]
    account: Option<Account>,
    #[serde(default)]
    config: Option<serde_json::Value>,
}

/// Build `adapter`, `name` of kind `kind`, on the instance the file at
/// `path` describes, and hold every view a walk of its pages reads to the
/// view clauses.
fn read_views(name: &str, kind: &str, adapter: &WasmAdapter, path: &Path) -> ExitCode {
    let instance = match std::fs::read_to_string(path)
        .map_err(|e| e.to_string())
        .and_then(|text| serde_json::from_str::<Instance>(&text).map_err(|e| e.to_string()))
    {
        Ok(instance) => instance,
        Err(reason) => {
            eprintln!("knobas-adapter-check: {}: {reason}", path.display());
            return ExitCode::FAILURE;
        }
    };
    let instance = SourceInstance {
        id: instance.id.unwrap_or_else(|| kind.to_owned()),
        kind: kind.to_owned(),
        display_name: instance.display_name.unwrap_or_else(|| kind.to_owned()),
        base_url: instance.base_url,
        auth: instance.auth,
        secret: instance.secret,
        account: instance.account,
        config: instance.config.unwrap_or_else(|| serde_json::json!({})),
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime for the reads");
    let walk = runtime.block_on(async {
        let source: Box<dyn Source> = adapter.build(instance)?;
        let descriptor = source.descriptor();
        Ok::<_, knobas_source::SourceError>(
            knobas_source::contract::walk_page_views(&*source, &descriptor, &[]).await,
        )
    });
    let walk = match walk {
        Ok(walk) => walk,
        Err(error) => {
            eprintln!(
                "knobas-adapter-check: {name} does not build on the instance in {}: {error}",
                path.display()
            );
            return ExitCode::FAILURE;
        }
    };
    for address in &walk.read {
        let at = format!("page_view of {address:?}:");
        if !walk.faults.iter().any(|fault| fault.starts_with(&at)) {
            println!("view of {address:?} keeps the view clauses");
        }
    }
    // A walk that read no view held none: asked to read views, it does not
    // pass on nothing (an adapter with no page, or none that answers one).
    if walk.read.is_empty() && walk.faults.is_empty() {
        eprintln!(
            "knobas-adapter-check: {name} answered no view to hold: its descriptor declares no page, or no address the walk opened draws one"
        );
        return ExitCode::FAILURE;
    }
    if walk.faults.is_empty() {
        let read = walk.read.len();
        let addresses = if read == 1 { "address" } else { "addresses" };
        println!("{name}'s views keep the view clauses on {read} {addresses} it read");
        return ExitCode::SUCCESS;
    }
    eprintln!(
        "knobas-adapter-check: {name}'s views break the view clauses, {} times:",
        walk.faults.len()
    );
    for fault in &walk.faults {
        eprintln!("  {fault}");
    }
    ExitCode::FAILURE
}
