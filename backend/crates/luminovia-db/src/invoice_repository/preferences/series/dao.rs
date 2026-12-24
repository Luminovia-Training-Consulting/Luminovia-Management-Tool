//! Single-snapshot invoice evidence and notice lookups. Keep temporal ordering
//! on native columns, not on their serialized forms.
use super::{LIMIT, Result};
use crate::invoice_repository::builder::{statement, text, uuid, uuid_set};
use sea_query::{Expr, ExprTrait, JoinType, Keyword, Order, Query, SelectStatement, UnionType};
use sqlx::{PgConnection, postgres::PgRow};

fn source(table: &'static str, fields: &[&'static str]) -> SelectStatement {
    let mut q = Query::select();
    for &field in fields {
        q.expr_as(text(field), field);
    }
    q.from_as(("private", table), "s").take()
}
async fn rows(db: &mut PgConnection, q: &mut SelectStatement) -> Result<Vec<PgRow>> {
    let (sql, args) = statement(q.limit(LIMIT as u64));
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}
pub(super) async fn active(db: &mut PgConnection, id: &str) -> Result<Option<PgRow>> {
    let (sql, args) = statement(
        source("series_exceptions", &["id", "amount", "due_on"])
            .column("contract_version")
            .and_where(Expr::col("claim_id").eq(uuid(id)))
            .and_where(Expr::col("revoked_at").is_null()),
    );
    Ok(sqlx::query_with(sql, args).fetch_optional(db).await?)
}
pub(super) async fn exceptions(db: &mut PgConnection) -> Result<Vec<PgRow>> {
    rows(
        db,
        source(
            "series_exceptions",
            &["id", "claim_id", "amount", "due_on", "approved_at", "basis"],
        )
        .columns(["contract_version", "currency"])
        .and_where(Expr::col("mine"))
        .and_where(Expr::col("revoked_at").is_null())
        .order_by(("s", "due_on"), Order::Asc)
        .order_by(("s", "id"), Order::Asc),
    )
    .await
}
fn scope(q: &mut SelectStatement, claim: Option<&str>, all: bool) {
    if !all {
        q.and_where(Expr::col("mine"));
    }
    if let Some(id) = claim {
        q.and_where(Expr::col("claim_id").eq(uuid(id)));
    }
    q.expr_as(
        Expr::col("credited_payment_ids").cast_as("text[]"),
        "credits",
    );
}
pub(super) async fn approvals(
    db: &mut PgConnection,
    claim: Option<&str>,
    all: bool,
) -> Result<Vec<PgRow>> {
    let mut q = source(
        "series_approvals",
        &[
            "id",
            "claim_id",
            "gross_amount",
            "credit_amount",
            "due_on",
            "approved_at",
            "basis",
        ],
    );
    scope(&mut q, claim, all);
    if claim.is_none() {
        q.and_where(Expr::col("revoked_at").is_null());
    }
    rows(
        db,
        q.columns(["currency", "kind", "contract_version", "note"])
            .expr_as(Expr::col("revoked_at").is_not_null(), "revoked")
            .order_by(("s", "approved_at"), Order::Desc)
            .order_by(("s", "id"), Order::Asc),
    )
    .await
}
pub(super) async fn corrections(
    db: &mut PgConnection,
    claim: Option<&str>,
    all: bool,
) -> Result<Vec<PgRow>> {
    let mut q = source(
        "series_corrections",
        &[
            "id",
            "claim_id",
            "reviewed_total",
            "credited",
            "due_on",
            "proposed_at",
            "responded_at",
            "withdrawn_at",
            "basis",
        ],
    );
    scope(&mut q, claim, all);
    rows(
        db,
        q.columns([
            "currency",
            "contract_version",
            "note",
            "dispute_note",
            "withdrawal_note",
            "accepted",
        ])
        .order_by(("s", "proposed_at"), Order::Desc)
        .order_by(("s", "id"), Order::Asc),
    )
    .await
}
pub(super) async fn slots(db: &mut PgConnection, claims: &[&str]) -> Result<Vec<PgRow>> {
    rows(
        db,
        source(
            "case_sessions",
            &["claim_id", "id", "starts_at", "ends_at", "released_at"],
        )
        .and_where(uuid_set("claim_id", claims))
        .and_where(Expr::col("superseded").not())
        .order_by(("s", "claim_id"), Order::Asc)
        .order_by(("s", "id"), Order::Asc),
    )
    .await
}
pub(super) async fn reserved(
    db: &mut PgConnection,
    claims: &[&str],
) -> Result<Vec<(String, String)>> {
    let (sql, args) = statement(
        source("series_approvals", &["claim_id", "id"])
            .and_where(uuid_set("claim_id", claims))
            .and_where(Expr::col("revoked_at").is_null())
            .limit(LIMIT as u64),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}
pub(super) async fn payments(db: &mut PgConnection, claims: &[&str]) -> Result<Vec<PgRow>> {
    rows(
        db,
        source(
            "series_payments",
            &["claim_id", "id", "invoice_id", "amount", "paid_at"],
        )
        .columns(["number", "active", "interim"])
        .expr_as(Expr::col("voided_at").is_not_null(), "voided")
        .and_where(uuid_set("claim_id", claims))
        .order_by(("s", "paid_at"), Order::Asc)
        .order_by(("s", "id"), Order::Asc),
    )
    .await
}
pub(super) async fn pending(db: &mut PgConnection, ids: &[&str]) -> Result<Vec<String>> {
    let (sql, args) = statement(
        source("case_requests", &["id"])
            .and_where(Expr::col("status").eq(Expr::Constant("pending".into())))
            .and_where(uuid_set("id", ids)),
    );
    Ok(sqlx::query_scalar_with(sql, args).fetch_all(db).await?)
}
pub(super) async fn notices(db: &mut PgConnection, ids: &[&str]) -> Result<Vec<PgRow>> {
    let null = || Expr::Keyword(Keyword::Null);
    let common = |table, name: &'static str, revoked| {
        let mut q = source(table, &["id", "claim_id", "basis"]);
        q.expr_as(Expr::Constant(name.into()), "source")
            .expr_as(Expr::col(revoked).is_not_null(), "revoked")
            .column("mine")
            .and_where(uuid_set("id", ids));
        q
    };
    let mut exception = common("series_exceptions", "exception", "revoked_at");
    exception
        .expr_as(null().cast_as("text"), "kind")
        .expr_as(null().cast_as("text"), "gross_amount")
        .expr_as(null().cast_as("text[]"), "credits")
        .expr_as(null().cast_as("boolean"), "accepted")
        .and_where(Expr::col("mine"));
    let series = common("series_approvals", "series", "revoked_at")
        .column("kind")
        .expr(text("gross_amount"))
        .expr(Expr::col("credited_payment_ids").cast_as("text[]"))
        .expr(null())
        .and_where(Expr::col("mine"))
        .take();
    let correction = common("series_corrections", "correction", "withdrawn_at")
        .expr(null())
        .expr(null())
        .expr(Expr::col("credited_payment_ids").cast_as("text[]"))
        .column("accepted")
        .take();
    let (sql, args) = statement(
        exception
            .union(UnionType::All, series)
            .union(UnionType::All, correction),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}
pub(super) async fn repayments(
    db: &mut PgConnection,
    ids: &[&str],
) -> Result<Vec<(String, String, bool)>> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::col(("p", "id")).cast_as("text"))
            .expr(Expr::col(("p", "correction_id")).cast_as("text"))
            .expr(Expr::col(("p", "voided_at")).is_not_null())
            .from_as(("private", "series_repayments"), "p")
            .join_as(
                JoinType::InnerJoin,
                ("private", "series_corrections"),
                "c",
                Expr::col(("c", "id")).equals(("p", "correction_id")),
            )
            .and_where(Expr::col(("c", "mine")))
            .and_where(Expr::col(("c", "withdrawn_at")).is_null())
            .and_where(
                Expr::col(("p", "id")).eq(sea_query::extension::postgres::PgFunc::any(
                    Expr::val(ids.iter().copied().map(String::from).collect::<Vec<_>>())
                        .cast_as("text[]")
                        .cast_as("uuid[]"),
                )),
            ),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}
