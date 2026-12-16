use super::{BAD, PgConnection, Result};
use crate::invoice_repository::{
    builder::{statement, text, uuid},
    context_dao::Lock,
};
use sea_query::{Expr, ExprTrait, Func, Query};
use sqlx::postgres::PgRow;
pub(super) async fn invoice(db: &mut PgConnection, key: &str) -> Result<PgRow> {
    let invoices = ("private", "billing_invoices");
    let (sql, args) = statement(
        Query::select()
            .expr(Lock::column("invoice:", "user_id"))
            .from(invoices)
            .and_where(Expr::col("id").eq(uuid(key))),
    );
    sqlx::query_with(sql, args)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(BAD)?;
    let (sql, args) = statement(
        Query::select()
            .expr(text("user_id"))
            .column("status")
            .expr(text("total_amount"))
            .column("currency")
            .expr(Expr::col("series_approval_id").is_not_null())
            .column("note")
            .expr(Expr::col("reviewed_by").eq(Func::cust("auth.uid")))
            .from(invoices)
            .and_where(Expr::col("id").eq(uuid(key)))
            .lock_exclusive(),
    );
    sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .ok_or(BAD)
}

pub(super) async fn void_target(db: &mut PgConnection, key: &str) -> Result<String> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("invoice_id"))
            .expr(
                Func::cust("set_config")
                    .arg("luminovia.void_payment")
                    .arg(text("id"))
                    .arg(true),
            )
            .from(("private", "billing_payments"))
            .and_where(Expr::col("id").eq(uuid(key))),
    );
    sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?
        .ok_or(BAD)
}

pub(super) async fn labels(db: &mut PgConnection, key: &str) -> Result<Option<Vec<String>>> {
    let (sql, args) = statement(
        Query::select()
            .column("labels")
            .from(("private", "billing_labels"))
            .and_where(Expr::col("id").eq(uuid(key)))
            .lock_exclusive(),
    );
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?)
}

pub(super) async fn save_labels(db: &mut PgConnection, key: &str, values: Vec<&str>) -> Result<()> {
    sqlx::query(crate::invoice_repository::business_activity::REVIEWED_UPDATED_BILLING_LABELS)
        .bind(values)
        .bind(key)
        .execute(&mut *db)
        .await?;
    sqlx::query(crate::admin_activity::BILLING_LABEL_AUDIT)
        .bind(key)
        .execute(db)
        .await?;
    Ok(())
}

pub(super) async fn refresh_notice(
    db: &mut PgConnection,
    owner: &str,
    kind: &str,
    key: &str,
    at: String,
) -> Result<bool> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "billing_notices"))
            .value("read_at", Expr::null())
            .value(
                "created_at",
                Expr::val(at).cast_as("text").cast_as("timestamptz"),
            )
            .and_where(Expr::col("user_id").eq(uuid(owner)))
            .and_where(Expr::col("kind").eq(kind.to_owned()))
            .and_where(Expr::col("resource_id").eq(uuid(key))),
    );
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected()
        != 0)
}

pub(super) async fn status(
    db: &mut PgConnection,
    key: &str,
    current: &str,
    next: &str,
    note: Option<&str>,
) -> Result<bool> {
    use crate::invoice_repository::business_activity as journal;
    let n = if let Some(note) = note {
        sqlx::query(journal::REVIEWED_UPDATED_BILLING_INVOICES)
            .bind(next)
            .bind(note)
            .bind(key)
            .bind(current)
            .bind(crate::invoice_repository::period::write_time())
            .execute(db)
            .await?
    } else {
        sqlx::query(journal::REVIEWED_UPDATED_BILLING_INVOICES_2)
            .bind(next)
            .bind(key)
            .bind(current)
            .execute(db)
            .await?
    };
    Ok(n.rows_affected() == 1)
}

pub(super) async fn has_payments(db: &mut PgConnection, key: &str) -> Result<bool> {
    let active = Query::select()
        .column("id")
        .from(("private", "billing_payments"))
        .and_where(Expr::col("invoice_id").eq(uuid(key)))
        .and_where(Expr::col("voided_at").is_null())
        .limit(1)
        .to_owned();
    let (sql, args) = statement(Query::select().expr(Expr::exists(active)));
    Ok(sqlx::query_scalar_with(sql, args).fetch_one(db).await?)
}

