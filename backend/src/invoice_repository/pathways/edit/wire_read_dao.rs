//! Scoped run titles used when saving a learning programme.
use crate::invoice_repository::builder::{statement, text, uuid, uuid_set};
use sea_query::{Expr, ExprTrait, Query};
use sqlx::{Error, PgConnection};

pub(super) async fn titles(
    db: &mut PgConnection,
    org: &str,
    ids: &[String],
) -> Result<Vec<(String, String)>, Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .column("title")
            .from(("private", "paths_runs_v2"))
            .and_where(Expr::col("organisation_id").eq(uuid(org)))
            .and_where(uuid_set("id", ids)),
    );
    sqlx::query_as_with(sql, args).fetch_all(db).await
}
