//! Bound invoice review reads and writes. Locks remain on the original views.
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, LockType, Query};
use sqlx::{Error, PgConnection, postgres::PgRow};

pub(super) async fn claim(
    db: &mut PgConnection,
    id: &str,
) -> Result<Option<(String, String, bool)>, Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("job_id"))
            .expr(text("status"))
            .column("invoiced")
            .from(("private", "case_claims"))
            .and_where(Expr::col("id").eq(uuid(id)))
            .and_where(Expr::col("mine"))
            .and_where(Expr::col("company_internal").not()),
    );
    sqlx::query_as_with(sql, args).fetch_optional(db).await
}

pub(super) async fn pending(db: &mut PgConnection, id: &str) -> Result<Option<String>, Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .from(("private", "case_submit"))
            .and_where(Expr::col("claim_id").eq(uuid(id)))
            .and_where(Expr::col("status").eq(Expr::Constant("pending".into())))
            .lock(LockType::Update),
    );
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}

pub(super) async fn submit(
    db: &mut PgConnection,
    claim: &str,
    request: &str,
    reason: &str,
) -> Result<String, Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "case_submit"))
            .columns(["claim_id", "requested_by", "request_id", "reason"])
            .values_panic([
                uuid(claim),
                crate::invoice_repository::builder::auth_uid(),
                uuid(request),
                Expr::val(reason.to_owned()),
            ])
            .returning(Query::returning().expr(text("id"))),
    );
    sqlx::query_scalar_with(sql, args).fetch_one(db).await
}

pub(super) async fn resolution(db: &mut PgConnection, id: &str) -> Result<Option<PgRow>, Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("claim_id"))
            .column("reason")
            .column("status")
            .expr_as(
                Expr::col("resolved_by").eq(crate::invoice_repository::builder::auth_uid()),
                "mine",
            )
            .column("resolution_note")
            .from(("private", "case_resolve"))
            .and_where(Expr::col("id").eq(uuid(id)))
            .lock(LockType::Update),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}

pub(super) async fn resolve(
    db: &mut PgConnection,
    id: &str,
    at: String,
    note: &str,
) -> Result<u64, Error> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "case_resolve"))
            .value("status", Expr::Constant("resolved".into()))
            .value(
                "resolved_by",
                crate::invoice_repository::builder::auth_uid(),
            )
            .value(
                "resolved_at",
                Expr::val(at).cast_as("text").cast_as("timestamptz"),
            )
            .value("resolution_note", note.to_owned())
            .and_where(Expr::col("id").eq(uuid(id))),
    );
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected())
}
