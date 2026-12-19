//! A read knobas calls off gives its connection back as it took it (#3122).

use std::future::{Future as _, poll_fn};
use std::task::Poll;

use sqlx::Connection as _;

/// A future dropped while `BEGIN` is on its way, as `cancel_read` drops an
/// adapter page's read, leaves no transaction open on its connection. What
/// the next borrower writes is then committed: seen from another connection,
/// and not lost when this one closes.
///
/// sqlx-postgres 0.9.0 counted the transaction only once the server had
/// answered, so nothing rolled back one called off before that, and the next
/// borrower's write stood in it unseen.
#[tokio::test]
async fn a_transaction_called_off_as_it_begins_is_not_the_next_borrower_s() {
    let connector = knobas_db::test_util::scratch_database("called-off").await;
    let other = connector.pool(1).await.unwrap();
    sqlx::query("create table called_off (n int)")
        .execute(&other)
        .await
        .unwrap();

    // One connection, so the next borrower is handed this very one.
    let pool = connector.pool(1).await.unwrap();
    let mut conn = pool.acquire().await.unwrap();
    let lent: i32 = sqlx::query_scalar("select pg_backend_pid()")
        .fetch_one(&mut *conn)
        .await
        .unwrap();
    // Polled once, `BEGIN` is sent and its answer waited for. A server that
    // has answered by then began the transaction whole: rolled back, and
    // tried again.
    let mut called_off = false;
    for _ in 0..100 {
        let mut begin = Box::pin((*conn).begin());
        let polled = poll_fn(|cx| Poll::Ready(begin.as_mut().poll(cx))).await;
        match polled {
            Poll::Pending => {
                called_off = true;
                break;
            }
            Poll::Ready(begun) => begun.unwrap().rollback().await.unwrap(),
        }
    }
    assert!(
        called_off,
        "BEGIN was answered at its first poll every time"
    );
    drop(conn);

    let borrowed: i32 =
        sqlx::query_scalar("insert into called_off values (1) returning pg_backend_pid()")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(borrowed, lent, "the same connection, lent again");
    let seen: i64 = sqlx::query_scalar("select count(*) from called_off")
        .fetch_one(&other)
        .await
        .unwrap();
    assert_eq!(seen, 1, "the next borrower's write is committed");
}
