use super::{LIMIT, PgConnection, Result};
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Func, Query, SelectStatement};
use sqlx::postgres::PgRow;

fn cast(value: &str, ty: &'static str) -> Expr {
    Expr::val(value.to_owned()).cast_as("text").cast_as(ty)
}

fn actor() -> Expr {
    Func::cust("auth.uid").into()
}

fn projected(
    table: &'static str,
    strings: &[&'static str],
    columns: &[&'static str],
) -> SelectStatement {
    let mut query = Query::select();
    for &column in strings {
        query.expr_as(text(column), column);
    }
    query
        .columns(columns.iter().copied())
        .from(("private", table));
    query
}

async fn row(db: &mut PgConnection, query: &SelectStatement) -> Result<Option<PgRow>> {
    let (sql, args) = statement(query);
    Ok(sqlx::query_with(sql, args).fetch_optional(db).await?)
}

pub(super) async fn prior_proposal(db: &mut PgConnection, client: &str) -> Result<Option<PgRow>> {
    row(
        db,
        projected(
            "series_write_correction",
            &["id", "claim_id", "contract_id", "reviewed_total", "due_on"],
            &["note"],
        )
        .and_where(Expr::col("proposed_by").eq(actor()))
        .and_where(Expr::col("client_id").eq(uuid(client))),
    )
    .await
}

/// Fields for inserting a new series invoice correction proposal.
pub(super) struct ProposalArgs<'a> {
    pub(super) claim: &'a str,
    pub(super) contract: &'a str,
    pub(super) version: i32,
    pub(super) currency: &'a str,
    pub(super) total: &'a str,
    pub(super) credited: &'a str,
    pub(super) payments: &'a [String],
    pub(super) basis: &'a str,
    pub(super) due: &'a str,
    pub(super) note: &'a str,
    pub(super) client: &'a str,
}

pub(super) async fn proposal(db: &mut PgConnection, input: ProposalArgs<'_>) -> Result<String> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "series_write_correction"))
            .columns([
                "claim_id",
                "contract_id",
                "contract_version",
                "currency",
                "reviewed_total",
                "credited",
                "credited_payment_ids",
                "basis",
                "due_on",
                "note",
                "proposed_by",
                "client_id",
            ])
            .values_panic([
                uuid(input.claim),
                uuid(input.contract),
                Expr::val(input.version),
                Expr::val(input.currency.to_owned()),
                cast(input.total, "numeric"),
                cast(input.credited, "numeric"),
                Expr::val(input.payments.to_vec())
                    .cast_as("text[]")
                    .cast_as("uuid[]"),
                cast(input.basis, "jsonb"),
                cast(input.due, "date"),
                Expr::val(input.note.to_owned()),
                actor(),
                uuid(input.client),
            ])
            .returning(Query::returning().expr(text("id"))),
    );
    Ok(sqlx::query_scalar_with(sql, args).fetch_one(db).await?)
}

pub(super) async fn withdrawal(db: &mut PgConnection, key: &str) -> Result<Option<PgRow>> {
    row(
        db,
        projected(
            "series_write_correction",
            &["claim_id"],
            &["withdrawal_note"],
        )
        .expr_as(Expr::col("withdrawn_at").is_not_null(), "done")
        .expr_as(Expr::col("withdrawn_by").eq(actor()), "mine")
        .and_where(Expr::col("id").eq(uuid(key)))
        .lock_exclusive(),
    )
    .await
}

pub(super) async fn withdraw(
    db: &mut PgConnection,
    key: &str,
    at: &str,
    note: &str,
) -> Result<bool> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "series_write_correction"))
            .value("withdrawn_by", actor())
            .value("withdrawn_at", cast(at, "timestamptz"))
            .value("withdrawal_note", note.to_owned())
            .and_where(Expr::col("id").eq(uuid(key)))
            .and_where(Expr::col("withdrawn_at").is_null()),
    );
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected()
        == 1)
}

