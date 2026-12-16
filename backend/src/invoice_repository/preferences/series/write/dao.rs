use super::super::{PgConnection, Result};
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Query};

pub(super) async fn resolve_case(
    db: &mut PgConnection,
    key: &str,
) -> Result<Option<(String, String, String)>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("claim_id"), "claim_id")
            .column("status")
            .column("reason")
            .from(("private", "case_resolve"))
            .and_where(Expr::col("id").eq(uuid(key)))
            .lock_exclusive(),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_optional(db).await?)
}
