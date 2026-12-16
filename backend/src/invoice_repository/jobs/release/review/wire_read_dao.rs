use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, Func, LockType, Query};
use sqlx::{Error, PgConnection};

pub(super) async fn prior(
    db: &mut PgConnection,
    req: &str,
) -> Result<Option<(String, String, String)>, Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::col(("c", "payload")).cast_as("text"))
            .expr(Expr::col(("i", "id")).cast_as("text"))
            .column(("i", "status"))
            .from_as(("private", "release_write_commands"), "c")
            .join_as(
                sea_query::JoinType::InnerJoin,
                ("private", "release_items_v2"),
                "i",
                Expr::col(("i", "id")).equals(("c", "withdrawal_id")),
            )
            .and_where(Expr::col(("c", "request_id")).eq(uuid(req))),
    );
    sqlx::query_as_with(sql, args).fetch_optional(db).await
}

pub(super) async fn managers(db: &mut PgConnection) -> Result<Vec<String>, Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::col("id").cast_as("text"))
            .from(("private", "release_managers"))
            .and_where(Expr::col("id").ne(Func::cust("auth.uid")))
            .limit(50001),
    );
    sqlx::query_scalar_with(sql, args).fetch_all(db).await
}

pub(super) async fn pending(db: &mut PgConnection) -> Result<Option<(String, String)>, Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::col("id").cast_as("text"))
            .column("reason")
            .from(("private", "release_write_items"))
            .and_where(Expr::col("status").eq(Expr::Constant("pending".into())))
            .lock(LockType::Update),
    );
    sqlx::query_as_with(sql, args).fetch_optional(db).await
}

pub(super) async fn claim(db: &mut PgConnection, key: &str) -> Result<Option<String>, Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::col("claim_id").cast_as("text"))
            .from(("private", "release_items_v2"))
            .and_where(Expr::col("id").eq(uuid(key)))
            .and_where(Expr::col("own").not()),
    );
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}
