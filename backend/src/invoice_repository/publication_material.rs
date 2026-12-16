//! Every source is already scoped by the caller's transaction and login.
//! Consume the entire bounded result even when the first row is sufficient.
//! This keeps oversized snapshots and late storage errors visible.
mod dao;
use super::MAX_PAYMENTS;
use sqlx::{PgConnection, Row};

pub(super) enum Source<'a> {
    Authoring,
    Review(&'a str),
    Scheduled,
}

pub(super) async fn evidence(
    db: &mut PgConnection,
    source: Source<'_>,
) -> sqlx::Result<Option<bool>> {
    let scheduled = matches!(source, Source::Scheduled);
    let mut rows = dao::evidence(db, source);
    let mut count = 0;
    let mut found = false;
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        let row = row?;
        count += 1;
        if count > MAX_PAYMENTS {
            return Ok(None);
        }
        if !found && (!scheduled || row.try_get::<&str, _>("category")? == "material") {
            found = row
                .try_get::<Option<&str>, _>("sha256")?
                .is_some_and(|digest| {
                    digest.len() == 64
                        && digest.bytes().all(|c| matches!(c,b'0'..=b'9'|b'a'..=b'f'))
                });
        }
    }
    Ok(Some(found))
}
