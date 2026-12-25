//! Invoice history reads in the caller's authorized snapshot.
use super::{MAX_PAYMENTS, Page, ReadError};
use crate::invoice_repository::builder::{statement, text, uuid, uuid_set};
use sea_query::{Expr, ExprTrait, Order, Query, SelectStatement};
use sqlx::{PgConnection, Row, postgres::PgRow};

pub(super) struct Invoice {
    pub id: String,
    pub user_id: String,
    pub display_name: Option<String>,
    pub number: String,
    pub issued_on: String,
    pub due_on: String,
    pub currency: String,
    pub total_amount: String,
    pub status: String,
    pub document_version_id: String,
    pub created_at: String,
    pub note: String,
    pub labels: Vec<String>,
}

impl TryFrom<PgRow> for Invoice {
    type Error = sqlx::Error;
    fn try_from(row: PgRow) -> Result<Self, Self::Error> {
        Ok(Self {
            id: row.try_get("id")?,
            user_id: row.try_get("user_id")?,
            display_name: row.try_get("display_name")?,
            number: row.try_get("number")?,
            issued_on: row.try_get("issued_on")?,
            due_on: row.try_get("due_on")?,
            currency: row.try_get("currency")?,
            total_amount: row.try_get("total_amount")?,
            status: row.try_get("status")?,
            document_version_id: row.try_get("document_version_id")?,
            created_at: row.try_get("created_at")?,
            note: row.try_get("note")?,
            labels: row.try_get("labels")?,
        })
    }
}
#[derive(Default, Clone, Copy)]
pub(super) struct InvoiceFilter<'a> {
    pub status: Option<&'a str>,
    pub currency: Option<&'a str>,
}

fn page_query(
    owner: Option<&str>,
    invoice: Option<&str>,
    filter: InvoiceFilter<'_>,
    page: &Page,
    limit: u64,
) -> SelectStatement {
    let mut q = Query::select();
    for col in [
        "id",
        "user_id",
        "issued_on",
        "due_on",
        "total_amount",
        "status",
        "document_version_id",
        "created_at",
    ] {
        q.expr_as(text(col), col);
    }
    q.columns(["display_name", "number", "currency", "note", "labels"])
        .from(("private", "book_invoices"));
    if let Some(owner) = owner {
        q.and_where(Expr::col("user_id").eq(uuid(owner)));
    }
    if let Some(key) = invoice {
        q.and_where(Expr::col("id").eq(uuid(key)));
    }
    if let Some(status) = filter.status {
        q.and_where(text("status").eq(Expr::val(status.to_owned())));
    }
    if let Some(currency) = filter.currency {
        q.and_where(Expr::col("currency").eq(Expr::val(currency.to_owned())));
    }
    if let (Some(at), Some(key)) = (&page.p_before_at, &page.p_before_id) {
        let ts = Expr::val(at.clone()).cast_as("text").cast_as("timestamptz");
        q.and_where(
            Expr::col("created_at")
                .lt(ts.clone())
                .or(Expr::col("created_at")
                    .eq(ts)
                    .and(Expr::col("id").gt(uuid(key)))),
        );
    }
    q.order_by("created_at", Order::Desc)
        .order_by("id", Order::Asc)
        .limit(limit)
        .take()
}
pub(super) async fn invoices(
    db: &mut PgConnection,
    owner: Option<&str>,
    invoice: Option<&str>,
    filter: InvoiceFilter<'_>,
    page: &Page,
    limit: u64,
) -> Result<Vec<Invoice>, ReadError> {
    let (sql, args) = statement(&page_query(owner, invoice, filter, page, limit));
    Ok(sqlx::query_with(sql, args)
        .try_map(Invoice::try_from)
        .fetch_all(db)
        .await?)
}
pub(super) async fn documents(
    db: &mut PgConnection,
    versions: &[&str],
) -> Result<Vec<(String, String)>, ReadError> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .expr(text("document_id"))
            .from(("private", "book_documents"))
            .and_where(uuid_set("id", versions)),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}
pub(super) async fn claims(
    db: &mut PgConnection,
    ids: &[&str],
) -> Result<Vec<(String, String)>, ReadError> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("invoice_id"))
            .expr(text("claim_id"))
            .from(("private", "book_items"))
            .and_where(uuid_set("invoice_id", ids))
            .limit(MAX_PAYMENTS as u64 + 1),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}
pub(super) async fn payments(
    db: &mut PgConnection,
    ids: &[&str],
) -> Result<Vec<(String, String, String)>, ReadError> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("invoice_id"))
            .expr(text("amount"))
            .expr(text("paid_at"))
            .from(("private", "book_receipts"))
            .and_where(uuid_set("invoice_id", ids))
            .and_where(Expr::col("voided_at").is_null())
            .limit(MAX_PAYMENTS as u64 + 1),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}
pub(super) async fn authorize(
    db: &mut PgConnection,
    invoice: &str,
    actor: &str,
) -> Result<(), ReadError> {
    let grant = Query::select()
        .column("permission")
        .from(("private", "reader_grants"))
        .and_where(Expr::col("permission").eq(Expr::Constant("finance.manage".into())))
        .take();
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "book_invoices"))
            .and_where(Expr::col("id").eq(uuid(invoice)))
            .and_where(Expr::col("user_id").eq(uuid(actor)).or(Expr::exists(grant))),
    );
    sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .ok_or(ReadError::Denied)?;
    Ok(())
}
pub(super) type Event = (
    String,
    String,
    String,
    String,
    String,
    Option<String>,
    String,
    Option<String>,
    Option<String>,
);
pub(super) async fn events(db: &mut PgConnection, invoice: &str) -> Result<Vec<Event>, ReadError> {
    let field = |name: &'static str| Expr::col(("r", name)).cast_as("text");
    let (sql, args) = statement(
        Query::select()
            .expr(field("id"))
            .expr(field("amount"))
            .column(("r", "currency"))
            .expr(field("paid_at"))
            .column(("r", "reference"))
            .column(("p", "display_name"))
            .expr(field("created_at"))
            .expr(field("voided_at"))
            .column(("r", "void_reason"))
            .from_as(("private", "book_receipts"), "r")
            .join_as(
                sea_query::JoinType::LeftJoin,
                ("private", "invoice_payment_recorders"),
                "p",
                Expr::col(("p", "payment_id")).equals(("r", "id")),
            )
            .and_where(Expr::col(("r", "invoice_id")).eq(uuid(invoice)))
            .order_by(("r", "created_at"), Order::Asc)
            .order_by(("r", "id"), Order::Asc)
            .limit(MAX_PAYMENTS as u64 + 1),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}
#[test]
fn filters_use_indexed_keys_and_bound_cursors() {
    let page = Page {
        p_before_at: Some("cursor".into()),
        p_before_id: Some("identifier".into()),
        ..Page::default()
    };
    let filter = InvoiceFilter {
        status: Some("paid"),
        currency: Some("EUR"),
    };
    let query = statement(&page_query(Some("customer"), None, filter, &page, 25))
        .0
        .0;
    for value in ["cursor", "identifier", "customer", "paid", "EUR"] {
        assert!(!query.contains(value));
    }
    assert!(query.contains(r#""user_id" ="#));
    assert!(query.contains(r#"CAST("status" AS text) ="#));
    assert!(query.contains(r#""currency" ="#));
    assert!(query.contains(r#""created_at" <"#));
    assert!(query.contains(r#""id" >"#));
    assert!(query.contains(r#"ORDER BY "created_at" DESC, "id" ASC"#));
}
