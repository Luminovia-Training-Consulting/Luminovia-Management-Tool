use super::{Cursor, PgConnection, PgRow, Result, decimal, register::Bill};
use crate::invoice_repository::builder::{statement, text, uuid, uuid_set};
use sea_query::{Expr, ExprTrait, Func, Order, Query, SelectStatement};
fn cast(value: &str, ty: &'static str) -> Expr {
    Expr::val(value.to_owned()).cast_as("text").cast_as(ty)
}
fn projection() -> SelectStatement {
    let mut q = Query::select();
    q.columns([
        "organisation_name",
        "number",
        "currency",
        "total_amount",
        "accepted_amount",
        "difference_reason",
        "review_reason",
        "pdf_name",
        "status",
        "version",
    ]);
    for col in [
        "id",
        "organisation_id",
        "issued_on",
        "due_on",
        "document_id",
        "document_version_id",
        "submitted_at",
        "reviewed_at",
        "invoice_id",
    ] {
        q.expr_as(text(col), col);
    }
    q.from(("private", "receivable_intakes")).take()
}
pub(super) async fn one(db: &mut PgConnection, key: &str) -> Result<Option<PgRow>> {
    let (s, a) = statement(projection().and_where(Expr::col("id").eq(uuid(key))));
    Ok(sqlx::query_with(s, a).fetch_optional(db).await?)
}
pub(super) async fn page(
    db: &mut PgConnection,
    status: Option<String>,
    cursor: Cursor,
) -> Result<Vec<PgRow>> {
    let mut q = projection();
    if let Some(value) = status {
        q.and_where(Expr::col("status").eq(value));
    }
    if let Some((at, key)) = cursor.at.zip(cursor.key) {
        q.and_where(
            Expr::tuple([Expr::col("submitted_at"), Expr::col("id")])
                .lt(Expr::tuple([cast(&at, "timestamptz"), uuid(&key)])),
        );
    }
    let (s, a) = statement(
        q.order_by(("receivable_intakes", "submitted_at"), Order::Desc)
            .order_by(("receivable_intakes", "id"), Order::Desc)
            .limit(cursor.limit as u64 + 1),
    );
    Ok(sqlx::query_with(s, a).fetch_all(db).await?)
}
pub(super) async fn pending(db: &mut PgConnection, ids: &[String]) -> Result<Vec<PgRow>> {
    let (s, a) = statement(
        Query::select()
            .expr(text("intake_id"))
            .expr(text("claim_id"))
            .expr(text("job_id"))
            .columns(["title", "accepted_charge"])
            .from(("private", "receivable_pending"))
            .and_where(uuid_set("intake_id", ids))
            .order_by(("receivable_pending", "intake_id"), Order::Asc)
            .order_by(("receivable_pending", "claim_id"), Order::Asc),
    );
    Ok(sqlx::query_with(s, a).fetch_all(db).await?)
}
pub(super) async fn approved(
    db: &mut PgConnection,
    ids: &[String],
) -> Result<Vec<(String, String)>> {
    let (s, a) = statement(
        Query::select()
            .expr(text("id"))
            .expr(text("claim_references"))
            .from(("private", "receivable_approved"))
            .and_where(uuid_set("id", ids)),
    );
    Ok(sqlx::query_as_with(s, a).fetch_all(db).await?)
}
pub(super) async fn prior(db: &mut PgConnection, key: &str) -> Result<Option<(String, String)>> {
    let (s, a) = statement(
        Query::select()
            .expr(text("id"))
            .column("submission_fingerprint")
            .from(("private", "receivable_submissions"))
            .and_where(Expr::col("submission_key").eq(uuid(key))),
    );
    Ok(sqlx::query_as_with(s, a).fetch_optional(db).await?)
}
pub(super) async fn submit(
    db: &mut PgConnection,
    org: &str,
    key: &str,
    fingerprint: String,
    bill: &Bill,
    accepted: i128,
    doc: &str,
) -> Result<String> {
    let (s, a) = statement(
        Query::insert()
            .into_table(("private", "receivable_submissions"))
            .columns([
                "organisation_id",
                "submitted_by",
                "submission_key",
                "submission_fingerprint",
                "number",
                "issued_on",
                "due_on",
                "currency",
                "total_amount",
                "accepted_amount",
                "difference_reason",
                "document_id",
                "document_version_id",
            ])
            .values_panic([
                uuid(org),
                Func::cust("auth.uid").into(),
                uuid(key),
                Expr::val(fingerprint),
                Expr::val(bill.number.clone()),
                cast(&bill.issued, "date"),
                cast(&bill.due, "date"),
                Expr::val(bill.currency.clone()),
                cast(&decimal(bill.total), "numeric"),
                cast(&decimal(accepted), "numeric"),
                Expr::val(bill.reason.clone()),
                uuid(doc),
                uuid(&bill.version),
            ])
            .returning(Query::returning().expr(text("id"))),
    );
    Ok(sqlx::query_scalar_with(s, a).fetch_one(db).await?)
}
pub(super) async fn reserve(db: &mut PgConnection, entry: &str, ids: &[String]) -> Result<u64> {
    // Validated bills contain one to fifty claims, reserved in one mutation.
    if ids.is_empty() {
        return Ok(0);
    }
    let (s, a) = statement(
        Query::insert()
            .into_table(("private", "receivable_reserve"))
            .columns(["claim_id", "intake_id"])
            .values_from_panic(ids.iter().map(|id| [uuid(id), uuid(entry)])),
    );
    Ok(sqlx::query_with(s, a).execute(db).await?.rows_affected())
}
pub(super) async fn review(db: &mut PgConnection) -> Result<Option<PgRow>> {
    let mut q = Query::select();
    q.columns([
        "status",
        "version",
        "number",
        "currency",
        "review_fingerprint",
    ]);
    for col in [
        "organisation_id",
        "issued_on",
        "due_on",
        "total_amount",
        "accepted_amount",
        "document_id",
        "document_version_id",
        "reviewed_by",
        "review_key",
    ] {
        q.expr_as(text(col), col);
    }
    let (s, a) = statement(
        q.expr_as(Func::cust("auth.uid").cast_as("text"), "reviewer")
            .from(("private", "receivable_review"))
            .lock_exclusive(),
    );
    Ok(sqlx::query_with(s, a).fetch_optional(db).await?)
}
pub(super) async fn claims(db: &mut PgConnection) -> Result<Vec<String>> {
    let (s, a) = statement(
        Query::select()
            .expr(text("claim_id"))
            .from(("private", "receivable_release"))
            .order_by("claim_id", Order::Asc),
    );
    Ok(sqlx::query_scalar_with(s, a).fetch_all(db).await?)
}
pub(super) async fn approving(db: &mut PgConnection) -> Result<bool> {
    let (s, a) = statement(
        Query::update()
            .table(("private", "receivable_review"))
            .value("status", "approving")
            .and_where(Expr::col("status").eq("pending")),
    );
    Ok(sqlx::query_with(s, a).execute(db).await?.rows_affected() == 1)
}
pub(super) struct Decision<'a> {
    pub status: &'a str,
    pub expected: i32,
    pub next: i32,
    pub at: String,
    pub request: String,
    pub hash: String,
    pub reason: Option<&'a str>,
    pub invoice: Option<String>,
    pub document: Option<&'a str>,
    pub version: Option<&'a str>,
    pub prior: &'a str,
}
pub(super) async fn finish(db: &mut PgConnection, d: Decision<'_>) -> Result<bool> {
    let optional = |id: Option<String>| Expr::val(id).cast_as("text").cast_as("uuid");
    let (s, a) = statement(
        Query::update()
            .table(("private", "receivable_review"))
            .value("status", d.status.to_owned())
            .value("version", d.next)
            .value("reviewed_at", cast(&d.at, "timestamptz"))
            .value("reviewed_by", Func::cust("auth.uid"))
            .value("review_key", uuid(&d.request))
            .value("review_fingerprint", d.hash)
            .value("review_reason", d.reason.map(str::to_owned))
            .value("invoice_id", optional(d.invoice))
            .value("document_id", optional(d.document.map(str::to_owned)))
            .value(
                "document_version_id",
                optional(d.version.map(str::to_owned)),
            )
            .and_where(Expr::col("version").eq(d.expected))
            .and_where(Expr::col("status").eq(d.prior.to_owned())),
    );
    Ok(sqlx::query_with(s, a).execute(db).await?.rows_affected() == 1)
}
pub(super) async fn release(db: &mut PgConnection, key: &str) -> Result<()> {
    let (s, a) = statement(
        Query::delete()
            .from_table(("private", "receivable_release"))
            .and_where(Expr::col("intake_id").eq(uuid(key))),
    );
    sqlx::query_with(s, a).execute(db).await?;
    Ok(())
}
