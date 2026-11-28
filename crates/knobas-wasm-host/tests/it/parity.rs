//! The parity guard (#2636, #2445): every method of `Source` and `Sink`
//! has a route to an external adapter, or the lists below say why not.
//!
//! The methods are read from the trait source in `knobas-source`, so a new
//! one fails here until it stands in exactly one of the three lists:
//!
//! - carried: `impl Source for WasmSource` overrides it, or, for a `Sink`
//!   method, the WIT `sink` import takes it (`impl sink::Host`) and the
//!   host's sync hands it to the engine's sink (`sink.<name>(`);
//! - open: a known gap, tracked by #2445. This list only shrinks: a new
//!   method never goes into it (`docs/contract.md` §10.8);
//! - excepted: does not cross, and the entry names the ADR that says why.

use std::collections::BTreeMap;

const SOURCE: Lists = Lists {
    carried: &[
        "descriptor",
        "test_connection",
        "sync",
        "write",
        "refresh",
        "reachable_transitions",
        "ticket_fields",
        "field_options",
        "view",
        "pipeline_settings",
        "older_runs",
        "run_chain",
        "run_log",
        "run_tests",
        "test_history",
        "run_artifacts",
        "artifact_preview",
        "translate_query",
        "download",
    ],
    open: &[
        "refresh_under",
        "undeclared_reason",
        "refused_writes",
        "refusal_standing",
        "read_secret",
        "passwords_write",
        "view_standing",
        "mirror_view",
        "mirror_listing_kind",
        "mirror_listing",
        "held_shape",
        "tree_shape",
        "read_tree",
        "tree_ask",
        "tree_view",
        "read_blob",
        "read_archive",
        "tip_branch",
        "view_at_tip",
        "file_bytes",
        "bytes_standing",
        "artifact_bytes",
        "attachment_bytes",
        "download_attachment",
    ],
    excepted: &[],
};

const SINK: Lists = Lists {
    carried: &["item", "walked"],
    open: &["walked_whole", "otp_key", "left_out"],
    excepted: &[],
};

const THE_LISTS: &str = "the three lists in crates/knobas-wasm-host/tests/it/parity.rs: \
     carried (WasmSource or the host's sink forwards it to the guest), \
     open (a known gap tracked by #2445; it only shrinks, a new method never goes into it), \
     excepted (does not cross; the entry names the ADR that says why). \
     Carry a new method across the WIT in the same PR, or record an exception in an ADR \
     and list it as excepted (docs/contract.md §10.8)";

struct Lists {
    carried: &'static [&'static str],
    open: &'static [&'static str],
    /// `(method, "ADR-NNNN")`.
    excepted: &'static [(&'static str, &'static str)],
}

/// The text of the item whose first line starts with `header` (followed by
/// no identifier character), up to the first line that is `}` alone:
/// rustfmt's shape for a top-level trait or impl.
fn block(src: &str, header: &str) -> Option<String> {
    let start = src.lines().position(|line| {
        line.strip_prefix(header)
            .is_some_and(|rest| !rest.starts_with(|c: char| c.is_alphanumeric() || c == '_'))
    })?;
    let lines: Vec<&str> = src.lines().skip(start).take_while(|l| *l != "}").collect();
    Some(lines.join("\n"))
}

/// The names of the functions declared at the block's first indent: a
/// trait's methods or an impl's, never a function inside a body.
fn fns(block: &str) -> Vec<String> {
    block
        .lines()
        .filter_map(|line| {
            let line = line.strip_prefix("    ")?;
            let mut rest = line;
            for word in ["pub ", "async ", "unsafe "] {
                rest = rest.strip_prefix(word).unwrap_or(rest);
            }
            let rest = rest.strip_prefix("fn ")?;
            let name: String = rest
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            (!name.is_empty()).then_some(name)
        })
        .collect()
}

