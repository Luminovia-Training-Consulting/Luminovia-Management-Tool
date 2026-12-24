use super::Scope;
use crate::invoice_repository::builder::{statement, text, uuid_set};
use sea_query::{Expr, ExprTrait, LockType, Order, Query};
use sqlx::{Error, PgConnection, postgres::PgRow};

pub(super) async fn read(
    db: &mut PgConnection,
    scope: Scope,
    start: String,
    end: String,
) -> Result<Vec<PgRow>, Error> {
    let table = match scope {
        Scope::Personal => "planner_personal",
        Scope::Availability => "personal_availability",
        Scope::Global => "planner_global",
    };
    let mut q = Query::select();
    q.from(("private", table))
        .expr_as(text("id"), "id")
        .columns(scope.fields())
        .expr_as(text("starts_at"), "starts_at")
        .expr_as(text("ends_at"), "ends_at")
        .column("time_zone");
    match scope {
        Scope::Personal => q.expr_as(Expr::col("edit_version"), "version"),
        Scope::Availability => q.column("version"),
        Scope::Global => q
            .columns(["version", "published"])
            .expr_as(Expr::col("archived_at").is_not_null(), "archived"),
    };
    let time = |v: String| Expr::val(v).cast_as("text").cast_as("timestamptz");
    let (sql, args) = statement(
        q.and_where(Expr::col("starts_at").lt(time(end)))
            .and_where(Expr::col("ends_at").gt(time(start)))
            .order_by((table, "starts_at"), Order::Asc)
            .order_by((table, "id"), Order::Asc)
            .limit(501),
    );
    sqlx::query_with(sql, args).fetch_all(db).await
}

pub(super) async fn lock(db: &mut PgConnection, scope: Scope, ids: &[&str]) -> Result<(), Error> {
    let table = match scope {
        Scope::Personal => "planner_write_events",
        Scope::Availability => "personal_write_availability",
        Scope::Global => "planner_write_global",
    };
    let (sql, args) = statement(
        Query::select()
            .from(("private", table))
            .column("id")
            .and_where(uuid_set("id", ids))
            .order_by("id", Order::Asc)
            .lock(LockType::Update),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
