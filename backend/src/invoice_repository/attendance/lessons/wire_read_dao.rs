use crate::invoice_repository::builder::{statement, text, uuid, uuid_set};
use sea_query::{Expr, ExprTrait, Query};
use sqlx::{PgConnection, postgres::PgRow};

pub(super) async fn signing_request(
    db: &mut PgConnection,
    request: &str,
) -> Result<Option<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("session_id"), "session_id")
            .expr_as(text("course_run_id"), "course_run_id")
            .expr_as(text("organisation_id"), "organisation_id")
            .column("revision")
            .expr_as(text("scheduled_start"), "scheduled_start")
            .expr_as(text("scheduled_end"), "scheduled_end")
            .columns(["topic", "description", "lecturer_name", "time_zone"])
            .expr_as(text("signed_at"), "signed_at")
            .from(("private", "att_sign_versions"))
            .and_where(Expr::col("request_id").eq(uuid(request))),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}

pub(super) async fn latest_revisions(
    db: &mut PgConnection,
    ids: &[String],
) -> Result<std::collections::BTreeMap<String, i32>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("session_id"), "session_id")
            .column("revision")
            .from(("private", "att_revision_numbers"))
            .and_where(uuid_set("session_id", ids)),
    );
    // The signing revision covers every receipt on a session, including history
    // hidden from the current actor after a lecturer reassignment.
    let mut rows = sqlx::query_as_with::<_, (String, i32), _>(sql, args).fetch(db);
    let mut heads = std::collections::BTreeMap::new();
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        let (id, number) = row?;
        let current = heads.entry(id).or_insert(0);
        *current = std::cmp::max(*current, number);
    }
    Ok(heads)
}
