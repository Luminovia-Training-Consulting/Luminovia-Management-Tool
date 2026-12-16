//! Bound standalone grading exemption insert.
use crate::invoice_repository::builder::statement;
use sea_query::{Expr, ExprTrait, Func, Query};
use sqlx::PgConnection;

fn exemption_statement(
    run: &str,
    user: &str,
    version: i32,
    key: &str,
    revision: i32,
    excused: bool,
    reason: &str,
) -> sea_query::InsertStatement {
    Query::insert()
        .into_table(("private", "grading_write_exemption"))
        .columns([
            "run_id",
            "user_id",
            "policy_version",
            "item_key",
            "revision",
            "excused",
            "reason",
            "created_by",
        ])
        .values_panic([
            Expr::val(run.to_owned()).cast_as("text").cast_as("uuid"),
            Expr::val(user.to_owned()).cast_as("text").cast_as("uuid"),
            Expr::val(version),
            Expr::val(key.to_owned()),
            Expr::val(revision),
            Expr::val(excused),
            Expr::val(reason.to_owned()),
            Func::cust("auth.uid").into(),
        ])
        .take()
}

pub(super) async fn exemption(
    db: &mut PgConnection,
    run: &str,
    user: &str,
    version: i32,
    key: &str,
    revision: i32,
    excused: bool,
    reason: &str,
) -> Result<sqlx::postgres::PgQueryResult, sqlx::Error> {
    let (sql, args) = statement(&exemption_statement(
        run, user, version, key, revision, excused, reason,
    ));
    sqlx::query_with(sql, args).execute(db).await
}
