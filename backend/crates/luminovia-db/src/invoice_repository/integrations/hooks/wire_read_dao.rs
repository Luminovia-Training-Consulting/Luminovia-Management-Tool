//! Bound statements for webhook administration. The caller owns the transaction.
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Query};
use sqlx::{
    PgConnection, Row,
    postgres::{PgQueryResult, PgRow},
};

fn timestamp(value: &str) -> Expr {
    Expr::val(value.to_owned())
        .cast_as("text")
        .cast_as("timestamptz")
}

pub(super) async fn grant(
    db: &mut PgConnection,
    company: &str,
    alias: &str,
    digest: Vec<u8>,
    until: &str,
) -> Result<String, sqlx::Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "integration_academy_create"))
            .columns([
                "organisation_id",
                "label",
                "secret_hash",
                "issued_by",
                "expires_at",
                "purpose",
            ])
            .values_panic([
                uuid(company),
                Expr::val(alias.to_owned()),
                Expr::val(digest),
                crate::invoice_repository::builder::auth_uid(),
                timestamp(until),
                Expr::Constant("academy-webhook".into()),
            ])
            .returning(Query::returning().expr(text("id"))),
    );
    sqlx::query_with(sql, args).fetch_one(db).await?.try_get(0)
}

pub(super) async fn capacity(
    db: &mut PgConnection,
    external: bool,
    limit: i64,
) -> Result<Vec<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .columns([
                "same_key",
                "same_alias",
                "integration_version",
                "revoked",
                "accounting_events",
                "accounting_authorized",
                "purpose",
                "version",
            ])
            .expr_as(text("expires_at"), "expires_at")
            .columns(["issuer_authorized", "key_revoked"])
            .from(("private", "integration_capacity"))
            .and_where(Expr::col("revoked").not())
            .and_where(
                Expr::val(external)
                    .or(Expr::col("same_key"))
                    .or(Expr::col("same_alias")),
            )
            .limit(u64::try_from(limit).unwrap_or(0)),
    );
    sqlx::query_with(sql, args).fetch_all(db).await
}

pub(super) async fn subscribe(
    db: &mut PgConnection,
    key: &str,
    version: i32,
    alias: &str,
    premium: bool,
    signing: &str,
    issuer: Option<&str>,
) -> Result<String, sqlx::Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "integration_subscribe_hook"))
            .columns([
                "integration_id",
                "integration_version",
                "destination",
                "premium_events",
                "signing_secret",
                "accounting_issuer",
            ])
            .values_panic([
                uuid(key),
                Expr::val(version),
                Expr::val(alias.to_owned()),
                Expr::val(premium),
                Expr::val(signing.to_owned()),
                Expr::val(issuer.map(str::to_owned))
                    .cast_as("text")
                    .cast_as("uuid"),
            ])
            .returning(Query::returning().expr(text("id"))),
    );
    sqlx::query_with(sql, args).fetch_one(db).await?.try_get(0)
}

pub(super) async fn academy_key(
    db: &mut PgConnection,
    id: &str,
) -> Result<Option<String>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("integration_id"))
            .from(("private", "integration_hooks"))
            .and_where(Expr::col("id").eq(uuid(id)))
            .and_where(Expr::col("purpose").eq(Expr::Constant("academy-webhook".into()))),
    );
    sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .map(|row| row.try_get(0))
        .transpose()
}

pub(super) async fn revoke(db: &mut PgConnection, at: &str) -> Result<PgQueryResult, sqlx::Error> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "integration_cancel_hook"))
            .value("revoked_at", timestamp(at))
            .and_where(Expr::col("revoked_at").is_null()),
    );
    sqlx::query_with(sql, args).execute(db).await
}

pub(super) async fn cancel_deliveries(db: &mut PgConnection) -> Result<PgQueryResult, sqlx::Error> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "integration_cancel_deliveries"))
            .value("state", Expr::Constant("cancelled".into()))
            .value("lease_token", Expr::Constant(Option::<String>::None.into()))
            .and_where(Expr::col("state").eq(Expr::Constant("pending".into()))),
    );
    sqlx::query_with(sql, args).execute(db).await
}

pub(super) async fn revoke_academy(
    db: &mut PgConnection,
    at: &str,
    next: i32,
    version: i32,
) -> Result<PgQueryResult, sqlx::Error> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "integration_academy_revoke"))
            .value("revoked_at", timestamp(at))
            .value("version", next)
            .and_where(Expr::col("version").eq(version)),
    );
    sqlx::query_with(sql, args).execute(db).await
}
