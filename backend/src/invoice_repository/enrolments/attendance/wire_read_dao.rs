use super::super::Result;
use crate::invoice_repository::{
    builder::{statement, text},
    period,
};
use jiff::Timestamp;
use sea_query::{Expr, ExprTrait, Func, Order, Query};
use sqlx::{PgConnection, postgres::PgRow};

fn contains(column: &'static str, term: &str) -> Expr {
    Expr::from(
        Func::cust("pg_catalog.strpos")
            .arg(Func::lower(Expr::col(("p", column))))
            .arg(term.to_owned()),
    )
    .gt(0_i32)
}

pub(super) async fn candidates(db: &mut PgConnection, term: &str) -> Result<Vec<PgRow>> {
    let roster = Query::select()
        .expr(Expr::Constant(1.into()))
        .from_as(("private", "enrol_roster"), "e")
        .and_where(Expr::col(("e", "user_id")).equals(("p", "id")))
        .and_where(
            Expr::col(("e", "status"))
                .eq(Expr::Constant("enrolled".into()))
                .or(Expr::col(("e", "status")).eq(Expr::Constant("completed".into()))),
        )
        .to_owned();
    let (sql, args) = statement(
        Query::select()
            .expr_as(Expr::col(("p", "id")).cast_as("text"), "id")
            .column(("p", "display_name"))
            .expr_as(
                Expr::col(("p", "luminovia_user_id")).cast_as("text"),
                "luminovia_user_id",
            )
            .from_as(("private", "enrol_people"), "p")
            .and_where(contains("display_name", term).or(contains("luminovia_user_id", term)))
            .and_where(Expr::exists(roster).not())
            .order_by(("p", "display_name"), Order::Asc)
            .order_by(("p", "luminovia_user_id"), Order::Asc)
            .limit(100),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn first_start(db: &mut PgConnection) -> Result<Option<Timestamp>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("starts_at"))
            .from(("private", "enrol_slots"))
            .and_where(Expr::col("starts_at").is_not_null()),
    );
    period::first_session_start(db, sqlx::query_with(sql, args)).await
}

pub(super) async fn final_end(db: &mut PgConnection) -> Result<Option<Timestamp>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("ends_at"))
            .from(("private", "enrol_slots"))
            .and_where(Expr::col("ends_at").is_not_null()),
    );
    period::final_end(db, sqlx::query_with(sql, args)).await
}
