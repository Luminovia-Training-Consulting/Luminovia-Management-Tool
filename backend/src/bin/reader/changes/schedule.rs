//! Typed run, offer, and schedule change facts.
use crate::commands::distinct;
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

fn one(schema: &'static str, table: &'static str, alias: &'static str) -> SelectStatement {
    Query::select()
        .expr(Expr::val(1))
        .from_as((schema, table), alias)
        .take()
}

pub(super) fn change_courses() -> SelectStatement {
    let enrolled = Expr::exists(
        one("public", "course_enrolments", "e")
            .and_where(Expr::col(("e", "course_run_id")).equals(("r", "id")))
            .take(),
    );
    let mut query = Query::select()
        .columns([("r", "id"), ("r", "archived_at")])
        .expr_as(enrolled, "enrolled")
        .from_as(("public", "course_runs"), "r")
        .and_where(Expr::exists(
            one("private", "change_claims", "c")
                .and_where(Expr::col(("c", "course_run_id")).equals(("r", "id")))
                .take(),
        ))
        .to_owned();
    super::schedule_facts(&mut query);
    query.take()
}

pub(super) fn change_offer_facts() -> SelectStatement {
    let issued = Expr::exists(
        one("private", "course_run_job_requests", "q")
            .and_where(Expr::col(("q", "job_id")).equals(("j", "id")))
            .take(),
    );
    let mut query = Query::select()
        .expr_as(Expr::col(("r", "id")), "run_id")
        .columns([
            ("j", "id"),
            ("j", "status"),
            ("j", "capacity"),
            ("j", "lifecycle_version"),
            ("j", "terms_version"),
        ])
        .expr_as(issued, "issued")
        .from_as(("private", "change_courses"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "course_run_id")).equals(("r", "id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "client_course_requests"),
            "request",
            Expr::col(("request", "job_id")).equals(("j", "id")),
        )
        .to_owned();
    super::request_facts(&mut query);
    query.take()
}

pub(super) fn change_staffing() -> SelectStatement {
    Query::select()
        .expr_as(Expr::col(("j", "id")), "job_id")
        .column(("c", "id"))
        .from_as(("private", "change_offer_facts"), "j")
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "job_id")).equals(("j", "id")),
        )
        .and_where(Expr::col(("c", "status")).eq("confirmed"))
        .take()
}

pub(super) fn change_slots() -> SelectStatement {
    let attendance = |table, field| {
        Expr::exists(
            one("private", table, "t")
                .and_where(Expr::col(("t", field)).equals(("s", "id")))
                .take(),
        )
    };
    let delivery = Expr::exists(
        one("private", "training_session_delivery", "t")
            .and_where(Expr::col(("t", "course_session_id")).equals(("s", "id")))
            .take(),
    );
    let foreign_job = Expr::exists(
        one("public", "job_sessions", "t")
            .join_as(
                JoinType::InnerJoin,
                ("public", "jobs"),
                "j",
                Expr::col(("j", "id")).equals(("t", "job_id")),
            )
            .and_where(Expr::col(("t", "course_session_id")).equals(("s", "id")))
            .and_where(distinct(
                Expr::col(("j", "course_run_id")),
                Expr::col(("s", "course_run_id")),
            ))
            .take(),
    );
    Query::select()
        .columns([
            ("s", "course_run_id"),
            ("s", "id"),
            ("s", "starts_at"),
            ("s", "ends_at"),
        ])
        .expr_as(attendance("course_attendance", "session_id"), "attendance")
        .expr_as(
            attendance("course_attendance_audit", "session_id"),
            "history",
        )
        .expr_as(
            attendance("course_attendance_evidence", "session_id"),
            "evidence",
        )
        .expr_as(delivery, "delivery")
        .expr_as(foreign_job, "foreign_job")
        .from_as(("public", "course_sessions"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("private", "change_courses"),
            "r",
            Expr::col(("r", "id")).equals(("s", "course_run_id")),
        )
        .take()
}

pub(super) fn change_offer_slots() -> SelectStatement {
    Query::select()
        .columns([
            ("s", "job_id"),
            ("s", "id"),
            ("s", "course_session_id"),
            ("s", "starts_at"),
            ("s", "ends_at"),
        ])
        .from_as(("public", "job_sessions"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("private", "change_offer_facts"),
            "j",
            Expr::col(("j", "id")).equals(("s", "job_id")),
        )
        .take()
}

pub(super) fn change_offer_terms() -> SelectStatement {
    Query::select()
        .expr_as(Expr::col(("j", "course_run_id")), "run_id")
        .columns([
            ("j", "rate_unit"),
            ("j", "time_zone"),
            ("j", "status"),
            ("j", "claim_deadline"),
        ])
        .from_as(("public", "jobs"), "j")
        .join_as(
            JoinType::InnerJoin,
            ("private", "change_courses"),
            "c",
            Expr::col(("c", "id")).equals(("j", "course_run_id")),
        )
        .take()
}

pub(super) fn change_pinned() -> SelectStatement {
    let protected = |table: &'static str| {
        Expr::exists(
            one("private", table, "t")
                .and_where(Expr::col(("t", "session_id")).equals(("x", "id")))
                .take(),
        )
    };
    Query::select()
        .expr_as(Expr::col(("j", "course_run_id")), "run_id")
        .columns([("x", "starts_at"), ("x", "ends_at")])
        .from_as(("public", "assignment_sessions"), "x")
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "id"))
                .equals(("x", "claim_id"))
                .and(Expr::col(("c", "status")).eq("confirmed")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id")).equals(("c", "job_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "change_courses"),
            "r",
            Expr::col(("r", "id")).equals(("j", "course_run_id")),
        )
        .and_where(Expr::col(("x", "released_at")).is_null())
        .and_where(protected("delivery_records").or(protected("teaching_timesheets")))
        .take()
}

#[test]
fn change_schedule_facts_preserve_run_scope_and_protection_flags() {
    use sea_query::PostgresQueryBuilder;
    let courses = change_courses().to_string(PostgresQueryBuilder);
    let offers = change_offer_facts().to_string(PostgresQueryBuilder);
    let staffing = change_staffing().to_string(PostgresQueryBuilder);
    let slots = change_slots().to_string(PostgresQueryBuilder);
    let offer_slots = change_offer_slots().to_string(PostgresQueryBuilder);
    let terms = change_offer_terms().to_string(PostgresQueryBuilder);
    let pinned = change_pinned().to_string(PostgresQueryBuilder);
    assert!(courses.contains("course_completion_records") && courses.contains("course_enrolments"));
    assert!(offers.contains("request_kind_matches") && offers.contains("request_run_matches"));
    assert!(
        offers.contains("course_run_job_requests") && offers.contains("client_course_requests")
    );
    assert!(staffing.contains("confirmed") && staffing.contains("change_offer_facts"));
    for field in [
        "attendance",
        "history",
        "evidence",
        "delivery",
        "foreign_job",
    ] {
        assert!(slots.contains(field), "missing slot fact {field}");
    }
    assert!(slots.contains(r#""t"."course_session_id" = "s"."id""#));
    assert!(
        offer_slots.contains("course_session_id") && offer_slots.contains("change_offer_facts")
    );
    assert!(terms.contains("claim_deadline") && terms.contains("change_courses"));
    assert!(pinned.contains("released_at") && pinned.contains("teaching_timesheets"));
}