pub(super) async fn response(db: &mut PgConnection, key: &str) -> Result<Option<PgRow>> {
    row(
        db,
        projected(
            "series_write_response",
            &["claim_id", "basis"],
            &["accepted", "dispute_note"],
        )
        .expr_as(Expr::col("withdrawn_at").is_not_null(), "withdrawn")
        .expr_as(
            Expr::col("credited_payment_ids").cast_as("text[]"),
            "credits",
        )
        .and_where(Expr::col("id").eq(uuid(key)))
        .lock_exclusive(),
    )
    .await
}

pub(super) async fn respond(
    db: &mut PgConnection,
    key: &str,
    at: &str,
    accept: bool,
    reason: Option<&str>,
) -> Result<bool> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "series_write_response"))
            .value("responded_at", cast(at, "timestamptz"))
            .value("accepted", accept)
            .value("dispute_note", reason.map(str::to_owned))
            .and_where(Expr::col("id").eq(uuid(key)))
            .and_where(Expr::col("accepted").is_null())
            .and_where(Expr::col("withdrawn_at").is_null()),
    );
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected()
        == 1)
}

pub(super) async fn zone(db: &mut PgConnection) -> Result<Option<String>> {
    let (sql, args) = statement(
        Query::select()
            .column("time_zone")
            .from(("private", "series_write_zone")),
    );
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?)
}

pub(super) async fn repayable(db: &mut PgConnection, key: &str) -> Result<Option<PgRow>> {
    row(
        db,
        projected(
            "series_write_correction",
            &["credited", "reviewed_total"],
            &["currency", "accepted"],
        )
        .expr_as(Expr::col("withdrawn_at").is_not_null(), "withdrawn")
        .and_where(Expr::col("id").eq(uuid(key)))
        .lock_exclusive(),
    )
    .await
}

pub(super) async fn prior_repayment(db: &mut PgConnection, client: &str) -> Result<Option<PgRow>> {
    row(
        db,
        projected(
            "series_write_repayment",
            &["id", "correction_id", "amount", "received_on"],
            &["reference"],
        )
        .and_where(Expr::col("client_id").eq(uuid(client)))
        .and_where(Expr::col("recorded_by").eq(actor())),
    )
    .await
}

pub(super) async fn active(db: &mut PgConnection, key: &str) -> Result<Vec<(String, String)>> {
    let (sql, args) = statement(
        projected("series_write_repayment", &["amount"], &["reference"])
            .and_where(Expr::col("correction_id").eq(uuid(key)))
            .and_where(Expr::col("voided_at").is_null())
            .limit(LIMIT as u64),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn repay(
    db: &mut PgConnection,
    correction: &str,
    amount: &str,
    date: &str,
    reference: &str,
    client: &str,
) -> Result<String> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "series_write_repayment"))
            .columns([
                "correction_id",
                "amount",
                "received_on",
                "reference",
                "recorded_by",
                "client_id",
            ])
            .values_panic([
                uuid(correction),
                cast(amount, "numeric"),
                cast(date, "date"),
                Expr::val(reference.to_owned()),
                actor(),
                uuid(client),
            ])
            .returning(Query::returning().expr(text("id"))),
    );
    Ok(sqlx::query_scalar_with(sql, args).fetch_one(db).await?)
}

pub(super) async fn voidable(db: &mut PgConnection, key: &str) -> Result<Option<PgRow>> {
    row(
        db,
        projected("series_write_repayment", &["correction_id"], &["void_note"])
            .expr_as(Expr::col("voided_at").is_not_null(), "done")
            .expr_as(Expr::col("voided_by").eq(actor()), "mine")
            .and_where(Expr::col("id").eq(uuid(key)))
            .lock_exclusive(),
    )
    .await
}

pub(super) async fn void(db: &mut PgConnection, key: &str, at: &str, note: &str) -> Result<bool> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "series_write_repayment"))
            .value("voided_by", actor())
            .value("voided_at", cast(at, "timestamptz"))
            .value("void_note", note.to_owned())
            .and_where(Expr::col("id").eq(uuid(key)))
            .and_where(Expr::col("voided_at").is_null()),
    );
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected()
        == 1)
}
