use crate::invoice_repository::builder::{statement, text};
use sea_query::{Expr, ExprTrait, Func, Query};
use sqlx::{PgConnection, postgres::PgRow};

pub(super) async fn service(db: &mut PgConnection) -> sqlx::Result<bool> {
    let (sql, args) = statement(
        Query::select().expr(
            Expr::from(Func::cust("pg_catalog.current_user"))
                .cast_as("text")
                .eq("service_role")
                .and(
                    Expr::from(
                        Func::cust("pg_catalog.current_setting")
                            .arg("role")
                            .arg(true),
                    )
                    .eq("service_role"),
                ),
        ),
    );
    Ok(sqlx::query_scalar_with::<_, Option<bool>, _>(sql, args)
        .fetch_one(db)
        .await?
        == Some(true))
}

pub(super) fn versions(
    db: &mut PgConnection,
) -> std::pin::Pin<Box<dyn futures_core::Stream<Item = sqlx::Result<PgRow>> + Send + '_>> {
    let (sql, args) = statement(
        Query::select()
            .columns(["kind", "revision"])
            .expr(text("attempt_id"))
            .column("review")
            .from(("private", "learning_worker_window_versions")),
    );
    sqlx::query_with(sql, args).fetch(db)
}

pub(super) async fn admission(db: &mut PgConnection) -> sqlx::Result<Option<PgRow>> {
    let mut q = Query::select()
        .expr_as(text("w"), "snapshot")
        .expr_as(Expr::col("assignment_id").is_not_null(), "graded")
        .column("is_exam")
        .from_as(("private", "learning_worker_window"), "w")
        .take();
    for field in ["base_due", "team_due", "extension", "starts_at", "ends_at"] {
        q.expr_as(text(field), field);
    }
    q.columns([
        "base_limit",
        "team_limit",
        "attempt_no",
        "review_state",
        "extra_minutes",
        "required",
        "submitted",
        "enabled",
    ])
    .expr_as(Expr::col("published_at").is_not_null(), "published");
    let (sql, args) = statement(&q);
    sqlx::query_with(sql, args).fetch_optional(db).await
}
