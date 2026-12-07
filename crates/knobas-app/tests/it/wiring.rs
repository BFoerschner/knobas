//! What `run()` wires up: the command handler list, and the one plugin.
//!
//! Both live in files nothing else references, and both fail **at run time**
//! with no compile-time signal: a command missing from `generate_handler!` is
//! simply not there when the frontend calls it, and a permission missing from
//! `capabilities/default.json` denies a plugin command that exists.
//!
//! ## What the window is permitted to do -- `capabilities/default.json`
//!
//!
//! Tauri reads that file at build time and denies anything it does not name,
//! at **run time**, with no compile-time signal at all: an app whose capability
//! file lost a permission builds, lints and tests green, and *Open in browser*
//! silently stops working in the packaged build. There is nothing else in the
//! tree that references these identifiers, so this is the only thing standing
//! between an edit and that outcome.
//!
//! # What this proves, and what it does not
//!
//! It proves the file **grants what the frontend calls and nothing more**. It
//! does *not* prove Tauri enforces the scope -- that is Tauri's own code, it
//! runs in a real window, and the honest check for it is the bundled build
//! recorded in this task's PR body. The frontend's own refusal
//! (`app/src/lib/shell/open-external.ts`) is tested separately, and the two are
//! deliberately independent: this one holds if a future caller forgets the
//! helper, that one gives a person a message they can act on.

use serde_json::Value;

fn capability() -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("capabilities/default.json");
    let text = std::fs::read_to_string(&path).expect("capabilities/default.json is readable");
    serde_json::from_str(&text).expect("capabilities/default.json is valid JSON")
}

/// The permission `openUrl` needs, scoped to the two schemes the app allows.
#[test]
fn the_window_may_open_http_urls_and_only_http_urls() {
    let capability = capability();
    let permissions = capability["permissions"]
        .as_array()
        .expect("permissions is a list");

    let opener = permissions
        .iter()
        .find(|entry| entry["identifier"] == "opener:allow-open-url")
        .unwrap_or_else(|| {
            panic!(
                "`opener:allow-open-url` is not granted, so every `openUrl` call is denied at \
                 run time -- with no build or test failure anywhere. Entries: {permissions:?}"
            )
        });

    let allowed: Vec<&str> = opener["allow"]
        .as_array()
        .expect("the grant carries a scope")
        .iter()
        .filter_map(|entry| entry["url"].as_str())
        .collect();
    assert_eq!(
        allowed,
        vec!["http://*", "https://*"],
        "the opener scope is the second wall behind `openExternal`'s scheme check"
    );
}

/// *Show logs* (#747) may open the log folder, and nothing else on disk.
///
/// The log folder is one for both profiles (`app_log_dir`). *Open the backup
/// folder* held a grant here for each profile's `backups` folder (#1471) until
/// #1704 made it a command: the one main window got both whichever profile
/// ran it, so a demo window could open the real profile's archives (P13).
#[test]
fn the_window_may_open_the_log_folder_and_no_other_path() {
    let capability = capability();
    let opener = capability["permissions"]
        .as_array()
        .expect("permissions is a list")
        .iter()
        .find(|entry| entry["identifier"] == "opener:allow-open-path")
        .expect("`opener:allow-open-path` is not granted, so Show logs is denied at run time");
    let allowed: Vec<&str> = opener["allow"]
        .as_array()
        .expect("the grant carries a scope")
        .iter()
        .filter_map(|entry| entry["path"].as_str())
        .collect();
    assert_eq!(
        allowed,
        vec!["$APPLOG"],
        "a backup folder is opened by `open_backup_folder`, for the running profile only"
    );
}

