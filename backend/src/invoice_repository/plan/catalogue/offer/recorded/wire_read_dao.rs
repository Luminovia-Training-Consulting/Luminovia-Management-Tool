use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, Func, JoinType, Query};
use sqlx::{PgConnection, postgres::PgRow};

pub(super) async fn staff(
    db: &mut PgConnection,
    run: &str,
    person: &str,
) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "plan_cat_staffing"))
            .columns(["transaction_id", "course_run_id", "lecturer_id"])
            .values_panic([
                Func::cust("pg_catalog.pg_current_xact_id").into(),
                uuid(run),
                uuid(person),
            ]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn clear(db: &mut PgConnection) -> Result<(), sqlx::Error> {
    let assigned = Func::cust("pg_catalog.pg_current_xact_id_if_assigned");
    let (sql, args) = statement(
        Query::delete()
            .from_table(("private", "plan_cat_staffing"))
            .and_where(Expr::col("transaction_id").eq(assigned)),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn eligibility(db: &mut PgConnection) -> Result<Option<PgRow>, sqlx::Error> {
    let roster = Query::select()
        .expr(Expr::val(1i32))
        .from(("private", "plan_cat_roster"))
        .take();
    let (sql, args) = statement(
        Query::select()
            .column("blocked")
            .expr_as(Expr::exists(roster), "roster")
            .from(("private", "plan_cat_quote")),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}

pub(super) async fn actor(db: &mut PgConnection) -> Result<Option<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .column("actor")
            .from(("private", "plan_cat_actor"))
            .and_where(Expr::col("management"))
            .and_where(Expr::col("jobs"))
            .and_where(Expr::col("courses")),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}
pub(super) async fn overlap(
    db: &mut PgConnection,
    now: &str,
) -> Result<Option<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::val(1i32))
            .from_as(("private", "plan_cat_events"), "e")
            .join_as(
                JoinType::InnerJoin,
                ("private", "plan_cat_sessions"),
                "s",
                Expr::col(("s", "ends_at"))
                    .gt(Expr::col(("e", "starts_at")))
                    .and(Expr::col(("s", "starts_at")).lt(Expr::col(("e", "ends_at")))),
            )
            .and_where(
                Expr::col(("e", "ends_at")).gt(Expr::val(now.to_owned())
                    .cast_as("text")
                    .cast_as("timestamptz")),
            )
            .and_where(
                Expr::col(("s", "ends_at")).gt(Expr::val(now.to_owned())
                    .cast_as("text")
                    .cast_as("timestamptz")),
            )
            .limit(1),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}
