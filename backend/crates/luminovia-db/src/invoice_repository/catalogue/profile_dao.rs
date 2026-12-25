use super::profile::Selection;
use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, Func, Query};
use sqlx::{PgConnection, postgres::PgQueryResult};
pub(super) async fn path(db: &mut PgConnection) -> Result<Option<String>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select().expr(Func::cust("current_setting").arg("request.path").arg(true)),
    );
    sqlx::query_scalar_with(sql, args).fetch_one(db).await
}
pub(super) async fn deselect(
    db: &mut PgConnection,
    scope: Selection,
    key: &str,
    topic: &str,
) -> Result<PgQueryResult, sqlx::Error> {
    let table = match scope {
        Selection::Own => "own_expertise_links",
        Selection::Managed => "catalogue_edit_expertise",
    };
    let (sql, args) = statement(
        Query::delete()
            .from_table(("private", table))
            .and_where(Expr::col("user_id").eq(uuid(key)))
            .and_where(Expr::col("topic_id").eq(uuid(topic)))
            .and_where(Expr::col("verified").not()),
    );
    sqlx::query_with(sql, args).execute(db).await
}

pub(super) async fn withdrawal(
    db: &mut PgConnection,
    key: &str,
    topic: &str,
    version: i32,
    proof: Option<String>,
) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "deselect_events"))
            .columns([
                "user_id",
                "topic_id",
                "actor_id",
                "action",
                "version",
                "evidence_id",
            ])
            .values_panic([
                uuid(key),
                uuid(topic),
                crate::invoice_repository::builder::auth_uid(),
                Expr::val("deselect"),
                Expr::val(version),
                Expr::val(proof).cast_as("text").cast_as("uuid"),
            ]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
