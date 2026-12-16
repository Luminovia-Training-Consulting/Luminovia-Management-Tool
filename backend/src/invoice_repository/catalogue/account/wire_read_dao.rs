use crate::invoice_repository::builder;
use sea_query::{Expr, ExprTrait, Query, SelectStatement};
use sqlx::{PgConnection, postgres::PgRow};

fn authenticator_query() -> SelectStatement {
    Query::select()
        .columns(["mode", "privileged"])
        .from(("private", "account_options"))
        .to_owned()
}

fn topics_query() -> SelectStatement {
    Query::select()
        .columns(["staff", "topics_visible", "topics_version"])
        .from(("private", "account_options"))
        .to_owned()
}

fn avatar_query(user_id: &str) -> SelectStatement {
    Query::select()
        .expr_as(builder::text("version_id"), "version_id")
        .expr_as(builder::text("updated_at"), "updated_at")
        .columns(["mime_type", "size_bytes"])
        .from(("private", "account_pictures"))
        .and_where(Expr::col("id").eq(builder::uuid(user_id)))
        .to_owned()
}

pub(super) async fn authenticator(
    db: &mut PgConnection,
) -> Result<Option<(String, bool)>, sqlx::Error> {
    let (sql, args) = builder::statement(&authenticator_query());
    sqlx::query_as_with(sql, args).fetch_optional(db).await
}

pub(super) async fn topics(
    db: &mut PgConnection,
) -> Result<Option<(bool, Option<bool>, Option<i32>)>, sqlx::Error> {
    let (sql, args) = builder::statement(&topics_query());
    sqlx::query_as_with(sql, args).fetch_optional(db).await
}

pub(super) async fn avatar(
    db: &mut PgConnection,
    user_id: &str,
) -> Result<Option<PgRow>, sqlx::Error> {
    let (sql, args) = builder::statement(&avatar_query(user_id));
    sqlx::query_with(sql, args).fetch_optional(db).await
}

pub(super) async fn ensure_topics(db: &mut PgConnection) -> Result<(), sqlx::Error> {
    let (sql, args) = builder::statement(
        Query::insert()
            .into_table(("private", "account_write_topics"))
            .columns(["user_id"])
            .values_panic([Expr::from(sea_query::Func::cust("auth.uid"))])
            .on_conflict(sea_query::OnConflict::new().do_nothing().to_owned()),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
pub(super) async fn lock_avatar(db: &mut PgConnection) -> Result<Option<String>, sqlx::Error> {
    let (sql, args) = builder::statement(
        Query::select()
            .expr(builder::text("document_version_id"))
            .from(("private", "account_write_avatar"))
            .and_where(Expr::col("user_id").eq(sea_query::Func::cust("auth.uid")))
            .lock(sea_query::LockType::Update),
    );
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}
pub(super) async fn lock_png(
    db: &mut PgConnection,
    key: &str,
) -> Result<Option<PgRow>, sqlx::Error> {
    let (sql, args) = builder::statement(
        Query::select()
            .columns([("v", "mime_type"), ("v", "size_bytes")])
            .from_as(("private", "account_write_doc"), "d")
            .join_as(
                sea_query::JoinType::InnerJoin,
                ("private", "account_write_png"),
                "v",
                Expr::col(("v", "document_id")).equals(("d", "id")),
            )
            .and_where(Expr::col(("v", "id")).eq(builder::uuid(key)))
            .lock_with_tables(sea_query::LockType::Share, ["d", "v"]),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}
pub(super) async fn clear_avatar(db: &mut PgConnection) -> Result<Option<PgRow>, sqlx::Error> {
    let (sql, args) = builder::statement(
        Query::delete()
            .from_table(("private", "account_write_avatar"))
            .and_where(Expr::col("user_id").eq(sea_query::Func::cust("auth.uid")))
            .returning_col("user_id"),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn avatar_binds_the_user_id() {
        let user_id = "00000000-0000-0000-0000-000000000001";
        let (sql, _) = builder::statement(&avatar_query(user_id));
        assert!(sql.0.contains("$1"));
        assert!(!sql.0.contains(user_id));
    }
}
