//! Ticket views (#812) through the bodies of their three commands,
//! `ticket_views`, `save_ticket_view` and `delete_ticket_view`, over the
//! embedded PostgreSQL with Jira tickets stored as the adapter stores them.
//!
//! This file's database is its own (#572), but its tests share it: each one
//! uses a project key and view names nothing else holds, and reads back only
//! the views it saved.

use knobas_app::IpcErrorCode;
use knobas_app::commands::entity::mini_board_inner;
use knobas_app::sources::Registry;
use knobas_app::ticket_views::{self, TicketViewDraft, TicketViewRow};

async fn pool() -> sqlx::PgPool {
    let pool = knobas_db::test_util::test_pool().await;
    knobas_db::migrate::run(&pool).await.unwrap();
    sqlx::query(
        "insert into knobas.source_config (id, kind, display_name, base_url, auth_kind, config)
         values ('jira', 'jira', 'Jira', 'http://x', 'Pat', '{\"username\": \"mara.lindqvist\"}')
         on conflict (id) do update set kind = excluded.kind, enabled = true,
                                         config = excluded.config",
    )
    .execute(&pool)
    .await
    .unwrap();
    pool
}

/// A project key nothing else in this database holds: letters only.
fn project() -> String {
    let hex = uuid::Uuid::new_v4().simple().to_string();
    let letters: String = hex[..10]
        .chars()
        .map(|c| char::from(b'A' + u8::try_from(c.to_digit(16).unwrap()).unwrap()))
        .collect();
    format!("V{letters}")
}

/// One issue in `status`, stored the way the Jira adapter stores it.
async fn issue(pool: &sqlx::PgPool, key: &str, status: &str, summary: &str) {
    let project = key.split('-').next().unwrap();
    let payload = serde_json::json!({
        "key": key,
        "fields": {
            "summary": summary,
            "status": { "name": status },
            "issuetype": { "name": "Story" },
            "project": { "key": project, "name": "Payments" },
        },
    });
    let id = format!("jira:{key}");
    sqlx::query("insert into knobas.entity (id, kind, title) values ($1,'ticket',$2)")
        .bind(&id)
        .bind(summary)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "insert into sync.item (entity_id, source_id, kind, title, body_text, payload,
                                item_updated_at)
         values ($1,'jira','ticket',$2,$2,$3, now())",
    )
    .bind(&id)
    .bind(summary)
    .bind(payload)
    .execute(pool)
    .await
    .unwrap();
}

fn draft(name: &str, query: &str) -> TicketViewDraft {
    TicketViewDraft {
        id: None,
        name: name.to_owned(),
        group: "Team".to_owned(),
        position: None,
        query: query.to_owned(),
        layout: "board".to_owned(),
        columns: Vec::new(),
        lanes: "none".to_owned(),
        card_fields: vec!["type".to_owned(), "signals".to_owned()],
        list_columns: vec!["key".to_owned(), "summary".to_owned(), "status".to_owned()],
        list_sort: None,
        show_all: false,
        saved_view: None,
    }
}

/// The rows `ticket_views` answers for these ids, in its order.
async fn listed(pool: &sqlx::PgPool, ids: &[&str]) -> Vec<TicketViewRow> {
    ticket_views::list(pool, &Registry::for_process(), None)
        .await
        .expect("ticket_views")
        .into_iter()
        .filter(|row| ids.contains(&row.view.id.as_str()))
        .collect()
}

