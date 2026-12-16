//! Company spending and invoice review sources. Return facts only.
use super::LIMIT;
use crate::invoice_repository::builder::{statement, text, uuid, uuid_set};
use sea_query::{Expr, ExprTrait, JoinType, Order, Query, UnionType};
use sqlx::{PgConnection, Result, postgres::PgRow};
fn field(alias: &'static str, name: &'static str) -> Expr {
    Expr::col((alias, name)).cast_as("text")
}
pub(super) async fn mine(db: &mut PgConnection) -> super::Result<Vec<PgRow>> {
    let mut source = Query::select();
    source
        .columns(["id", "job_id", "title", "status", "created_at"])
        .from(("private", "case_claims"))
        .and_where(Expr::col("mine"))
        .and_where(Expr::col("company_internal").not())
        .and_where(Expr::col("invoiced").not())
        .and_where(
            Expr::col("status")
                .eq(Expr::Constant("confirmed".into()))
                .or(Expr::col("status").eq(Expr::Constant("cancelled".into()))),
        )
        .order_by("created_at", Order::Desc)
        .order_by("id", Order::Asc)
        .limit(LIMIT as u64);
    let (s, a) = statement(
        Query::select()
            .expr_as(field("c", "id"), "id")
            .expr_as(field("c", "job_id"), "job_id")
            .column(("c", "title"))
            .expr_as(field("c", "status"), "status")
            .expr_as(field("l", "status"), "review_status")
            .expr_as(field("l", "requested_at"), "requested_at")
            .column(("l", "resolution_note"))
            .from_subquery(source, "c")
            .join_as(
                JoinType::LeftJoin,
                ("private", "case_requests"),
                "l",
                Expr::col(("l", "claim_id"))
                    .equals(("c", "id"))
                    .and(Expr::col(("l", "mine"))),
            )
            .order_by(("c", "created_at"), Order::Desc)
            .order_by(("c", "id"), Order::Asc)
            .order_by(("l", "requested_at"), Order::Desc)
            .order_by(("l", "id"), Order::Desc),
    );
    crate::invoice_repository::ordered_rows::first(db, sqlx::query_with(s, a)).await
}
pub(super) async fn queue(db: &mut PgConnection, filter: Option<&str>) -> Result<Vec<PgRow>> {
    let mut q = Query::select();
    q.expr_as(field("r", "id"), "id")
        .expr_as(field("r", "claim_id"), "claim_id")
        .expr_as(field("c", "job_id"), "job_id")
        .column(("c", "title"))
        .expr_as(field("c", "lecturer_id"), "lecturer_id")
        .column(("c", "display_name"))
        .column(("r", "reason"))
        .expr_as(field("r", "requested_at"), "requested_at")
        .expr_as(field("c", "total_amount"), "total_amount")
        .column(("c", "currency"))
        .from_as(("private", "case_requests"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("private", "case_claims"),
            "c",
            Expr::col(("c", "id")).equals(("r", "claim_id")),
        )
        .and_where(
            Expr::col(("r", "status"))
                .eq(Expr::Constant("pending".into()))
                .or(Expr::col(("r", "outstanding"))),
        );
    if let Some(id) = filter {
        q.and_where(Expr::col(("r", "id")).eq(uuid(id)));
    }
    let (s, a) = statement(
        q.order_by(("r", "requested_at"), Order::Asc)
            .order_by(("r", "id"), Order::Asc)
            .limit(LIMIT as u64),
    );
    sqlx::query_with(s, a).fetch_all(db).await
}
pub(super) async fn entries(db: &mut PgConnection) -> Result<Vec<PgRow>> {
    let mut q = Query::select();
    q.expr_as(text("organisation_id"), "organisation_id")
        .column("currency")
        .expr_as(text("job_id"), "job_id");
    let mut offer = q.clone();
    let empty = Expr::Constant(None::<String>.into());
    offer
        .expr(empty.clone())
        .expr(text("status"))
        .expr(Expr::Constant(false.into()))
        .expr(empty)
        .expr(text("gross_total_amount"))
        .expr(Expr::col("capacity").cast_as("int"))
        .from(("private", "spend_offers"));
    q.expr_as(text("status"), "status")
        .expr_as(text("job_status"), "job_status")
        .columns(["internal", "requested"])
        .expr_as(text("gross_total_amount"), "gross_total_amount")
        .expr_as(Expr::col("capacity").cast_as("int"), "capacity")
        .from(("private", "spend_requests"))
        .union(UnionType::All, offer);
    let (s, a) = statement(
        Query::select()
            .column(sea_query::Asterisk)
            .from_subquery(q, "entries")
            .limit(LIMIT as u64),
    );
    sqlx::query_with(s, a).fetch_all(db).await
}
pub(super) async fn members(
    db: &mut PgConnection,
    id: Option<&str>,
) -> Result<Vec<(String, String, String)>> {
    let mut q = Query::select();
    q.expr(text("id"))
        .columns(["name", "time_zone"])
        .from(("private", "spend_members"));
    if let Some(id) = id {
        q.and_where(Expr::col("id").eq(uuid(id)));
    }
    let (s, a) = statement(
        q.order_by("name", Order::Asc)
            .order_by("id", Order::Asc)
            .limit(LIMIT as u64),
    );
    sqlx::query_as_with(s, a).fetch_all(db).await
}
pub(super) async fn ledger(
    db: &mut PgConnection,
    companies: &[&str],
    start: String,
    end: String,
) -> Result<Vec<PgRow>> {
    let stamp = |v: String| Expr::val(v).cast_as("text").cast_as("timestamptz");
    let (s, a) = statement(
        Query::select()
            .expr_as(text("organisation_id"), "organisation_id")
            .column("currency")
            .expr_as(text("accepted_at"), "accepted_at")
            .expr_as(text("gross_total_amount"), "gross_total_amount")
            .from(("private", "spend_ledger"))
            .and_where(uuid_set("organisation_id", companies))
            .and_where(Expr::col("accepted_at").gte(stamp(start)))
            .and_where(Expr::col("accepted_at").lt(stamp(end)))
            .limit(LIMIT as u64),
    );
    sqlx::query_with(s, a).fetch_all(db).await
}
pub(super) async fn requests(
    db: &mut PgConnection,
    org: Option<&str>,
    request: Option<&str>,
) -> Result<Vec<PgRow>> {
    let mut q = Query::select();
    for column in [
        "id",
        "organisation_id",
        "payload",
        "status",
        "job_id",
        "job_status",
        "gross_amount",
        "gross_total_amount",
        "created_at",
    ] {
        q.expr_as(field("r", column), column);
    }
    q.column(("o", "name"))
        .column(("r", "internal"))
        .column(("r", "requested"))
        .expr_as(Expr::col(("r", "capacity")).cast_as("int"), "capacity")
        .from_as(("private", "spend_requests"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("private", "spend_companies"),
            "o",
            Expr::col(("o", "id")).equals(("r", "organisation_id")),
        );
    if let Some(id) = org {
        q.and_where(Expr::col(("r", "organisation_id")).eq(uuid(id)));
    }
    if let Some(id) = request {
        q.and_where(Expr::col(("r", "id")).eq(uuid(id)));
    }
    let (s, a) = statement(
        q.order_by(("r", "created_at"), Order::Desc)
            .order_by(("r", "id"), Order::Asc)
            .limit(500),
    );
    sqlx::query_with(s, a).fetch_all(db).await
}
