use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Func, Query};
use sqlx::{PgConnection, postgres::PgQueryResult};
fn active(plan: &str) -> Expr {
    Expr::col("id")
        .eq(uuid(plan))
        .and(Expr::col("expires_at").gt(Func::cust("pg_catalog.clock_timestamp")))
}
pub(super) async fn owned_plan(
    db: &mut PgConnection,
    plan: &str,
) -> Result<Option<(String, String)>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("target_id"))
            .expr(text("snapshot"))
            .from(("private", "deletion_plans"))
            .and_where(active(plan))
            .and_where(Expr::col("actor_id").eq(crate::invoice_repository::builder::auth_uid()))
            .and_where(Expr::col("kind").eq("organisation_contact"))
            .lock_exclusive(),
    );
    sqlx::query_as_with(sql, args).fetch_optional(db).await
}
pub(super) async fn consume(
    db: &mut PgConnection,
    plan: &str,
) -> Result<PgQueryResult, sqlx::Error> {
    let (sql, args) = statement(
        Query::delete()
            .from_table(("private", "handover_owned_plan"))
            .and_where(active(plan)),
    );
    sqlx::query_with(sql, args).execute(db).await
}
