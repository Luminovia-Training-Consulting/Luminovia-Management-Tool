use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, JoinType, Order, Query};
use sqlx::{Error, PgConnection, postgres::PgRow};

pub(super) async fn snapshot(
    db: &mut PgConnection,
    org: &str,
    run: &str,
) -> Result<Option<PgRow>, Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(
                Expr::col(("r", "template_id")).cast_as("text"),
                "template_id",
            )
            .columns([
                ("r", "time_zone"),
                ("r", "delivery_type"),
                ("r", "venue"),
                ("r", "teaching_language"),
            ])
            .expr_as(
                Expr::col(("r", "archived_at")).cast_as("text"),
                "archived_at",
            )
            .from_as(("private", "editor_runs"), "r")
            .join_as(
                JoinType::InnerJoin,
                ("private", "editor_client_drafts"),
                "c",
                Expr::col(("c", "id")).equals(("r", "id")),
            )
            .and_where(Expr::col(("r", "id")).eq(uuid(run)))
            .and_where(Expr::col(("r", "organisation_id")).eq(uuid(org))),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}
pub(super) async fn slots(
    db: &mut PgConnection,
    run: &str,
) -> Result<Vec<(String, String, String)>, Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .expr(text("starts_at"))
            .expr(text("ends_at"))
            .from_as(("private", "editor_slots"), "s")
            .and_where(Expr::col("course_run_id").eq(uuid(run)))
            .order_by(("s", "starts_at"), Order::Asc)
            .order_by(("s", "id"), Order::Asc)
            .limit(61),
    );
    sqlx::query_as_with(sql, args).fetch_all(db).await
}
pub(super) async fn started(db: &mut PgConnection, now: String) -> Result<bool, Error> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "catalogue_times"))
            .and_where(
                Expr::col("starts_at").lte(Expr::val(now).cast_as("text").cast_as("timestamptz")),
            )
            .limit(1),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}
pub(super) async fn times(db: &mut PgConnection) -> Result<Vec<(String, String)>, Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("starts_at"))
            .expr(text("ends_at"))
            .from_as(("private", "catalogue_times"), "s")
            .order_by(("s", "starts_at"), Order::Asc)
            .order_by(("s", "ends_at"), Order::Asc)
            .limit(61),
    );
    sqlx::query_as_with(sql, args).fetch_all(db).await
}
