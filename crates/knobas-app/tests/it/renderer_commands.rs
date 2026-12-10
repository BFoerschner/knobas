//! User command renderers (#2262, spec #2234 step 5, ADR-0033) at the IPC
//! seam: saved to a real `knobas.setting`, then run by id the way
//! `run_renderer` runs them, the real programs on this machine.

use knobas_app::renderers::{
    self, CommandOutput, RenderContent, RenderRun, RendererInput, UserRendererDraft,
};
use sqlx::PgPool;

async fn scratch(name: &str) -> PgPool {
    knobas_db::test_util::scratch_database(name)
        .await
        .pool(4)
        .await
        .expect("a pool onto this test's own database")
}

fn draft(name: &str, command: &str, output: CommandOutput) -> UserRendererDraft {
    UserRendererDraft {
        id: None,
        name: name.to_owned(),
        command: command.to_owned(),
        patterns: vec!["*.puml".to_owned()],
        fences: vec!["PlantUML".to_owned()],
        input: RendererInput::Text,
        output,
        timeout_secs: None,
        diff: false,
    }
}

fn text(content: &str) -> RenderContent {
    RenderContent::Text {
        text: content.to_owned(),
    }
}

/// A command with an unclosed quote, or none at all, is refused by name.
#[tokio::test]
async fn a_command_that_cannot_run_is_refused_on_save() {
    let pool = scratch("renderer_commands_refused").await;
    let error = renderers::save(&pool, &[draft("Bad", "cat 'x", CommandOutput::Html)])
        .await
        .unwrap_err();
    assert!(error.message.contains("Bad"), "{}", error.message);
    let error = renderers::save(&pool, &[draft("Empty", "   ", CommandOutput::Html)])
        .await
        .unwrap_err();
    assert!(error.message.contains("Empty"), "{}", error.message);
}

/// `cat` with HTML output hands back exactly what went in on stdin, the
/// `<script>` too: sanitizing is the frame's job, not the command's.
#[tokio::test]
async fn cat_hands_back_its_stdin_as_html() {
    let pool = scratch("renderer_commands_cat").await;
    let saved = renderers::save(&pool, &[draft("Cat", "cat", CommandOutput::Html)])
        .await
        .unwrap();
    let html = "<p>hello</p><script>parent.document.title = 'owned'</script>";

    let run = renderers::run(&pool, &saved[0].id, text(html))
        .await
        .unwrap();

    assert_eq!(
        run,
        RenderRun::Drawn {
            output: CommandOutput::Html,
            body: html.to_owned()
        }
    );
}

/// The command is an argument vector with no shell: `;`, `|`, `$HOME` and a
/// backtick reach `printf` as literal text. Through `sh -c` the `;` would
/// end the command and `$HOME` would be the home directory.
#[tokio::test]
async fn the_command_is_never_passed_through_a_shell() {
    let pool = scratch("renderer_commands_no_shell").await;
    let saved = renderers::save(
        &pool,
        &[draft(
            "Meta",
            "printf %s a;echo|b $HOME `id`",
            CommandOutput::Html,
        )],
    )
    .await
    .unwrap();

    let run = renderers::run(&pool, &saved[0].id, text("")).await.unwrap();

    assert_eq!(
        run,
        RenderRun::Drawn {
            output: CommandOutput::Html,
            body: "a;echo|b$HOME`id`".to_owned()
        }
    );
}

fn mapped(pattern: &str, renderer: &str) -> renderers::RendererDefault {
    renderers::RendererDefault {
        pattern: pattern.to_owned(),
        renderer: renderer.to_owned(),
        pipeline: None,
        scope: None,
    }
}

