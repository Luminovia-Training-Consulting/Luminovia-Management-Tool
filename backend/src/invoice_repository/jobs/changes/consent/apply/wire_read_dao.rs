use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, Func, Order, Query};
use sqlx::{PgConnection, Result};

/// Record the readiness event under the transaction's authenticated actor.
pub(super) async fn ready_event(db: &mut PgConnection, run: &str, details: String) -> Result<()> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "replan_ready_events"))
            .columns(["course_run_id", "actor_id", "action", "details"])
            .values_panic([
                uuid(run),
                Func::cust("auth.uid").into(),
                Expr::Constant("assignment_amendment".into()),
                Expr::val(details).cast_as("text").cast_as("jsonb"),
            ]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn lock_slots(db: &mut PgConnection) -> Result<()> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "replan_slots"))
            .and_where(Expr::col("released_at").is_null())
            .order_by("id", Order::Asc)
            .lock_exclusive(),
    );
    sqlx::query_with(sql, args).fetch_all(db).await?;
    Ok(())
}

pub(super) async fn ledger(
    db: &mut PgConnection,
    amendment: &str,
    claim: &str,
    organisation: &str,
    currency: &str,
    amounts: [String; 7],
) -> Result<()> {
    let [gross, budget, rate, total, platform, platform_total, share] = amounts;
    let numeric = |value: String| Expr::val(value).cast_as("text").cast_as("numeric");
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "replan_ledger"))
            .columns([
                "amendment_id",
                "claim_id",
                "organisation_id",
                "currency",
                "gross_amount",
                "gross_total_amount",
                "lecturer_net_amount",
                "lecturer_net_total_amount",
                "platform_amount",
                "platform_total_amount",
                "platform_percent",
            ])
            .values_panic([
                uuid(amendment).into(),
                uuid(claim).into(),
                uuid(organisation).into(),
                Expr::val(currency.to_owned()).into(),
                numeric(gross).into(),
                numeric(budget).into(),
                numeric(rate).into(),
                numeric(total).into(),
                numeric(platform).into(),
                numeric(platform_total).into(),
                numeric(share).into(),
            ]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
