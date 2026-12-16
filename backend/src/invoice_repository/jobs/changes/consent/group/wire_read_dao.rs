use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Order, Query};
use sqlx::{PgConnection, postgres::PgRow};

pub(super) async fn existing(db: &mut PgConnection, run: &str) -> Result<Vec<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("group_id"))
            .column("run_id")
            .from(("private", "change_details"))
            .and_where(Expr::col("run_id").eq(run.to_owned()))
            .and_where(Expr::col("group_id").eq(Expr::col("id")))
            .limit(50001),
    );
    sqlx::query_with(sql, args).fetch_all(db).await
}

pub(super) async fn other_claims(
    db: &mut PgConnection,
    claim: &str,
) -> Result<Vec<String>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .from(("private", "replan_claims"))
            .and_where(Expr::col("id").ne(uuid(claim)))
            .order_by("id", Order::Asc)
            .limit(21),
    );
    sqlx::query_scalar_with(sql, args).fetch_all(db).await
}

pub(super) async fn unfilled(db: &mut PgConnection) -> Result<bool, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "replan_jobs"))
            .and_where(Expr::col("status").ne(Expr::Constant("filled".into())))
            .limit(1),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

#[derive(Clone, Copy)]
pub(super) enum Gate {
    Platform,
    Company,
    Premium,
}

pub(super) async fn lock(db: &mut PgConnection, gate: Gate) -> Result<bool, sqlx::Error> {
    let (table, column) = match gate {
        Gate::Platform => ("catalogue_lms_platform", "enabled"),
        Gate::Company => ("replan_company", "id"),
        Gate::Premium => ("replan_premium", "organisation_id"),
    };
    let (sql, args) = statement(
        Query::select()
            .column(column)
            .from(("private", table))
            .lock_shared(),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}
