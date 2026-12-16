use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, Func, OnConflict, Query};
use sqlx::PgConnection;

pub(super) async fn remove(db: &mut PgConnection, version: String) -> super::super::Result<()> {
    let (sql, args) = statement(
        Query::delete()
            .from_table(("private", "wiki_edit_links"))
            .and_where(Expr::col("version_id").eq(uuid(&version))),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn attach(
    db: &mut PgConnection,
    page: String,
    revision: i32,
    version: String,
) -> super::super::Result<()> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "wiki_edit_attach"))
            .columns(["page_id", "revision", "version_id", "added_by"])
            .values_panic([
                uuid(&page),
                Expr::val(revision),
                uuid(&version),
                Func::cust("auth.uid").into(),
            ])
            .on_conflict(OnConflict::new().do_nothing().to_owned()),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