/// A view's count is the number of tickets its board draws: the same text
/// through `mini_board`, summed over the columns.
#[tokio::test]
async fn a_views_count_is_the_tickets_its_board_draws() {
    let pool = pool().await;
    let p = project();
    issue(&pool, &format!("{p}-1"), "To Do", "Retry failed payouts").await;
    issue(&pool, &format!("{p}-2"), "In Progress", "Retry the ledger").await;
    issue(&pool, &format!("{p}-3"), "Done", "Payout report").await;
    let text = format!("project:{p} retry");

    let saved = ticket_views::save(&pool, draft(&format!("Retries {p}"), &text))
        .await
        .expect("save");
    let rows = listed(&pool, &[&saved.id]).await;
    let board = mini_board_inner(
        &pool,
        &knobas_app::sources::Registry::for_process(),
        None,
        None,
        None,
        None,
        Some(&text),
    )
    .await
    .expect("mini_board");
    let drawn: u32 = board.columns.iter().map(|column| column.total).sum();

    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].count, Some(2), "{rows:?}");
    assert_eq!(rows[0].count, Some(u64::from(drawn)));
    assert_eq!(rows[0].unreadable, None);
}

/// A text the grammar cannot read is listed as that text, with the part it
/// could not read and no count; and reading it rewrites nothing.
#[tokio::test]
async fn an_unreadable_text_is_listed_as_text_and_reading_rewrites_nothing() {
    let pool = pool().await;
    let p = project();
    issue(&pool, &format!("{p}-1"), "To Do", "Retry failed payouts").await;
    let text = format!("project:{p} sprint:next  retry");
    let saved = ticket_views::save(&pool, draft(&format!("Next sprint {p}"), &text))
        .await
        .expect("a text the grammar cannot read still saves");

    for _ in 0..2 {
        let rows = listed(&pool, &[&saved.id]).await;
        assert_eq!(rows[0].count, None);
        assert_eq!(rows[0].unreadable.as_deref(), Some("sprint:next"));
        assert_eq!(rows[0].view.query, text);
    }
    let stored: String = sqlx::query_scalar("select query from knobas.ticket_view where id = $1")
        .bind(&saved.id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(stored, text);
}

/// A display word the Tickets screen does not know is `invalid`, and nothing
/// is written.
#[tokio::test]
async fn a_word_the_screen_does_not_know_is_refused() {
    let pool = pool().await;
    let p = project();
    let error = ticket_views::save(
        &pool,
        TicketViewDraft {
            lanes: "who".to_owned(),
            ..draft(&format!("{p} lanes"), "")
        },
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, IpcErrorCode::Invalid);
    let written: i64 =
        sqlx::query_scalar("select count(*) from knobas.ticket_view where name = $1")
            .bind(format!("{p} lanes"))
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(written, 0);
}

/// **A view whose text is a key typed with no separator counts the key**
/// (ux26): `vabc2` for `VABC-2`, with the launcher's picker as the command
/// hands it, counts what the view's board draws with the same picker. With
/// no picker no key is read, as before.
#[tokio::test]
async fn a_views_text_typed_as_a_key_with_no_separator_counts_what_its_board_draws() {
    let pool = pool().await;
    let p = project();
    issue(&pool, &format!("{p}-1"), "To Do", "Retry failed payouts").await;
    issue(&pool, &format!("{p}-2"), "In Progress", "Retry the ledger").await;
    let text = format!("{}2", p.to_ascii_lowercase());
    let saved = ticket_views::save(&pool, draft(&format!("Joined {p}"), &text))
        .await
        .expect("save");
    let picker = knobas_search::picker::Picker::default();
    picker.reload(&pool).await.unwrap();

    let rows: Vec<TicketViewRow> =
        ticket_views::list(&pool, &Registry::for_process(), Some(&picker))
            .await
            .expect("ticket_views")
            .into_iter()
            .filter(|row| row.view.id == saved.id)
            .collect();
    let board = knobas_app::commands::entity::mini_board_laned(
        &pool,
        &Registry::for_process(),
        knobas_app::commands::entity::Room {
            picker: Some(&picker),
            ..knobas_app::commands::entity::Room::default()
        },
        None,
        Some(&text),
        None,
    )
    .await
    .expect("mini_board");
    let drawn: u32 = board.columns.iter().map(|column| column.total).sum();

    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].count, Some(1), "{rows:?}");
    assert_eq!(rows[0].count, Some(u64::from(drawn)));
    assert_eq!(
        listed(&pool, &[&saved.id]).await[0].count,
        Some(0),
        "no picker, no key"
    );
}
