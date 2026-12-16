use super::super::Result;
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Query, SelectStatement};
use sqlx::PgConnection;

fn scoped(query: &mut SelectStatement, org: &str, source: &str, ids: Vec<String>) {
    query
        .and_where(Expr::col("organisation_id").eq(uuid(org)))
        .and_where(Expr::col("source_key").eq(source))
        .and_where(
            Expr::col("external_id").eq(sea_query::extension::postgres::PgFunc::any(
                Expr::val(ids).cast_as("text[]"),
            )),
        )
        .limit(50001);
}

pub(super) async fn originals(
    db: &mut PgConnection,
    org: &str,
    source: &str,
    ids: Vec<String>,
) -> Result<Vec<(String, String, String)>> {
    let mut query = Query::select();
    query
        .column("external_id")
        .expr(text("job_id"))
        .expr(text("source"))
        .from(("private", "block_originals"));
    scoped(&mut query, org, source, ids);
    let (sql, args) = statement(&query);
    let rows = sqlx::query_as_with::<_, (String, String, String), _>(sql, args)
        .fetch_all(db)
        .await?;
    Ok(super::super::bounded(rows)?)
}

pub(super) async fn schedule(
    db: &mut PgConnection,
    org: &str,
    source: &str,
    ids: Vec<String>,
) -> Result<Vec<(String, String)>> {
    let mut query = Query::select();
    query
        .column("external_id")
        .expr(text("source"))
        .from(("private", "block_schedule"));
    scoped(&mut query, org, source, ids);
    let (sql, args) = statement(&query);
    let rows = sqlx::query_as_with::<_, (String, String), _>(sql, args)
        .fetch_all(db)
        .await?;
    Ok(super::super::bounded(rows)?)
}