/// Every breach of the rule for `which` (`Source` or `Sink`): `methods` are
/// the trait's, `forwarded` the ones the host carries, `adrs` the numbers
/// under `docs/adr/`.
fn check(
    which: &str,
    methods: &[String],
    forwarded: &[String],
    lists: &Lists,
    adrs: &[String],
) -> Vec<String> {
    let mut breaches = Vec::new();
    let mut listed: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let entries = (lists.carried.iter().map(|m| (*m, "carried")))
        .chain(lists.open.iter().map(|m| (*m, "open")))
        .chain(lists.excepted.iter().map(|(m, _)| (*m, "excepted")));
    for (method, list) in entries {
        listed.entry(method).or_default().push(list);
    }
    for method in methods {
        if !listed.contains_key(method.as_str()) {
            breaches.push(format!("`{which}::{method}` stands in none of {THE_LISTS}"));
        }
    }
    for (method, lists_in) in &listed {
        if lists_in.len() > 1 {
            breaches.push(format!(
                "`{which}::{method}` is listed more than once ({}); it stands in exactly one of {THE_LISTS}",
                lists_in.join(", ")
            ));
        }
        if !methods.iter().any(|m| m == method) {
            breaches.push(format!(
                "`{which}::{method}` is listed as {} but the trait has no such method; drop it from {THE_LISTS}",
                lists_in.join(", ")
            ));
            continue;
        }
        let carried = forwarded.iter().any(|m| m == method);
        match (lists_in[0], carried) {
            ("carried", false) => breaches.push(format!(
                "`{which}::{method}` is listed as carried but the host does not forward it to the guest; \
                 carry it or move it per {THE_LISTS}"
            )),
            ("open" | "excepted", true) => breaches.push(format!(
                "`{which}::{method}` is listed as {} but the host forwards it; move it to carried in {THE_LISTS}",
                lists_in[0]
            )),
            _ => {}
        }
    }
    for (method, adr) in lists.excepted {
        let number = adr
            .strip_prefix("ADR-")
            .filter(|n| n.len() == 4 && n.chars().all(|c| c.is_ascii_digit()));
        if !number.is_some_and(|n| adrs.iter().any(|a| a == n)) {
            breaches.push(format!(
                "`{which}::{method}` is excepted under {adr:?}, which names no ADR under docs/adr/; \
                 an excepted entry names the ADR (\"ADR-NNNN\") that says why, per {THE_LISTS}"
            ));
        }
    }
    breaches
}

fn read(path: &str) -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(path);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn found(src: &str, header: &str, file: &str) -> String {
    block(src, header).unwrap_or_else(|| panic!("`{header}` is no longer in {file}"))
}

fn adrs() -> Vec<String> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/adr");
    std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .filter_map(|entry| {
            let name = entry.ok()?.file_name().into_string().ok()?;
            Some(name.split('-').next()?.to_owned())
        })
        .collect()
}

#[test]
fn every_source_and_sink_method_reaches_an_external_adapter_or_is_listed() {
    let traits = read("../knobas-source/src/lib.rs");
    let host = read("src/source.rs");
    let source = fns(&found(&traits, "pub trait Source", "knobas-source"));
    let sink = fns(&found(&traits, "pub trait Sink", "knobas-source"));
    let wasm_source = found(&host, "impl Source for WasmSource", "src/source.rs");
    let sink_host = fns(&found(
        &host,
        "impl sink::Host for HostState",
        "src/source.rs",
    ));
    let sink_forwarded: Vec<String> = sink_host
        .into_iter()
        .filter(|m| wasm_source.contains(&format!("sink.{m}(")))
        .collect();
    let adrs = adrs();

    let mut breaches = check("Source", &source, &fns(&wasm_source), &SOURCE, &adrs);
    breaches.extend(check("Sink", &sink, &sink_forwarded, &SINK, &adrs));
    assert!(breaches.is_empty(), "\n{}\n", breaches.join("\n\n"));
}

// The guard itself, on a trait and a host written here.

const TRAIT: &str = "\
pub trait Source: Send + Sync {
    /// fn not_a_method(&self);
    fn descriptor(&self) -> u8;

    async fn sync(&self) -> u8 {
        fn inner() {}
        0
    }
}
";

