use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Func, JoinType, Order, Query, SelectStatement};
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

// A replacement teacher can see the revision number without seeing the
// previous teacher's receipt. Fetch at most one number per eligible session.
fn latest(session: Expr) -> SelectStatement {
    Query::select()
        .column("revision")
        .from(("private", "att_revision_numbers"))
        .and_where(Expr::col("session_id").eq(session))
        .order_by("revision", Order::Desc)
        .limit(1)
        .take()
}

pub(super) async fn current_revision(db: &mut PgConnection, id: &str) -> Result<i32, sqlx::Error> {
    let (sql, args) = statement(&latest(uuid(id)));
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?
        .unwrap_or_default())
}

pub(super) async fn latest_revisions(
    db: &mut PgConnection,
    ids: Vec<String>,
) -> Result<std::collections::BTreeMap<String, i32>, sqlx::Error> {
    if ids.is_empty() {
        return Ok(Default::default());
    }
    let sessions = Query::select()
        .expr_as(
            Func::cust("unnest").arg(Expr::val(ids).cast_as("text[]").cast_as("uuid[]")),
            "id",
        )
        .take();
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .column("revision")
            .from_subquery(sessions, "s")
            .join_lateral(
                JoinType::InnerJoin,
                latest(Expr::col(("s", "id"))),
                "head",
                Expr::val(true),
            ),
    );
    Ok(sqlx::query_as_with::<_, (String, i32), _>(sql, args)
        .fetch_all(db)
        .await?
        .into_iter()
        .collect())
}
