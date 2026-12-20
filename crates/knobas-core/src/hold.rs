//! Holding an item in place while something that names it is written (#3138).
//!
//! An expired item is deleted behind the runs, once nothing of the reader's
//! names it (`knobas_sync::expired_rows`). What names it by a foreign key, a
//! link for one, is refused by that key when the item is gone. The time a person
//! states and a link set's member have no such key, draw their title from the item, and
//! have nothing to send anywhere: written in the instant it is deleted, or from
//! a panel left open since, they would be knobas's own record of nothing. So
//! their writers hold the item first, as a key would, and say so where it is
//! gone.
//!
//! **A write to the source is none of these.** Its source still has the item,
//! and an adapter's page draws it from there past its keep time, with its
//! actions. The write goes out, and the queue names it by its id.

use std::collections::HashSet;

use sqlx::PgConnection;

use crate::CoreError;

/// Those of `ids` that are entities, each held until `conn`'s transaction ends,
/// so none is deleted before what names it is committed.
///
/// Waits for a batch that is deleting one of them, a fraction of a second, and
/// then leaves it out. Waits for no run: it locks as a foreign key does (`for
/// key share`), which a run's writes let by.
///
/// # Errors
///
/// The database's.
pub async fn hold<S: AsRef<str>>(
    conn: &mut PgConnection,
    ids: &[S],
) -> Result<HashSet<String>, sqlx::Error> {
    let ids: Vec<&str> = ids.iter().map(AsRef::as_ref).collect();
    let held: Vec<String> = sqlx::query_scalar(
        "select e.id from knobas.entity e where e.id = any($1) order by e.id for key share",
    )
    .bind(&ids)
    .fetch_all(conn)
    .await?;
    Ok(held.into_iter().collect())
}

/// [`hold`], of one item.
///
/// # Errors
///
/// [`CoreError::Gone`] where no such entity is there, else the database's.
pub async fn hold_one(conn: &mut PgConnection, id: &str) -> Result<(), CoreError> {
    if hold(conn, &[id]).await?.contains(id) {
        Ok(())
    } else {
        Err(CoreError::Gone(id.to_owned()))
    }
}
