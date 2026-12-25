use super::{Invoice, Item, Request, decimal};
use crate::invoice_repository::builder::SelectFromChecked as _;
use crate::invoice_repository::{
    activity_dao::{business, business_write, wire},
    builder::{statement, text, uuid},
};
use sea_query::{Expr, ExprTrait, Func, Query, WithQuery};
use sqlx::PgConnection;
use std::sync::LazyLock;
fn invoice_query(
    req: &Request,
    invoice: &Invoice,
    exception: Option<&String>,
    series: Option<&String>,
) -> WithQuery {
    let optional =
        |value: Option<&String>| Expr::val(value.cloned()).cast_as("text").cast_as("uuid");
    let date = |value: &str| Expr::val(value.to_owned()).cast_as("text").cast_as("date");
    let q = Query::insert()
        .into_table(("private", "submission_write_invoice"))
        .columns([
            "user_id",
            "number",
            "issued_on",
            "due_on",
            "currency",
            "total_amount",
            "document_version_id",
            "client_id",
            "exception_approval_id",
            "series_approval_id",
        ])
        .values_panic([
            crate::invoice_repository::builder::auth_uid(),
            Expr::val(req.number.clone()),
            date(&req.issued),
            date(&invoice.due),
            Expr::val(invoice.currency.clone()),
            Expr::val(decimal(invoice.amount))
                .cast_as("text")
                .cast_as("numeric"),
            uuid(&req.version),
            uuid(&req.client),
            optional(exception),
            optional(series),
        ])
        .returning_col("id")
        .take();
    business_write(
        q,
        business("invoices", "created", Expr::col(("c", "id"))),
        Some(Query::select().expr(text("id")).take()),
    )
}
pub(super) async fn create(
    db: &mut PgConnection,
    req: &Request,
    invoice: &Invoice,
    exception: Option<&String>,
    series: Option<&String>,
) -> sqlx::Result<String> {
    let (s, a) = statement(&invoice_query(req, invoice, exception, series));
    sqlx::query_scalar_with(s, a).fetch_one(db).await
}
fn item_query(key: &str, items: &[Item]) -> WithQuery {
    let mut claims = Vec::with_capacity(items.len());
    let mut amendments = Vec::with_capacity(items.len());
    let mut present = Vec::with_capacity(items.len());
    let mut interim = Vec::with_capacity(items.len());
    for item in items {
        claims.push(item.claim.clone());
        amendments.push(item.amendment.clone().unwrap_or_default());
        present.push(item.amendment.is_some());
        interim.push(item.interim);
    }
    let array = |values: Expr, ty: &'static str| Func::cust("unnest").arg(values.cast_as(ty));
    let rows = Query::select()
        .expr_as(array(Expr::val(claims), "text[]"), "claim")
        .expr_as(array(Expr::val(amendments), "text[]"), "amendment")
        .expr_as(array(Expr::val(present), "boolean[]"), "has_amendment")
        .expr_as(array(Expr::val(interim), "boolean[]"), "interim")
        .take();
    let amendment: Expr = Expr::case(
        Expr::col("has_amendment"),
        Expr::col("amendment").cast_as("uuid"),
    )
    .into();
    let source = Query::select()
        .expr(uuid(key))
        .expr(Expr::col("claim").cast_as("uuid"))
        .expr(amendment)
        .column("interim")
        .from_subquery(rows, "lines")
        .take();
    let write = Query::insert()
        .into_table(("private", "submission_write_items"))
        .columns(["invoice_id", "claim_id", "amendment_id", "interim"])
        .select_from_checked(source)
        .returning(Query::returning().expr(Expr::Constant(1.into())))
        .take();
    business_write(write, business("invoice_items", "created", uuid(key)), None)
}
pub(super) async fn lines(db: &mut PgConnection, key: &str, items: &[Item]) -> sqlx::Result<u64> {
    let (s, a) = statement(&item_query(key, items));
    Ok(sqlx::query_with(s, a).execute(db).await?.rows_affected())
}
pub fn invoice_item_statement() -> &'static str {
    static SQL: LazyLock<String> = LazyLock::new(|| wire(item_query("", &[])));
    &SQL
}
fn sample() -> (Request, Invoice) {
    (
        Request {
            number: String::new(),
            version: String::new(),
            issued: String::new(),
            client: String::new(),
            source: super::Source::Series(String::new()),
        },
        Invoice {
            amount: 0,
            currency: String::new(),
            due: String::new(),
            items: vec![],
            credits: vec![],
            audit: serde_json::Value::Null,
        },
    )
}
pub fn invoice_create_statement() -> &'static str {
    static SQL: LazyLock<String> = LazyLock::new(|| {
        let (req, invoice) = sample();
        wire(invoice_query(&req, &invoice, None, None))
    });
    &SQL
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn approval_paths_use_the_same_signed_statement() {
        let (mut req, invoice) = sample();
        req.number = "Private invoice".into();
        let id = "approval".to_string();
        for (a, b) in [(Some(&id), None), (None, Some(&id))] {
            assert_eq!(
                wire(invoice_query(&req, &invoice, a, b)),
                invoice_create_statement()
            );
        }
        assert_eq!(
            wire(item_query("private_key", &[])),
            invoice_item_statement()
        );
    }
}