pub(super) async fn review_lines(db: &mut PgConnection, key: &str, approved: bool) -> Result<u64> {
    Ok(
        sqlx::query(crate::invoice_repository::business_activity::REVIEWED_UPDATED_BILLING_LINES)
            .bind(approved)
            .bind(key)
            .execute(db)
            .await?
            .rows_affected(),
    )
}

pub(super) async fn prior(
    db: &mut PgConnection,
    token: &str,
) -> Result<Option<(String, String, String, String, String)>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .expr(text("invoice_id"))
            .expr(text("amount"))
            .expr(text("paid_at"))
            .column("reference")
            .from(("private", "billing_payments"))
            .and_where(Expr::col("recorded_by").eq(Func::cust("auth.uid")))
            .and_where(Expr::col("client_id").eq(uuid(token))),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_optional(db).await?)
}

pub(super) async fn payments(
    db: &mut PgConnection,
    key: &str,
) -> Result<Vec<(String, String, String, String)>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("amount"))
            .expr(text("paid_at"))
            .columns(["reference", "currency"])
            .from(("private", "billing_payments"))
            .and_where(Expr::col("invoice_id").eq(uuid(key)))
            .and_where(Expr::col("voided_at").is_null())
            .limit(super::LIMIT as u64),
    );
    super::bounded(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn record(
    db: &mut PgConnection,
    key: &str,
    amount: String,
    currency: &str,
    at: String,
    reference: &str,
    token: &str,
) -> Result<String> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "billing_new"))
            .columns([
                "invoice_id",
                "amount",
                "currency",
                "paid_at",
                "reference",
                "recorded_by",
                "client_id",
            ])
            .values_panic([
                uuid(key),
                Expr::val(amount).cast_as("text").cast_as("numeric"),
                Expr::val(currency.to_owned()),
                Expr::val(at).cast_as("text").cast_as("timestamptz"),
                Expr::val(reference.to_owned()),
                Func::cust("auth.uid").into(),
                uuid(token),
            ])
            .returning(Query::returning().expr(text("id"))),
    );
    Ok(sqlx::query_scalar_with(sql, args).fetch_one(db).await?)
}

pub(super) async fn credited(db: &mut PgConnection, key: &str) -> Result<bool> {
    use sea_query::extension::postgres::PgExpr;
    let ids = Expr::val(vec![key.to_owned()])
        .cast_as("text[]")
        .cast_as("uuid[]");
    let corrections = Query::select()
        .expr(Expr::val(1))
        .from(("private", "billing_corrections"))
        .and_where(Expr::col("credited_payment_ids").contains(ids))
        .take();
    let credits = Query::select()
        .expr(Expr::val(1))
        .from(("private", "billing_credits"))
        .and_where(Expr::col("payment_id").eq(uuid(key)))
        .take();
    let (sql, args) =
        statement(Query::select().expr(Expr::exists(corrections).or(Expr::exists(credits))));
    Ok(sqlx::query_scalar_with(sql, args).fetch_one(db).await?)
}

pub(super) async fn void_state(
    db: &mut PgConnection,
    key: &str,
    invoice: &str,
) -> Result<Option<(bool, Option<bool>, Option<String>)>> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::col("voided_at").is_not_null())
            .expr(Expr::col("voided_by").eq(Func::cust("auth.uid")))
            .column("void_reason")
            .from(("private", "billing_payments"))
            .and_where(Expr::col("id").eq(uuid(key)))
            .and_where(Expr::col("invoice_id").eq(uuid(invoice))),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_optional(db).await?)
}

pub(super) async fn void(
    db: &mut PgConnection,
    key: &str,
    reason: &str,
    at: String,
) -> Result<bool> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "billing_void"))
            .value(
                "voided_at",
                Expr::val(at).cast_as("text").cast_as("timestamptz"),
            )
            .value("voided_by", Func::cust("auth.uid"))
            .value("void_reason", reason.to_owned())
            .and_where(Expr::col("id").eq(uuid(key)))
            .and_where(Expr::col("voided_at").is_null()),
    );
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected()
        == 1)
}
