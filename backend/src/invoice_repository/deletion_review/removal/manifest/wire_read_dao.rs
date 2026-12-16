use crate::invoice_repository::builder::statement;
use sea_query::extension::postgres::PgFunc;
use sea_query::{Expr, ExprTrait, Query};
use sqlx::PgConnection;

fn buckets(column: &'static str) -> sea_query::SimpleExpr {
    Expr::col(column).is_in(["portal-clean", "portal-quarantine"].map(|s| Expr::Constant(s.into())))
}

fn paths(keys: Vec<String>) -> sea_query::SimpleExpr {
    PgFunc::any(Expr::val(keys).cast_as("text[]")).into()
}

pub(super) async fn fences(
    db: &mut PgConnection,
    keys: &[&str],
) -> Result<Vec<(String, String)>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .columns(["bucket", "path"])
            .from(("private", "deletion_storage_fences"))
            .and_where(Expr::col("path").eq(paths(keys.iter().map(|s| (*s).to_owned()).collect())))
            .and_where(buckets("bucket"))
            .limit(50001),
    );
    sqlx::query_as_with(sql, args).fetch_all(db).await
}

pub(super) async fn storage_present(
    db: &mut PgConnection,
    keys: Vec<&str>,
) -> Result<bool, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::Constant(1.into()))
            .from(("storage", "objects"))
            .and_where(buckets("bucket_id"))
            .and_where(Expr::col("name").eq(paths(keys.into_iter().map(str::to_owned).collect())))
            .limit(1),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}