/// The default renderer per file pattern (#2263) is a `knobas.setting` row:
/// a new pool onto the same database (the app started again) reads back what
/// was saved, trimmed and in order.
#[tokio::test]
async fn renderer_defaults_read_back_from_a_new_pool() {
    let db = knobas_db::test_util::scratch_database("renderer_defaults_round_trip").await;
    let pool = db.pool(4).await.expect("a pool");
    assert!(renderers::defaults(&pool).await.unwrap().is_empty());

    let saved = renderers::save_defaults(
        &pool,
        &[
            mapped(" *.md ", "source"),
            mapped("docs/*.mmd", "command:mmdc"),
        ],
    )
    .await
    .unwrap();
    assert_eq!(
        saved,
        [
            mapped("*.md", "source"),
            mapped("docs/*.mmd", "command:mmdc")
        ]
    );
    pool.close().await;

    let again = db.pool(4).await.expect("a second pool");
    assert_eq!(renderers::defaults(&again).await.unwrap(), saved);
}

/// A row with no pattern or no renderer, or a pattern mapped twice (globs
/// match without regard to case), is refused by its pattern.
#[tokio::test]
async fn a_default_without_a_pattern_or_mapped_twice_is_refused() {
    let pool = scratch("renderer_defaults_refused").await;
    let error = renderers::save_defaults(&pool, &[mapped("  ", "source")])
        .await
        .unwrap_err();
    assert!(
        error.message.contains("no file pattern"),
        "{}",
        error.message
    );
    let error = renderers::save_defaults(&pool, &[mapped("*.md", " ")])
        .await
        .unwrap_err();
    assert!(error.message.contains("*.md"), "{}", error.message);
    let error = renderers::save_defaults(
        &pool,
        &[mapped("*.md", "source"), mapped("*.MD", "markdown")],
    )
    .await
    .unwrap_err();
    assert!(error.message.contains("*.MD"), "{}", error.message);
    assert!(
        renderers::defaults(&pool).await.unwrap().is_empty(),
        "nothing was stored"
    );
}

/// A pipeline default scoped to the adapter page it was saved on (spec
/// #2838, #2850) is saved and read back with its scope, beside an unscoped
/// row of the same pattern; a row stored before the scope existed still reads,
/// as unscoped; and one pattern twice in one scope is refused.
#[tokio::test]
async fn a_scoped_default_reads_back_with_its_page_and_an_old_row_reads_unscoped() {
    let pool = scratch("renderer_defaults_scoped").await;
    knobas_app::settings::write_value(
        &pool,
        renderers::DEFAULTS_KEY,
        &serde_json::json!([{ "pattern": "*.json", "renderer": "json" }]),
    )
    .await
    .unwrap();
    assert_eq!(
        renderers::defaults(&pool).await.unwrap(),
        [mapped("*.json", "json")]
    );

    let scoped = |pattern: &str, scope: &str| renderers::RendererDefault {
        pipeline: Some("unwrap".to_owned()),
        scope: Some(scope.to_owned()),
        ..mapped(pattern, "")
    };
    let list = [
        mapped("*.json", "json"),
        scoped("Discharge/desadvOut.idoc", " wasm-fixture:survey-desk "),
        scoped("*.json", "wasm-fixture:survey-desk"),
    ];
    let saved = renderers::save_defaults(&pool, &list).await.unwrap();
    assert_eq!(
        saved,
        [
            mapped("*.json", "json"),
            scoped("Discharge/desadvOut.idoc", "wasm-fixture:survey-desk"),
            scoped("*.json", "wasm-fixture:survey-desk"),
        ]
    );
    assert_eq!(renderers::defaults(&pool).await.unwrap(), saved);
    let stored: serde_json::Value =
        sqlx::query_scalar("select value from knobas.setting where key = $1")
            .bind(renderers::DEFAULTS_KEY)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        (stored[0].get("scope"), &stored[1]["scope"]),
        (None, &serde_json::json!("wasm-fixture:survey-desk")),
        "an unscoped row is stored as before: {stored}"
    );

    let error = renderers::save_defaults(
        &pool,
        &[
            scoped("*.json", "wasm-fixture:survey-desk"),
            scoped("*.JSON", "wasm-fixture:survey-desk"),
        ],
    )
    .await
    .unwrap_err();
    assert!(error.message.contains("*.JSON"), "{}", error.message);
}
