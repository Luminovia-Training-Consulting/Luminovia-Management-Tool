use crate::invoice_repository::builder::{statement, text, uuid};
use futures_core::stream::BoxStream;
use sea_query::{Expr, ExprTrait, Func, JoinType, Order, Query, SelectStatement};
use sqlx::{PgConnection, postgres::PgRow};
type Rows<'a, T> = BoxStream<'a, Result<T, sqlx::Error>>;

fn contacts(term: &str) -> SelectStatement {
    Query::select()
        .from_as(("private", "organisation_contact_options"), "c")
        .and_where(Expr::from(Func::cust("strpos").arg(Expr::col("sort_name")).arg(term)).gt(0))
        .take()
}
pub(super) async fn contact_name(
    db: &mut PgConnection,
    key: &str,
    term: &str,
) -> Result<Option<String>, sqlx::Error> {
    let (sql, args) = statement(
        contacts(term)
            .column("sort_name")
            .and_where(Expr::col("id").eq(uuid(key))),
    );
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}
pub(super) async fn choices(
    db: &mut PgConnection,
    term: &str,
    cursor: Option<(String, &str)>,
) -> Result<Vec<PgRow>, sqlx::Error> {
    let mut q = contacts(term);
    if let Some((name, key)) = cursor {
        q.and_where(
            Expr::tuple([Expr::col("sort_name"), Expr::col("id")])
                .gt(Expr::tuple([Expr::val(name), uuid(key)])),
        );
    }
    let (sql, args) = statement(
        q.expr_as(text("id"), "id")
            .column("name")
            .order_by("sort_name", Order::Asc)
            .order_by(("c", "id"), Order::Asc)
            .limit(101),
    );
    sqlx::query_with(sql, args).fetch_all(db).await
}

pub(super) async fn courses(db: &mut PgConnection) -> Result<Vec<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .columns(["title", "has_template"])
            .expr_as(text("archived_at"), "archived_at")
            .from_as(("private", "organisation_retained_courses"), "r")
            .order_by("title", Order::Asc)
            .order_by(("r", "id"), Order::Asc),
    );
    sqlx::query_with(sql, args).fetch_all(db).await
}
pub(super) fn facts(db: &mut PgConnection) -> Rows<'_, (String, i32)> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("run_id"))
            .column("kind")
            .from(("private", "organisation_retained_facts")),
    );
    sqlx::query_as_with(sql, args).fetch(db)
}
pub(super) fn offers(db: &mut PgConnection, limit: usize) -> Rows<'_, PgRow> {
    let jobs = Query::select()
        .columns([
            "id",
            "status",
            "capacity",
            "requested",
            "request_kind_matches",
            "request_run_matches",
        ])
        .from(("private", "organisation_offer_facts"))
        .limit(limit as u64)
        .take();
    let (sql, args) = statement(
        Query::select()
            .expr_as(Expr::col(("j", "id")).cast_as("text"), "id")
            .expr_as(Expr::col(("j", "status")).cast_as("text"), "status")
            .expr_as(Expr::col(("j", "capacity")).cast_as("integer"), "capacity")
            .columns([
                ("j", "requested"),
                ("j", "request_kind_matches"),
                ("j", "request_run_matches"),
            ])
            .expr_as(Expr::col(("c", "job_id")).cast_as("text"), "confirmation")
            .from_subquery(jobs, "j")
            .join_as(
                JoinType::LeftJoin,
                ("private", "organisation_confirmed_slots"),
                "c",
                Expr::col(("c", "job_id")).equals(("j", "id")),
            ),
    );
    sqlx::query_with(sql, args).fetch(db)
}
pub(super) fn slots(db: &mut PgConnection) -> Rows<'_, PgRow> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("job_id"), "job_id")
            .expr_as(text("slot"), "slot")
            .expr_as(text("starts_at"), "starts_at")
            .from(("private", "organisation_schedule_slots")),
    );
    sqlx::query_with(sql, args).fetch(db)
}
pub(super) async fn jobs(db: &mut PgConnection) -> Result<Vec<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .columns(["title", "actor_jobs"])
            .expr_as(text("status"), "status")
            .expr_as(Expr::col("capacity").cast_as("integer"), "capacity")
            .from_as(("private", "organisation_course_jobs_v2"), "j")
            .order_by("created_at", Order::Desc)
            .order_by(("j", "id"), Order::Asc),
    );
    sqlx::query_with(sql, args).fetch_all(db).await
}

use crate::invoice_repository::{MAX_PAYMENTS, ReadError, amendments, builder::uuid_set, period};
fn claims_query() -> SelectStatement {
    Query::select()
        .expr_as(text("job_id"), "job_id")
        .expr_as(text("claim_id"), "claim_id")
        .columns(["company_match", "actor_claim"])
        .from(("private", "organisation_course_claims"))
        .limit(MAX_PAYMENTS as u64 + 1)
        .take()
}
fn starts_query(ids: &[&str]) -> SelectStatement {
    Query::select()
        .expr_as(text("claim_id"), "claim_id")
        .expr_as(text("starts_at"), "starts_at")
        .from(("private", "organisation_course_claim_times"))
        .and_where(uuid_set("claim_id", ids))
        .take()
}
pub(super) async fn claims(
    db: &mut PgConnection,
    visit: impl FnMut(PgRow) -> Result<(), ReadError>,
) -> Result<(), ReadError> {
    let (sql, args) = statement(&claims_query());
    period::visit_limited(db, sqlx::query_with(sql, args), visit).await
}
pub(super) async fn starts(
    db: &mut PgConnection,
    mut ids: Vec<&str>,
) -> Result<std::collections::HashMap<String, jiff::Timestamp>, ReadError> {
    if ids.is_empty() {
        return Ok(Default::default());
    }
    ids.sort_unstable();
    ids.dedup();
    let (sql, args) = statement(&starts_query(&ids));
    period::claim_starts(db, sqlx::query_with(sql, args)).await
}
pub(in crate::invoice_repository) fn signatures(view: &str) -> &'static [&'static str] {
    use std::sync::LazyLock;
    static SQL: LazyLock<[String; 2]> =
        LazyLock::new(|| [claims_query(), starts_query(&[])].map(|q| statement(&q).0.0));
    static LIST: LazyLock<[&str; 4]> = LazyLock::new(|| {
        [
            amendments::ORG_CLAIMS,
            &SQL[0],
            amendments::ORG_STARTS,
            &SQL[1],
        ]
    });
    match view {
        "organisation_course_claims" => &LIST[..],
        "organisation_course_claim_times" => &LIST[2..],
        _ => &[],
    }
}
