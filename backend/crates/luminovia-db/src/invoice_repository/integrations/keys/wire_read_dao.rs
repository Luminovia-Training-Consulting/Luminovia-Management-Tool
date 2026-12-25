use crate::invoice_repository::builder::{statement, text};
use sea_query::{Expr, ExprTrait, Order, Query};
use sqlx::{PgConnection, postgres::PgRow};

pub(super) async fn list(db: &mut PgConnection) -> Result<Vec<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .column("label")
            .expr_as(text("created_at"), "created_at")
            .expr_as(text("expires_at"), "expires_at")
            .expr_as(text("revoked_at"), "revoked_at")
            .column("version")
            .expr_as(text("last_used_at"), "last_used_at")
            .columns(["purpose", "issuer_authorized"])
            .from_as(("private", "integration_keys"), "k")
            .order_by(("k", "created_at"), Order::Desc)
            .order_by(("k", "id"), Order::Asc)
            .limit(100),
    );
    sqlx::query_with(sql, args).fetch_all(db).await
}

pub(super) async fn active_ids(
    db: &mut PgConnection,
    now: String,
    rotate: Option<&str>,
) -> Result<Vec<PgRow>, sqlx::Error> {
    let rotate = Expr::val(rotate.map(str::to_owned))
        .cast_as("text")
        .cast_as("uuid");
    let id = Expr::col("id");
    let distinct = id
        .clone()
        .ne(rotate.clone())
        .or(id.clone().is_null().and(rotate.clone().is_not_null()))
        .or(id.is_not_null().and(rotate.is_null()));
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "integration_keys"))
            .and_where(Expr::col("revoked_at").is_null())
            .and_where(
                Expr::col("expires_at").gt(Expr::val(now).cast_as("text").cast_as("timestamptz")),
            )
            .and_where(distinct)
            .limit(20),
    );
    sqlx::query_with(sql, args).fetch_all(db).await
}

pub(super) async fn locked_version(
    db: &mut PgConnection,
    purpose: &str,
) -> Result<Option<i32>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .column("version")
            .from(("private", "integration_manage_rotate"))
            .and_where(Expr::col("purpose").eq(purpose.to_owned()))
            .and_where(Expr::col("revoked_at").is_null())
            .lock_exclusive(),
    );
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}

pub(super) async fn rotate(
    db: &mut PgConnection,
    label: &str,
    digest: Vec<u8>,
    expiry: &str,
    next: i32,
    expected: Option<i32>,
    purpose: &str,
) -> Result<Option<(String, i32)>, sqlx::Error> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "integration_manage_rotate"))
            .value("label", label.to_owned())
            .value("secret_hash", digest)
            .value("issued_by", crate::invoice_repository::builder::auth_uid())
            .value(
                "expires_at",
                Expr::val(expiry.to_owned())
                    .cast_as("text")
                    .cast_as("timestamptz"),
            )
            .value("version", next)
            .value("window_requests", Expr::Constant(0.into()))
            .value("window_started_at", Expr::Constant(None::<String>.into()))
            .and_where(Expr::col("version").eq(expected))
            .and_where(Expr::col("purpose").eq(purpose.to_owned()))
            .and_where(Expr::col("revoked_at").is_null())
            .returning(Query::returning().exprs([text("id"), Expr::col("version")])),
    );
    sqlx::query_as_with(sql, args).fetch_optional(db).await
}

pub(super) async fn create(
    db: &mut PgConnection,
    company: &str,
    label: &str,
    digest: Vec<u8>,
    expiry: &str,
    purpose: &str,
) -> Result<(String, i32), sqlx::Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "integration_manage_create"))
            .columns([
                "organisation_id",
                "label",
                "secret_hash",
                "issued_by",
                "expires_at",
                "purpose",
            ])
            .values_panic([
                crate::invoice_repository::builder::uuid(company),
                Expr::val(label.to_owned()),
                Expr::val(digest),
                crate::invoice_repository::builder::auth_uid(),
                Expr::val(expiry.to_owned())
                    .cast_as("text")
                    .cast_as("timestamptz"),
                Expr::val(purpose.to_owned()),
            ])
            .returning(Query::returning().exprs([text("id"), Expr::col("version")])),
    );
    sqlx::query_as_with(sql, args).fetch_one(db).await
}
