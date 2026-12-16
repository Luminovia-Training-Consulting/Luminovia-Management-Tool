use super::{DENIED, PgConnection, PgRow, Result};
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Func, JoinType, LockType, Order, Query};
pub(super) async fn edition(db: &mut PgConnection) -> Result<String> {
    let (s, a) = statement(
        Query::select()
            .expr(text("edition"))
            .from(("private", "coursework_scope"))
            .and_where(Expr::col("writable")),
    );
    sqlx::query_scalar_with(s, a)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)
}
pub(super) async fn subject(db: &mut PgConnection, user: &str) -> Result<()> {
    for (table, key) in [
        ("cw_lock_subject", "id"),
        ("cw_lock_participant", "user_id"),
        ("cw_lock_membership", "user_id"),
        ("cw_lock_enrolment", "user_id"),
    ] {
        let (s, a) = statement(
            Query::select()
                .column(key)
                .from(("private", table))
                .and_where(Expr::col(key).eq(uuid(user)))
                .lock(LockType::Share),
        );
        sqlx::query_with(s, a)
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    }
    Ok(())
}
pub(super) async fn published(db: &mut PgConnection) -> Result<Vec<PgRow>> {
    let (s, a) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .columns(["title", "version"])
            .from_as(("private", "coursework_definitions"), "d")
            .and_where(Expr::col("version").equals("published_version"))
            .order_by("title", Order::Asc)
            .order_by(("d", "id"), Order::Asc)
            .limit(100),
    );
    Ok(sqlx::query_with(s, a).fetch_all(db).await?)
}
pub(super) async fn round(db: &mut PgConnection, number: Option<i32>) -> Result<Option<PgRow>> {
    let mut q = Query::select();
    q.columns(["round_number", "prompt", "stage"])
        .expr_as(text("assignment_rubric"), "assignment_rubric")
        .expr_as(text("scoring_rubric"), "scoring_rubric")
        .from(("private", "coursework_rounds"));
    if let Some(n) = number {
        q.and_where(Expr::col("round_number").eq(n));
    } else {
        q.order_by("round_number", Order::Desc);
    }
    let (s, a) = statement(q.limit(1));
    Ok(sqlx::query_with(s, a).fetch_optional(db).await?)
}
pub(super) fn history<'a>(
    db: &'a mut PgConnection,
    team: Option<&str>,
) -> futures_core::stream::BoxStream<'a, sqlx::Result<PgRow>> {
    let filter = if let Some(key) = team {
        Expr::col(("a", "team_id")).eq(uuid(key))
    } else {
        Expr::col(("a", "team_id"))
            .is_null()
            .and(Expr::col(("a", "user_id")).eq(Func::cust("auth.uid")))
    };
    let (s, a) = statement(
        Query::select()
            .expr_as(Expr::col(("a", "attempt_no")).cast_as("int"), "attempt_no")
            .expr_as(Expr::col(("r", "version")).cast_as("int"), "version")
            .column(("r", "state"))
            .from_as(("private", "coursework_attempts"), "a")
            .join_as(
                JoinType::LeftJoin,
                ("private", "coursework_reviews"),
                "r",
                Expr::col(("r", "attempt_id"))
                    .equals(("a", "id"))
                    .and(Expr::col(("r", "state")).ne("draft")),
            )
            .and_where(filter),
    );
    sqlx::query_with(s, a).fetch(db)
}
pub(super) async fn attempts(db: &mut PgConnection, offset: i32) -> Result<Vec<PgRow>> {
    let active = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "coursework_members"), "m")
        .and_where(Expr::col(("m", "team_id")).equals(("a", "team_id")))
        .and_where(Expr::col(("m", "status")).is_not_null())
        .take();
    let mut q = Query::select();
    for field in [
        "id",
        "user_id",
        "file_version_id",
        "submitted_at",
        "team_rubric",
        "rubric",
        "team_id",
    ] {
        q.expr_as(text(field), field);
    }
    let (s, a) = statement(
        q.columns([
            "display_name",
            "file_name",
            "team_title",
            "assignment_version",
            "mine",
            "current_member",
        ])
        .expr_as(Expr::col("attempt_no").cast_as("int"), "attempt_no")
        .expr_as(Expr::exists(active), "active_team")
        .from_as(("private", "coursework_attempts"), "a")
        .and_where(
            Expr::col("active")
                .or(Expr::col("team_id").is_not_null())
                .or(Expr::col("user_id").eq(Func::cust("auth.uid"))),
        )
        .order_by(("a", "attempt_no"), Order::Desc)
        .order_by(("a", "id"), Order::Asc)
        .offset(offset as u64)
        .limit(25),
    );
    Ok(sqlx::query_with(s, a).fetch_all(db).await?)
}
pub(super) async fn payloads(
    db: &mut PgConnection,
    attempts: Vec<String>,
    versions: Vec<i32>,
) -> Result<Vec<PgRow>> {
    let picked = Query::select()
        .expr(Func::cust("unnest").arg(Expr::val(attempts).cast_as("text[]").cast_as("uuid[]")))
        .expr(Func::cust("unnest").arg(Expr::val(versions).cast_as("int[]")))
        .take();
    let (s, a) = statement(
        Query::select()
            .expr_as(text("attempt_id"), "attempt_id")
            .columns(["version", "state", "feedback", "private_note"])
            .expr_as(text("scores"), "scores")
            .from(("private", "coursework_reviews"))
            .and_where(
                Expr::tuple([Expr::col("attempt_id"), Expr::col("version")]).in_subquery(picked),
            ),
    );
    Ok(sqlx::query_with(s, a).fetch_all(db).await?)
}
