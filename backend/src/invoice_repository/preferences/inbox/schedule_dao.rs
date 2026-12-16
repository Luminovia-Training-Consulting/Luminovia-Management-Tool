//! Read both schedule sources on one snapshot with a single network request.
use crate::invoice_repository::builder::{statement, text, uuid_set};
use sea_query::{Expr, Query, SelectStatement, UnionType};
use sqlx::{PgConnection, postgres::PgRow};

fn source(plan: bool, jobs: &[&str]) -> SelectStatement {
    let table = if plan {
        "notice_offer_plan"
    } else {
        "notice_offer_slots"
    };
    Query::select()
        .exprs(["id", "slot", "starts_at", "ends_at"].map(text))
        .expr_as(Expr::val(plan), "plan")
        .from(("private", table))
        .and_where(uuid_set("id", jobs))
        .take()
}

pub(super) async fn schedules(db: &mut PgConnection, jobs: &[&str]) -> sqlx::Result<Vec<PgRow>> {
    let (sql, args) = statement(source(false, jobs).union(UnionType::All, source(true, jobs)));
    sqlx::query_with(sql, args).fetch_all(db).await
}