/// `opener:default` is deliberately *not* used.
///
/// It bundles `allow-reveal-item-in-dir` -- a file-manager call knobas never
/// makes -- and `allow-default-urls`, which adds `mailto:` and `tel:` to what
/// an adapter's `web_url` could reach. Both are grants nothing asked for, and
/// the shortest way to acquire them is somebody "simplifying" this file.
#[test]
fn no_grant_reaches_further_than_the_app_does() {
    let capability = capability();
    let permissions = capability["permissions"]
        .as_array()
        .expect("permissions is a list");

    let granted: Vec<String> = permissions
        .iter()
        .map(|entry| match entry {
            Value::String(identifier) => identifier.clone(),
            other => other["identifier"].as_str().unwrap_or_default().to_owned(),
        })
        .collect();

    assert_eq!(
        granted,
        vec![
            "core:default",
            // The window's zoom (`zoom.svelte.ts`, 2026-11-16): `core:default`
            // grants no write to the webview's zoom.
            "core:webview:allow-set-webview-zoom",
            "opener:allow-open-url",
            "opener:allow-open-path",
            "notification:allow-is-permission-granted",
            "notification:allow-request-permission",
            // *Try it on*'s native picker (#2562): the open dialog only, never
            // `dialog:default` (save dialogs, message boxes). The path it
            // answers is read by knobas's `try_*` commands, not by a grant.
            "dialog:allow-open",
        ],
        "a permission was added or widened -- every entry here is a door the \
         webview can open, and `opener:default` in particular also grants \
         `reveal-item-in-dir` and `mailto:`/`tel:`, while `notification:default` \
         grants sixteen permissions where knobas makes two calls"
    );
}

/// Rust source with its comments removed, string literals intact.
///
/// The file this scans documents the plugin in prose right next to the call,
/// so a raw-text scan would be satisfied by the documentation rather than by
/// the code -- which is how a lint stops catching things.
fn strip_comments(source: &str) -> String {
    let mut out = String::with_capacity(source.len());
    let mut chars = source.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                out.push(c);
                while let Some(s) = chars.next() {
                    out.push(s);
                    match s {
                        '\\' => {
                            if let Some(escaped) = chars.next() {
                                out.push(escaped);
                            }
                        }
                        '"' => break,
                        _ => {}
                    }
                }
            }
            '/' if chars.peek() == Some(&'/') => {
                for s in chars.by_ref() {
                    if s == '\n' {
                        out.push('\n');
                        break;
                    }
                }
            }
            '/' if chars.peek() == Some(&'*') => {
                chars.next();
                let mut depth = 1_usize;
                let mut previous = '\0';
                for s in chars.by_ref() {
                    match (previous, s) {
                        ('/', '*') => depth += 1,
                        ('*', '/') => {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                        }
                        _ => {}
                    }
                    previous = s;
                }
                out.push(' ');
            }
            _ => out.push(c),
        }
    }
    out
}

// ---------------------------------------------------------------------------
// The handler list.
// ---------------------------------------------------------------------------

/// Every `#[tauri::command]` in `src/commands/**` is in `run()`'s handler list.
///
/// # Why this is a scan, and what the compiler already covers
///
/// The two directions are not symmetric:
///
/// * **Registered but not a command** is a *compile* error. `generate_handler!`
///   expands each identifier into a path it has to resolve to a command, so a
///   name that is not one fails to build. Nothing is needed for that direction.
/// * **A command that is not registered** is nothing at all. It builds, it
///   lints, `tests/it/ipc.rs` still dispatches it -- because that file builds its
///   own `generate_handler!` list, which is a *copy* -- and the frontend's
///   `invoke` fails at run time with "command not found". A mutation run said
///   so: deleting `commands::entity::list_entities` from `run()` left the whole
///   suite green.
///
/// So this reads the source, with comments stripped so a doc comment naming a
/// command cannot stand in for registering it. It proves the name is in the
/// list; it does not prove the list is the one `Builder::invoke_handler` is
/// given, which is one line away in the same function.
#[test]
fn every_command_is_in_the_handler_list() {
    let registered = handler_list();
    assert!(
        registered.len() >= 8,
        "the handler list was not parsed -- it holds {} names",
        registered.len()
    );

    let mut missing = Vec::new();
    for (module, command) in declared_commands() {
        let path = format!("commands::{module}::{command}");
        if !registered.contains(&path) {
            missing.push(path);
        }
    }
    missing.sort();
    assert_eq!(
        missing,
        Vec::<String>::new(),
        "these commands exist and are never registered, so the frontend's \
         `invoke` fails at run time with \"command not found\" and nothing else \
         in the tree notices. Registered: {registered:?}"
    );
}

/// The identifiers inside `run()`'s `tauri::generate_handler![..]`.
fn handler_list() -> Vec<String> {
    let code = strip_comments(include_str!("../../src/lib.rs"));
    let start = code
        .find("generate_handler![")
        .expect("run() builds a handler list");
    let rest = &code[start + "generate_handler![".len()..];
    let end = rest.find(']').expect("the handler list is closed");
    rest[..end]
        .split(',')
        .map(|entry| entry.trim().to_owned())
        .filter(|entry| !entry.is_empty())
        .collect()
}

