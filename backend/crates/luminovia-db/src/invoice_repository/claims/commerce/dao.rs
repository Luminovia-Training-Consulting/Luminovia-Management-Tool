//! The native producer is usable only with the matching active webhook.
//! Checking the hook and setting the batch marker share a single statement.
use super::{PgConnection, Result, STALE, source::Source};
use crate::invoice_repository::builder::SelectFromChecked as _;
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Func, Query, extension::postgres::PgExpr};

pub(super) async fn begin(db: &mut PgConnection, source: &Source, batch: String) -> Result<String> {
    let hook = format!("company_accounting_webhook_{}", source.name);
    let prefix = Expr::val(format!("Luminovia Rust {hook} "))
        .concatenate(Expr::from(Func::cust("pg_catalog.session_user")).cast_as("text"))
        .concatenate(" v1 ");
    let description = Func::cust("pg_catalog.obj_description")
        .arg(Expr::col("oid"))
        .arg("pg_trigger");
    let trigger = Query::select()
        .column("oid")
        .from(("pg_catalog", "pg_trigger"))
        .and_where(Expr::col("tgrelid").eq(Func::cust("pg_catalog.to_regclass").arg(source.table)))
        .and_where(Expr::col("tgname").eq(Expr::val(hook).cast_as("name")))
        .and_where(Expr::col("tgenabled").cast_as("text").eq("O"))
        .and_where(Expr::from(
            Func::cust("pg_catalog.starts_with")
                .arg(description)
                .arg(prefix),
        ))
        .take();
    let (sql, args) = statement(
        Query::select()
            .expr(
                Func::cust("set_config")
                    .arg("luminovia.commerce_batch")
                    .arg(batch)
                    .arg(true),
            )
            .from(("private", "receivable_actor"))
            .and_where(Expr::col("route").is_in([source.route, source.alternate]))
            .and_where(
                Expr::from(Func::cust("pg_catalog.current_user"))
                    .cast_as("text")
                    .eq("authenticated"),
            )
            .and_where(Expr::from(Func::cust("pg_catalog.pg_trigger_depth")).eq(0))
            .and_where(Expr::exists(trigger)),
    );
    sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?
        .ok_or(STALE)
}

pub(super) async fn enqueue(db: &mut PgConnection, kind: &'static str, batch: &str) -> Result<()> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("invoice_id"))
            .from(("private", "commerce_entry"))
            .and_where(Expr::col("event_type").eq(kind)),
    );
    let invoice: String = sqlx::query_scalar_with(sql, args)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(STALE)?;
    let recipients = Query::select()
        .expr(uuid(batch))
        .column("subscription_id")
        .expr(uuid(&invoice))
        .expr(Expr::val(kind))
        .from(("private", "commerce_eligible"))
        .take();
    let mut insert = Query::insert();
    insert
        .into_table(("private", "commerce_deliveries"))
        .columns(["event_id", "subscription_id", "invoice_id", "event_type"])
        .select_from_checked(recipients);
    let (sql, args) = statement(&insert);
    let result = sqlx::query_with(sql, args).execute(&mut *db).await?;
    if result.rows_affected() > 0 {
        crate::storage::emit_pg_notify(&mut *db, "luminovia_webhook_queue", "commerce").await?;
    }
    Ok(())
}