fn methods() -> Vec<String> {
    fns(&block(TRAIT, "pub trait Source").expect("the trait"))
}

fn owned(names: &[&str]) -> Vec<String> {
    names.iter().map(|n| (*n).to_owned()).collect()
}

#[test]
fn the_reader_finds_a_traits_methods_and_nothing_in_their_docs_or_bodies() {
    assert_eq!(methods(), owned(&["descriptor", "sync"]));
    assert!(block(TRAIT, "pub trait Sour").is_none());
}

#[test]
fn a_method_in_no_list_fails_naming_it_and_the_three_lists() {
    let lists = Lists {
        carried: &["descriptor"],
        open: &[],
        excepted: &[],
    };
    let breaches = check("Source", &methods(), &owned(&["descriptor"]), &lists, &[]);
    assert_eq!(breaches.len(), 1, "{breaches:?}");
    for named in ["`Source::sync`", "carried (", "open (", "excepted ("] {
        assert!(breaches[0].contains(named), "{named} in {}", breaches[0]);
    }
}

#[test]
fn a_carried_method_the_host_does_not_forward_fails() {
    let lists = Lists {
        carried: &["descriptor", "sync"],
        open: &[],
        excepted: &[],
    };
    let breaches = check("Source", &methods(), &owned(&["descriptor"]), &lists, &[]);
    assert_eq!(breaches.len(), 1, "{breaches:?}");
    assert!(
        breaches[0]
            .contains("`Source::sync` is listed as carried but the host does not forward it")
    );
}

#[test]
fn an_open_method_the_host_forwards_fails() {
    let lists = Lists {
        carried: &["descriptor"],
        open: &["sync"],
        excepted: &[],
    };
    let breaches = check(
        "Source",
        &methods(),
        &owned(&["descriptor", "sync"]),
        &lists,
        &[],
    );
    assert_eq!(breaches.len(), 1, "{breaches:?}");
    assert!(breaches[0].contains("`Source::sync` is listed as open but the host forwards it"));
}

#[test]
fn a_method_listed_twice_fails() {
    let lists = Lists {
        carried: &["descriptor"],
        open: &["sync", "sync"],
        excepted: &[],
    };
    let breaches = check("Source", &methods(), &owned(&["descriptor"]), &lists, &[]);
    assert_eq!(breaches.len(), 1, "{breaches:?}");
    assert!(breaches[0].contains("`Source::sync` is listed more than once (open, open)"));
}

#[test]
fn a_listed_name_the_trait_no_longer_has_fails() {
    let lists = Lists {
        carried: &["descriptor"],
        open: &["sync", "gone"],
        excepted: &[],
    };
    let breaches = check("Source", &methods(), &owned(&["descriptor"]), &lists, &[]);
    assert_eq!(breaches.len(), 1, "{breaches:?}");
    assert!(
        breaches[0].contains("`Source::gone` is listed as open but the trait has no such method")
    );
}

#[test]
fn an_excepted_entry_without_an_adr_number_fails() {
    let adrs = owned(&["0028"]);
    for adr in ["", "ADR-28", "ADR-0099", "see ADR-0028"] {
        let excepted: &'static [(&'static str, &'static str)] =
            Box::leak(Box::new([("sync", adr)]));
        let lists = Lists {
            carried: &["descriptor"],
            open: &[],
            excepted,
        };
        let breaches = check("Source", &methods(), &owned(&["descriptor"]), &lists, &adrs);
        assert_eq!(breaches.len(), 1, "{adr:?}: {breaches:?}");
        assert!(
            breaches[0].contains("`Source::sync` is excepted under"),
            "{}",
            breaches[0]
        );
    }
    let lists = Lists {
        carried: &["descriptor"],
        open: &[],
        excepted: &[("sync", "ADR-0028")],
    };
    assert!(check("Source", &methods(), &owned(&["descriptor"]), &lists, &adrs).is_empty());
}
