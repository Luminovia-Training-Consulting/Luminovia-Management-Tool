use super::super::{PgConnection, PgRow, Result};
use crate::invoice_repository::builder::{statement, text};
use sea_query::{Expr, ExprTrait, Order, Query};

pub(super) async fn followups(
    db: &mut PgConnection,
    at: Option<&str>,
    key: Option<&str>,
    limit: i64,
) -> Result<Vec<PgRow>> {
    let mut query = Query::select();
    query
        .expr_as(text("id"), "id")
        .column("title")
        .column("course_title")
        .column("state")
        .expr_as(text("due_at"), "due_at")
        .column("time_zone")
        .expr_as(text("created_at"), "created_at")
        .from(("private", "progress_followups"))
        .order_by(("progress_followups", "created_at"), Order::Desc)
        .order_by(("progress_followups", "id"), Order::Desc)
        .limit(u64::try_from(limit).unwrap_or(0));
    if let Some(at) = at {
        query.and_where(
            Expr::tuple([Expr::col("created_at"), Expr::col("id")]).lt(Expr::tuple([
                Expr::val(at.to_owned())
                    .cast_as("text")
                    .cast_as("timestamptz"),
                Expr::val(key.map(str::to_owned))
                    .cast_as("text")
                    .cast_as("uuid"),
            ])),
        );
    }
    let (sql, args) = statement(&query);
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn internal_actor(db: &mut PgConnection) -> Result<bool> {
    let mut query = Query::select();
    query.expr(Expr::exists(
        Query::select()
            .column("id")
            .from(("private", "work_actor"))
            .and_where(Expr::col("internal").eq(true))
            .and_where(Expr::col("courses").eq(true))
            .take(),
    ));
    let (sql, args) = statement(&query);
    Ok(sqlx::query_scalar_with(sql, args).fetch_one(db).await?)
}
pub(super) async fn sessions(db: &mut PgConnection) -> Result<Vec<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .expr_as(text("starts_at"), "starts_at")
            .expr_as(text("ends_at"), "ends_at")
            .from(("private", "progress_sessions"))
            .order_by(("progress_sessions", "starts_at"), Order::Asc)
            .order_by(("progress_sessions", "id"), Order::Asc),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}
pub(super) async fn marks(db: &mut PgConnection) -> Result<Vec<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("user_id"), "user_id")
            .expr_as(text("session_id"), "session_id")
            .expr_as(text("register_status"), "register_status")
            .from(("private", "progress_marks")),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}
pub(super) fn closeout_facts<'a>(db: &'a mut PgConnection) -> super::super::dao::Rows<'a> {
    let (sql, args) = statement(
        Query::select()
            .column("kind")
            .expr_as(text("user_id"), "user_id")
            .column("name")
            .from_as(("private", "progress_closeout_facts"), "p")
            .order_by_expr(Expr::col("kind").eq("person"), Order::Asc)
            .order_by("name", Order::Asc)
            .order_by(("p", "user_id"), Order::Asc),
    );
    sqlx::query_with(sql, args).fetch(db)
}

pub(super) async fn saved(db: &mut PgConnection) -> Result<Option<(String, String)>> {
    let (sql, args) = statement(
        Query::select()
            .column("review_token")
            .expr(text("reviewed_at"))
            .from(("private", "progress_saved")),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_optional(db).await?)
}

pub(super) async fn staff(db: &mut PgConnection) -> Result<Vec<(String, Option<String>)>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .column("name")
            .from_as(("private", "progress_staff"), "s")
            .order_by(("s", "name"), Order::Asc)
            .order_by(("s", "id"), Order::Asc),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn visible_tasks(db: &mut PgConnection) -> Result<Vec<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .column("kind")
            .expr_as(text("task_id"), "task_id")
            .expr_as(text("state"), "state")
            .column("name")
            .from(("private", "progress_visible_tasks")),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn history(db: &mut PgConnection, key: &str, after: String) -> Result<bool> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "progress_make_history"))
            .columns(["task_id", "actor_id", "before_state", "after_state"])
            .values_panic([
                crate::invoice_repository::builder::uuid(key),
                crate::invoice_repository::builder::auth_uid(),
                Expr::Constant(Option::<String>::None.into()),
                Expr::val(after).cast_as("text").cast_as("jsonb"),
            ]),
    );
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected()
        == 1)
}

pub(super) async fn saved_owner(db: &mut PgConnection) -> Result<Option<(String, bool)>> {
    let (sql, args) = statement(
        Query::select()
            .column("review_token")
            .expr(Expr::col("reviewed_by").eq(crate::invoice_repository::builder::auth_uid()))
            .from(("private", "progress_saved")),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_optional(db).await?)
}

pub(super) async fn original_tasks(db: &mut PgConnection) -> Result<Vec<(String, Option<String>)>> {
    let (sql, args) = statement(
        Query::select()
            .columns(["kind", "original"])
            .from(("private", "progress_original_tasks")),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn at_task_quota(db: &mut PgConnection, offset: usize) -> Result<bool> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::Constant(1.into()))
            .from(("private", "progress_own_tasks"))
            .limit(1)
            .offset(offset as u64),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}
