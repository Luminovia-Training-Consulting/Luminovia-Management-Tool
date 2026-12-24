//! SeaQuery reads for expense options and invoice choices.
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Order, Query};
use sqlx::PgConnection;
use std::sync::OnceLock;

static HAS_JOB_CUSTOMER_NAME: OnceLock<bool> = OnceLock::new();
pub(super) async fn claims(db: &mut PgConnection) -> Result<Vec<(String, String)>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .column("title")
            .from_as(("private", "expense_assignments"), "c")
            .order_by(("c", "created_at"), Order::Desc)
            .order_by(("c", "id"), Order::Asc)
            .limit(200),
    );
    sqlx::query_as_with(sql, args).fetch_all(db).await
}
pub(super) async fn invoices(
    db: &mut PgConnection,
    id: &str,
    limit: i64,
) -> Result<Vec<(String, String)>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .column("number")
            .from_as(("private", "expense_invoices"), "i")
            .and_where(Expr::col(("i", "expense_id")).eq(uuid(id)))
            .order_by(("i", "issued_on"), Order::Desc)
            .order_by(("i", "id"), Order::Asc)
            .limit(limit as u64),
    );
    sqlx::query_as_with(sql, args).fetch_all(db).await
}

pub(super) async fn actor(
    db: &mut PgConnection,
) -> Result<Option<(bool, bool, String, bool)>, sqlx::Error> {
    if let Some(&has_column) = HAS_JOB_CUSTOMER_NAME.get() {
        let (sql, args) = statement(
            Query::select()
                .columns(["finance", "personal", "time_zone"])
                .from(("private", "expense_actor")),
        );
        let row: Option<(bool, bool, String)> =
            sqlx::query_as_with(sql, args).fetch_optional(db).await?;
        return Ok(
            row.map(|(finance, personal, time_zone)| (finance, personal, time_zone, has_column))
        );
    }
    let column = Query::select()
        .column("attname")
        .from(("pg_catalog", "pg_attribute"))
        .and_where(
            Expr::col("attrelid").eq(Expr::val("private.expense_selection")
                .cast_as("text")
                .cast_as("regclass")),
        )
        .and_where(Expr::col("attname").eq(Expr::val("job_customer_name").cast_as("name")))
        .and_where(Expr::col("attisdropped").eq(false))
        .take();
    let (sql, args) = statement(
        Query::select()
            .columns(["finance", "personal", "time_zone"])
            .expr(Expr::exists(column))
            .from(("private", "expense_actor")),
    );
    let row: Option<(bool, bool, String, bool)> =
        sqlx::query_as_with(sql, args).fetch_optional(db).await?;
    if let Some((_, _, _, has_column)) = row {
        let _ = HAS_JOB_CUSTOMER_NAME.set(has_column);
    }
    Ok(row)
}

pub(super) async fn slots(
    db: &mut PgConnection,
    ids: &[&str],
    visit: impl FnMut(super::PgRow) -> super::Result<()>,
) -> super::Result<()> {
    use crate::invoice_repository::{builder::uuid_set, period::visit_limited};
    let (sql, args) = statement(
        Query::select()
            .expr(text("claim_id"))
            .expr(text("id"))
            .expr(text("starts_at"))
            .from(("private", "expense_slots"))
            .and_where(uuid_set("claim_id", ids))
            .order_by(("expense_slots", "starts_at"), Order::Asc)
            .order_by(("expense_slots", "id"), Order::Asc)
            .limit(super::LIMIT as u64),
    );
    visit_limited(db, sqlx::query_with(sql, args), visit).await
}
pub(super) async fn report(
    db: &mut PgConnection,
    split_names: bool,
    p: &super::Filters,
) -> super::Result<Vec<super::PgRow>> {
    let mut q = Query::select();
    for name in [
        "id",
        "claim_id",
        "lecturer_id",
        "lecturer_name",
        "customer_id",
        "customer_name",
        "course_run_id",
        "session_id",
        "session_starts_at",
        "state",
        "revision",
        "category",
        "spent_on",
        "description",
        "currency",
        "requested_amount",
        "approved_amount",
        "receipt_version_id",
        "original_name",
        "review_note",
        "invoice_id",
        "number",
        "invoice_status",
        "paid_on",
        "payment_reference",
        "title",
    ] {
        if name == "revision" {
            q.column(name);
        } else {
            q.expr_as(text(name), name);
        }
    }
    let fallback = if split_names {
        text("job_customer_name")
    } else {
        Expr::val(None::<String>).cast_as("text")
    };
    let date = |value: &str| Expr::val(value.to_owned()).cast_as("text").cast_as("date");
    q.expr_as(fallback, "job_customer_name")
        .from(("private", "expense_selection"))
        .and_where(Expr::col("spent_on").between(date(&p.p_from), date(&p.p_through)));
    for (column, filter) in [("state", &p.p_state), ("currency", &p.p_currency)] {
        if let Some(value) = filter {
            q.and_where(Expr::col(column).eq(value.clone()));
        }
    }
    for (column, filter) in [
        ("claim_id", &p.p_assignment),
        ("lecturer_id", &p.p_lecturer),
        ("customer_id", &p.p_customer),
        ("course_run_id", &p.p_course),
    ] {
        if let Some(value) = filter {
            q.and_where(Expr::col(column).eq(uuid(&super::id(value)?)));
        }
    }
    let (sql, args) = statement(
        q.order_by(("expense_selection", "spent_on"), Order::Desc)
            .order_by(("expense_selection", "id"), Order::Asc)
            .limit(5001),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}
