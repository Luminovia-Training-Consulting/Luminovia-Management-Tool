use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, Query};
use sqlx::PgConnection;

pub(super) async fn remove(db: &mut PgConnection, version: &str) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(
        Query::delete()
            .from_table(("private", "wiki_edit_links"))
            .and_where(Expr::col("version_id").eq(uuid(version))),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
