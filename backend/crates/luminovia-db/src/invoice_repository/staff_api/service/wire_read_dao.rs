//! Scoped account-token facts and meter writes on the caller's transaction.
use crate::invoice_repository::builder::statement;
use sea_query::{Expr, ExprTrait, JoinType, Query};
use sqlx::{PgConnection, postgres::PgQueryResult};

pub(super) async fn account(db: &mut PgConnection) -> Result<Option<Vec<String>>, sqlx::Error> {
    let permissions = Query::select()
        .expr(Expr::Constant(1.into()))
        .from(("private", "staff_token_permissions"))
        .to_owned();
    let (sql, args) = statement(
        Query::select()
            .column(("g", "scopes"))
            .from_as(("private", "staff_token_grants"), "g")
            .join_as(
                JoinType::InnerJoin,
                ("private", "staff_token_account"),
                "u",
                Expr::col(("u", "id")).equals(("g", "user_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "reader_identity"),
                "a",
                Expr::col(("a", "id")).equals(("u", "id")),
            )
            .and_where(Expr::col(("a", "operational")))
            .and_where(Expr::exists(permissions)),
    );
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}

pub(super) async fn charge(
    db: &mut PgConnection,
    start: String,
    next: i32,
) -> Result<PgQueryResult, sqlx::Error> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "staff_token_meter"))
            .value(
                "window_started_at",
                Expr::val(start).cast_as("text").cast_as("timestamptz"),
            )
            .value("window_requests", next),
    );
    sqlx::query_with(sql, args).execute(db).await
}

pub(super) async fn touch(db: &mut PgConnection, at: &str) -> Result<PgQueryResult, sqlx::Error> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "staff_token_meter"))
            .value(
                "last_used_at",
                Expr::val(at).cast_as("text").cast_as("timestamptz"),
            ),
    );
    sqlx::query_with(sql, args).execute(db).await
}

pub(super) async fn planning_permissions(
    db: &mut PgConnection,
) -> Result<(bool, bool), sqlx::Error> {
    let grant = |permission: &'static str| {
        Query::select()
            .column("permission")
            .from(("private", "reader_grants"))
            .and_where(Expr::col("permission").eq(Expr::Constant(permission.into())))
            .to_owned()
    };
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::exists(grant("courses.manage")))
            .expr(Expr::exists(grant("jobs.manage"))),
    );
    sqlx::query_as_with(sql, args).fetch_one(db).await
}