/// Every `#[tauri::command]` in `src/commands/**`, as `(module, function)`.
fn declared_commands() -> Vec<(String, String)> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/commands");
    let mut found = Vec::new();

    for (module, path) in command_files(&dir) {
        let code = strip_comments(&std::fs::read_to_string(&path).expect("a command module"));
        let mut rest = code.as_str();
        while let Some(at) = rest.find("#[tauri::command]") {
            rest = &rest[at + "#[tauri::command]".len()..];
            let name = rest
                .split("fn ")
                .nth(1)
                .and_then(|after| after.split(['(', '<', ' ']).next())
                .expect("a command declares a function after its attribute")
                .to_owned();
            found.push((module.clone(), name));
        }
    }

    assert!(
        found.len() >= 8,
        "no commands were found at all, so this test proves nothing"
    );
    // A module that is a directory (`commands/entity/`, #1316) is walked too:
    // skipping it would leave this test green over a hundred commands.
    assert!(
        found
            .iter()
            .any(|(module, command)| module == "entity" && command == "list_entities"),
        "the walk did not reach `commands/entity/`, so its commands go unchecked"
    );
    found
}

/// Every command file under `src/commands`, with the module that addresses
/// its commands: `x.rs` is module `x`, and every file of a directory module
/// `x/` (its `mod.rs` included) is module `x` too, because the directory's
/// root re-exports its commands at `commands::x::` (#1316). The top-level
/// `mod.rs` declares no commands and is skipped.
fn command_files(dir: &std::path::Path) -> Vec<(String, std::path::PathBuf)> {
    let rust = |path: &std::path::Path| path.extension().is_some_and(|extension| extension == "rs");
    let mut files = Vec::new();
    for entry in std::fs::read_dir(dir).expect("src/commands is readable") {
        let path = entry.expect("a directory entry").path();
        let module = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .expect("a module name")
            .to_owned();
        if path.is_dir() {
            for inner in std::fs::read_dir(&path).expect("a command module directory is readable") {
                let inner = inner.expect("a directory entry").path();
                if rust(&inner) {
                    files.push((module.clone(), inner));
                }
            }
        } else if rust(&path) && module != "mod" {
            files.push((module, path));
        }
    }
    files
}

/// The **capture window's** capability, and its whole content.
///
/// A second capability file (#503), for a window `default.json` does not cover:
/// `default` is scoped to `["main"]`, so without this the capture window has no
/// permission at all and cannot shut itself -- which is a decorationless window
/// with no way out. One permission, and the list is asserted whole for
/// `no_grant_reaches_further_than_the_app_does`' reason: every entry is a door,
/// and a window that draws over other applications is the last one to widen by
/// accident.
///
/// **No `global-shortcut:*` grant, here or in `default`.** The plugin is driven
/// from Rust and the webview never calls it; a capability that granted
/// `global-shortcut:allow-register` would be a webview able to take a key
/// combination away from the whole machine.
#[test]
fn the_capture_window_may_close_itself_and_nothing_more() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("capabilities/capture.json");
    let text = std::fs::read_to_string(&path).expect("capabilities/capture.json is readable");
    let capability: Value =
        serde_json::from_str(&text).expect("capabilities/capture.json is valid JSON");

    assert_eq!(
        capability["windows"].as_array().map(Vec::as_slice),
        Some([Value::String(knobas_app::capture::WINDOW_LABEL.to_owned())].as_slice()),
        "the capture capability names a window that is not the one \
         `knobas_app::capture::WINDOW_LABEL` builds, so it grants nothing to \
         anything"
    );
    assert_eq!(
        capability["permissions"].as_array().map(Vec::as_slice),
        Some([Value::String("core:window:allow-close".to_owned())].as_slice()),
        "the capture window's permissions changed; it draws one text area over \
         other applications and everything else it does is one of knobas' own \
         commands, which need no grant"
    );

    let both = format!(
        "{text}{}",
        std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("capabilities/default.json")
        )
        .expect("capabilities/default.json is readable")
    );
    assert!(
        !both.contains("\"global-shortcut:"),
        "a capability grants the global-shortcut plugin to a webview. The \
         shortcut is registered from Rust (`knobas_app::capture`); a window \
         that could register one could take any key from any application"
    );
}
