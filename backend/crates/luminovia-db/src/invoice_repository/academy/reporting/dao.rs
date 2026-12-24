use super::{DENIED, PgConnection, Result};
use crate::invoice_repository::builder::{statement, text, uuid, uuid_set};
use sea_query::{Expr, ExprTrait, Order, Query, UnionType};
use sqlx::postgres::PgRow;

pub(super) async fn check_course(db: &mut PgConnection) -> Result<()> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "academy_reporting_course")),
    );
    sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok(())
}

pub(super) struct Person {
    pub(super) user: String,
    pub(super) status: String,
    pub(super) name: String,
    pub(super) participant: Option<String>,
}

pub(super) async fn people(
    db: &mut PgConnection,
    after: Option<&str>,
    size: u64,
) -> Result<Vec<Person>> {
    let mut query = Query::select();
    query
        .expr_as(text("user_id"), "user_id")
        .columns(["status", "display_name"])
        .expr_as(text("luminovia_user_id"), "luminovia_user_id")
        .from(("private", "academy_reporting_people"));
    if let Some(after) = after {
        query.and_where(Expr::col("user_id").gt(uuid(after)));
    }
    let (sql, args) = statement(
        query
            .order_by(("academy_reporting_people", "user_id"), Order::Asc)
            .limit(size),
    );
    let rows = sqlx::query_as_with::<_, (String, String, String, Option<String>), _>(sql, args)
        .fetch_all(db)
        .await?;
    Ok(rows
        .into_iter()
        .map(|(user, status, name, participant)| Person {
            user,
            status,
            name,
            participant,
        })
        .collect())
}

/// Every stream includes course sessions, even when no participant is selected.
pub(super) async fn visit_facts(
    db: &mut PgConnection,
    users: &[&str],
    mut visit: impl FnMut(PgRow) -> Result<()>,
) -> Result<()> {
    let completion = Query::select()
        .expr(text("user_id"))
        .expr(Expr::null())
        .expr(Expr::null())
        .expr(text("revoked_at"))
        .expr(Expr::Constant(true.into()))
        .from(("private", "academy_reporting_completion"))
        .and_where(uuid_set("user_id", users))
        .to_owned();
    let sessions = Query::select()
        .expr(Expr::null().cast_as("text"))
        .expr(Expr::null())
        .expr(Expr::null())
        .expr(Expr::null())
        .expr(Expr::null().cast_as("boolean"))
        .from(("private", "academy_reporting_sessions"))
        .to_owned();
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("user_id"), "user_id")
            .expr_as(text("register_status"), "register_status")
            .expr_as(text("state"), "state")
            .expr_as(Expr::null().cast_as("text"), "revoked_at")
            .expr_as(Expr::Constant(false.into()), "certificate")
            .from(("private", "academy_reporting_attendance"))
            .and_where(uuid_set("user_id", users))
            .union(UnionType::All, completion)
            .union(UnionType::All, sessions),
    );
    let mut rows = sqlx::query_with(sql, args).fetch(db);
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        visit(row?)?;
    }
    Ok(())
}
