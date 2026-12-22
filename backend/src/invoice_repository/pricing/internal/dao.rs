//! Batch writes use ordered bound vectors and compare both amount and
//! calculation, so concurrent fee-only edits cannot overwrite each other.
use super::{ReadError, Result, Writes};
use crate::invoice_repository::builder::SelectFromChecked as _;
use crate::invoice_repository::builder::statement;
use jiff::Timestamp;
use sea_query::{Expr, ExprTrait, Func, IntoIden, Order, Query, TableRef};
use sqlx::PgConnection;

fn unpack(values: Vec<String>) -> Expr {
    Func::cust("unnest")
        .arg(Expr::val(values).cast_as("text[]"))
        .into()
}
fn plans(values: Vec<Option<String>>) -> Expr {
    Expr::from(
        Func::cust("nullif")
            .arg(unpack(
                values.into_iter().map(Option::unwrap_or_default).collect(),
            ))
            .arg(""),
    )
    .cast_as("jsonb")
}
pub(super) async fn persist(
    db: &mut PgConnection,
    rows: Writes,
    insert: bool,
) -> Result<Vec<String>> {
    if rows.ids.is_empty() {
        return Ok(rows.ids);
    }
    let mut source = Query::select();
    source
        .expr_as(unpack(rows.ids.clone()).cast_as("uuid"), "target")
        .expr_as(unpack(rows.amounts).cast_as("numeric"), "price")
        .expr_as(plans(rows.plans), "plan");
    let at = Expr::val(Timestamp::now().to_string())
        .cast_as("text")
        .cast_as("timestamptz");
    let (sql, args) = if insert {
        source.expr(at).order_by("target", Order::Asc);
        statement(
            Query::insert()
                .into_table(("private", "price_revenue"))
                .columns(["job_id", "amount", "calculation", "updated_at"])
                .select_from_checked(source),
        )
    } else {
        source
            .expr_as(
                unpack(
                    rows.expected
                        .into_iter()
                        .collect::<Option<Vec<_>>>()
                        .ok_or(ReadError::Invalid)?,
                )
                .cast_as("numeric"),
                "expected",
            )
            .expr_as(plans(rows.previous), "prior");
        let matches = Expr::col("calculation")
            .eq(Expr::col(("x", "prior")))
            .or(Expr::col("calculation")
                .is_null()
                .and(Expr::col(("x", "prior")).is_null()));
        statement(
            Query::update()
                .table(("private", "price_revenue"))
                .value("amount", Expr::col(("x", "price")))
                .value("calculation", Expr::col(("x", "plan")))
                .value("updated_at", at)
                .from(TableRef::SubQuery(Box::new(source), "x".into_iden()))
                .and_where(Expr::col("job_id").equals(("x", "target")))
                .and_where(Expr::col("amount").equals(("x", "expected")))
                .and_where(matches),
        )
    };
    if sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected()
        != rows.ids.len() as u64
    {
        return Err(ReadError::Conflict);
    }
    Ok(rows.ids)
}
