use crate::{
    changes::{request_facts, schedule_facts},
    commands::{distinct, path},
};
use sea_query::{
    Expr, ExprTrait, Func,
    JoinType::{InnerJoin, LeftJoin},
    Query, SelectStatement, UnionType,
};

use super::col;
pub(super) fn course() -> SelectStatement {
    Query::select()
        .columns([("r", "id"), ("r", "organisation_id")])
        .expr_as(col("r", "archived_at").is_not_null(), "archived")
        .expr_as(col("a", "id"), "actor_id")
        .columns([("a", "jobs"), ("a", "teacher")])
        .from_as(("private", "organisation_action_actor"), "a")
        .join_as(
            InnerJoin,
            ("public", "course_runs"),
            "r",
            col("r", "id").equals(("a", "target")),
        )
        .join_as(
            InnerJoin,
            ("private", "dashboard_memberships"),
            "m",
            col("m", "organisation_id").equals(("r", "organisation_id")),
        )
        .and_where(path().eq("/rpc/company_course_assignments"))
        .take()
}
fn course_jobs() -> SelectStatement {
    Query::select()
        .from_as(("private", "organisation_company_course"), "r")
        .join_as(
            InnerJoin,
            ("public", "jobs"),
            "j",
            col("j", "course_run_id").equals(("r", "id")),
        )
        .take()
}
fn owned() -> SelectStatement {
    course_jobs()
        .join_as(
            InnerJoin,
            ("private", "reader_job_owners"),
            "owner",
            col("owner", "job_id")
                .equals(("j", "id"))
                .and(col("owner", "organisation_id").equals(("r", "organisation_id"))),
        )
        .take()
}
pub(super) fn jobs() -> SelectStatement {
    owned()
        .columns(["id", "status", "capacity", "title", "created_at"].map(|k| ("j", k)))
        .expr_as(col("r", "jobs"), "actor_jobs")
        .take()
}
pub(super) fn claims() -> SelectStatement {
    owned()
        .column(("c", "job_id"))
        .expr_as(col("c", "id"), "claim_id")
        .expr_as(
            Func::coalesce([col("l", "organisation_id"), col("r", "organisation_id")])
                .eq(col("r", "organisation_id")),
            "company_match",
        )
        .expr_as(
            col("c", "lecturer_id")
                .equals(("r", "actor_id"))
                .and(col("r", "teacher")),
            "actor_claim",
        )
        .join_as(
            InnerJoin,
            ("public", "job_claims"),
            "c",
            col("c", "job_id")
                .equals(("j", "id"))
                .and(col("c", "status").eq("confirmed")),
        )
        .join_as(
            LeftJoin,
            ("private", "claim_revenue_ledger"),
            "l",
            col("l", "claim_id").equals(("c", "id")),
        )
        .and_where(Expr::val(false))
        .take()
}
pub(super) fn times() -> SelectStatement {
    Query::select()
        .columns([("c", "claim_id"), ("s", "starts_at")])
        .from_as(("private", "organisation_course_claims"), "c")
        .join_as(
            InnerJoin,
            ("public", "assignment_sessions"),
            "s",
            col("s", "claim_id")
                .equals(("c", "claim_id"))
                .and(col("s", "released_at").is_null()),
        )
        .and_where(Expr::val(false))
        .take()
}
pub(super) fn state() -> SelectStatement {
    let foreign = Query::select()
        .expr(1)
        .from_as(("public", "course_sessions"), "s")
        .join_as(
            InnerJoin,
            ("public", "job_sessions"),
            "offer",
            col("offer", "course_session_id").equals(("s", "id")),
        )
        .join_as(
            InnerJoin,
            ("public", "jobs"),
            "job",
            col("job", "id").equals(("offer", "job_id")),
        )
        .and_where(col("s", "course_run_id").equals(("r", "id")))
        .and_where(distinct(col("job", "course_run_id"), col("r", "id")))
        .take();
    schedule_facts(
        Query::select()
            .columns([("r", "id"), ("r", "archived")])
            .expr_as(Expr::exists(foreign), "foreign_offer"),
    )
    .from_as(("private", "organisation_company_course"), "r")
    .and_where(Expr::val(false))
    .take()
}
pub(super) fn offers() -> SelectStatement {
    request_facts(course_jobs().columns([("j", "id"), ("j", "status"), ("j", "capacity")]))
        .join_as(
            LeftJoin,
            ("private", "client_course_requests"),
            "request",
            col("request", "job_id").equals(("j", "id")),
        )
        .and_where(Expr::val(false))
        .take()
}
// A bounded number of job tokens exposes occupancy without lecturer identities.
pub(super) fn occupied() -> SelectStatement {
    let occupied = Query::select()
        .expr(1)
        .from_as(("public", "job_claims"), "c")
        .and_where(col("c", "job_id").equals(("j", "id")))
        .and_where(col("c", "status").eq("confirmed"))
        .limit(21)
        .take();
    Query::select()
        .expr_as(col("j", "id"), "job_id")
        .from_as(("private", "organisation_offer_facts"), "j")
        .join_lateral(InnerJoin, occupied, "occupied", Expr::val(true))
        .and_where(Expr::val(false))
        .take()
}
// Preserve unmatched offer slots with a null token, never a foreign course ID.
pub(super) fn slots() -> SelectStatement {
    let matching = col("s", "id")
        .equals(("o", "course_session_id"))
        .and(col("s", "course_run_id").equals(("r", "id")))
        .and(col("s", "starts_at").equals(("o", "starts_at")))
        .and(col("s", "ends_at").equals(("o", "ends_at")));
    let offers = course_jobs()
        .expr_as(col("j", "id"), "job_id")
        .expr_as(col("s", "id"), "slot")
        .expr_as(
            Expr::val(None::<String>).cast_as("timestamptz"),
            "starts_at",
        )
        .join_as(
            InnerJoin,
            ("public", "job_sessions"),
            "o",
            col("o", "job_id").equals(("j", "id")),
        )
        .join_as(LeftJoin, ("public", "course_sessions"), "s", matching)
        .and_where(Expr::val(false))
        .take();
    Query::select()
        .expr_as(Expr::val(None::<String>).cast_as("uuid"), "job_id")
        .expr_as(col("s", "id"), "slot")
        .column(("s", "starts_at"))
        .from_as(("private", "organisation_company_course"), "r")
        .join_as(
            InnerJoin,
            ("public", "course_sessions"),
            "s",
            col("s", "course_run_id").equals(("r", "id")),
        )
        .and_where(Expr::val(false))
        .union(UnionType::All, offers)
        .take()
}
