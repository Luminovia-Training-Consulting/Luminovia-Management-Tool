//! Typed SQL access for visible assignment change pages.
use super::super::*;
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Order, Query};
use sqlx::postgres::PgRow;

pub(super) async fn visible_page(
    db: &mut PgConnection,
    history: Option<bool>,
    job_id: Option<String>,
    claim_id: Option<String>,
    company_only: bool,
    after_at: Option<String>,
    after_id: Option<String>,
) -> Result<Vec<PgRow>> {
    let mut q = Query::select();
    for field in ["id", "claim_id", "status", "created_at"] {
        q.expr_as(text(field), field);
    }
    q.columns(["reason", "requires_coordination"])
        .expr_as(text("group_id"), "group_id")
        .columns([
            "review",
            "job_id",
            "title",
            "time_zone",
            "run_id",
            "cancel",
            "staff",
            "lecturer_name",
        ])
        .from(("private", "change_visible"));
    filter_history(&mut q, history);
    if let Some(job) = job_id {
        q.and_where(Expr::col("current_job").eq(uuid(&job)))
            .and_where(Expr::col("job_id").eq(job));
    }
    if let Some(claim) = claim_id {
        q.and_where(Expr::col("claim_id").eq(uuid(&claim)));
    }
    if company_only {
        q.and_where(Expr::col("review"));
    }
    match (after_at, after_id) {
        (Some(at), Some(id)) => {
            after_cursor(&mut q, at, &id);
        }
        (None, None) => {}
        _ => return Err(BAD),
    }
    let (sql, args) = statement(
        q.order_by(("change_visible", "created_at"), Order::Desc)
            .order_by(("change_visible", "id"), Order::Asc)
            .limit(41),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}

pub(super) type GroupRow = (
    String,
    String,
    String,
    Option<String>,
    Option<String>,
    bool,
    Option<bool>,
);
pub(super) async fn groups(db: &mut PgConnection, ids: &[&String]) -> Result<Vec<GroupRow>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("group_id"))
            .expr(text("id"))
            .expr(text("status"))
            .columns([
                "run_id",
                "shared_schedule_offer_hash",
                "repriced",
                "commissioned",
            ])
            .from(("private", "change_group"))
            .and_where(crate::invoice_repository::builder::uuid_set(
                "group_id", ids,
            ))
            .limit(50001),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn eligible_claims(
    db: &mut PgConnection,
    job: Option<&str>,
    claim: Option<&str>,
    after: Option<(String, String)>,
) -> Result<Vec<PgRow>> {
    let allocated = Query::select()
        .column("claim_id")
        .from(("private", "change_allocations"))
        .and_where(Expr::col("claim_id").equals(("c", "id")))
        .take();
    let mut q = Query::select();
    for field in ["id", "created_at", "course_run_id"] {
        q.expr_as(text(field), field);
    }
    q.from_as(("private", "change_claims"), "c")
        .and_where(Expr::col("status").eq("confirmed"))
        .and_where(Expr::exists(allocated));
    if let Some(key) = job {
        q.and_where(Expr::col("job_id").eq(uuid(key)));
    }
    if let Some(key) = claim {
        q.and_where(Expr::col("id").eq(uuid(key)));
    }
    if let Some((at, key)) = after {
        after_cursor(&mut q, at, &key);
    }
    let (sql, args) = statement(
        q.order_by(("c", "created_at"), Order::Desc)
            .order_by(("c", "id"), Order::Asc)
            .limit(250),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn details(
    db: &mut PgConnection,
    target: Option<&str>,
    history: Option<bool>,
) -> Result<Vec<PgRow>> {
    let mut q = Query::select();
    for field in [
        "id",
        "claim_id",
        "status",
        "created_at",
        "group_id",
        "original",
        "proposed",
        "requester_id",
        "lecturer_id",
        "company_review_price",
        "company_review_patch",
        "manager_approved_by",
        "manager_approved_at",
        "lecturer_approved_at",
        "updated_at",
        "applied_at",
    ] {
        q.expr_as(text(field), field);
    }
    let lecturer = Query::select()
        .column("lecturer_name")
        .from_as(("private", "change_visible"), "x")
        .and_where(Expr::col(("x", "id")).equals(("v", "id")))
        .take();
    q.columns([
        "reason",
        "requires_coordination",
        "review",
        "run_id",
        "version",
        "staff_direct",
        "requested_by_customer",
        "corrected",
    ])
    .expr_as(Expr::from(lecturer), "lecturer_name")
    .from_as(("private", "change_details"), "v");
    if let Some(id) = target {
        q.and_where(Expr::col("id").eq(uuid(id)));
    }
    filter_history(&mut q, history);
    let (sql, args) = statement(
        q.order_by(("v", "created_at"), Order::Desc)
            .order_by(("v", "id"), Order::Asc)
            .limit(250),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn events(db: &mut PgConnection, ids: &[String]) -> Result<Vec<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("change_id"), "change_id")
            .column("action")
            .expr_as(text("created_at"), "created_at")
            .expr_as(text("actor_id"), "actor_id")
            .columns(["note", "display_name"])
            .from(("private", "change_events"))
            .and_where(crate::invoice_repository::builder::uuid_set(
                "change_id",
                ids,
            ))
            .order_by("created_at", Order::Asc)
            .order_by("id", Order::Asc)
            .limit(50001),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}

fn filter_history(q: &mut sea_query::SelectStatement, history: Option<bool>) {
    if let Some(history) = history {
        let closed = Expr::col("status").is_in(["applied", "rejected", "withdrawn"]);
        q.and_where(if history { closed } else { closed.not() });
    }
}
fn after_cursor(q: &mut sea_query::SelectStatement, at: String, id: &str) {
    let time = Expr::val(at).cast_as("text").cast_as("timestamptz");
    q.and_where(
        Expr::col("created_at")
            .lt(time.clone())
            .or(Expr::col("created_at")
                .eq(time)
                .and(Expr::col("id").gt(uuid(id)))),
    );
}
