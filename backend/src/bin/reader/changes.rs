//! Change case facts. Limit access by claim and requester before pagination.
//! Scheduled groups expose consent state, never another instructor's fee.
use super::{Projection, commands::Commands};
use sea_query::extension::postgres::PgBinOper;
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};
use std::io::{self, Write};

#[path = "changes/details.rs"]
mod details;
#[path = "changes/schedule.rs"]
mod schedule;
#[path = "changes/scope.rs"]
mod scope;
#[path = "changes/source.rs"]
mod source;
#[path = "changes/write.rs"]
mod write;

// Both projections scope the course alias r independently. Return only
// presence flags, never learner identities, attempts or uploaded files.
pub(super) fn schedule_facts(query: &mut SelectStatement) -> &mut SelectStatement {
    let enrolment = |status| {
        Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("public", "course_enrolments"), "e")
                .and_where(Expr::col(("e", "course_run_id")).equals(("r", "id")))
                .and_where(Expr::col(("e", "status")).eq(status))
                .take(),
        )
    };
    let premium = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "company_premium_settings"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("public", "organisations"),
                "o",
                Expr::col(("o", "id")).equals(("s", "organisation_id")),
            )
            .and_where(Expr::col(("o", "id")).equals(("r", "organisation_id")))
            .and_where(Expr::col(("o", "archived_at")).is_null())
            .and_where(Expr::col(("s", "enabled")))
            .and_where(Expr::col(("s", "activation")))
            .take(),
    );
    let run = |relation, foreign_key| {
        Query::select()
            .expr(1)
            .from_as(("private", relation), "s")
            .and_where(Expr::col(("s", foreign_key)).equals(("r", "id")))
            .take()
    };
    query
        .expr_as(enrolment("completed"), "completed")
        .expr_as(enrolment("enrolled"), "active")
        .expr_as(premium, "premium")
        .expr_as(
            Expr::exists(run("course_completion_records", "run_id")),
            "certificates",
        )
        .expr_as(
            Expr::exists(run("course_quiz_attempts", "run_id")),
            "attempts",
        )
        .expr_as(
            Expr::exists(run("course_exam_documents", "run_id")),
            "documents",
        )
        .expr_as(
            Expr::exists(
                run("course_exam_settings", "run_id")
                    .and_where(Expr::col(("s", "required")))
                    .take(),
            ),
            "exam",
        )
        .expr_as(
            Expr::exists(
                run("course_readiness_settings", "course_run_id")
                    .and_where(Expr::col(("s", "confirmed_at")).is_not_null())
                    .take(),
            ),
            "ready",
        )
}

// A non-null client_course_requests.job_id is unique. The reader exposes
// comparisons only, never creation options, foreign run IDs or prices.
// Keep SQL NULL for incomplete metadata so the Rust rule can fail closed.
pub(super) fn request_facts(query: &mut SelectStatement) -> &mut SelectStatement {
    let option =
        |key| Expr::col(("request", "creation_options")).binary(PgBinOper::CastJsonField, key);
    query
        .expr_as(Expr::col(("request", "job_id")).is_not_null(), "requested")
        .expr_as(option("kind").eq("course_run_job"), "request_kind_matches")
        .expr_as(
            option("course_run_id").eq(Expr::col(("j", "course_run_id")).cast_as("text")),
            "request_run_matches",
        )
}

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("change_actor", scope::change_actor()),
    built_view!("change_claims", scope::change_claims()),
    built_view!("change_visible", scope::change_visible()),
    built_view!("change_group", scope::change_group()),
    built_view!("change_courses", schedule::change_courses()),
    built_view!("change_offer_facts", schedule::change_offer_facts()),
    built_view!("change_staffing", schedule::change_staffing()),
    built_view!("change_slots", schedule::change_slots()),
    built_view!("change_offer_slots", schedule::change_offer_slots()),
    built_view!("change_versions", source::change_versions()),
    built_view!("change_source_v4", source::change_source_v4()),
    built_view!("change_allocations", source::change_allocations()),
    built_view!("change_source_times", source::change_source_times()),
    built_view!("change_details", details::change_details()),
    built_view!("change_events", details::change_events()),
    built_view!("change_offer_terms", schedule::change_offer_terms()),
    built_view!("change_pinned", schedule::change_pinned()),
];

pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    write::commands(c)
}

#[test]
fn shared_facts_keep_distinct_aliases_and_nullable_request_checks() {
    let mut query = Query::select();
    let sql = request_facts(&mut query).to_string(sea_query::PostgresQueryBuilder);
    assert!(sql.contains("request_kind_matches") && sql.contains("request_run_matches"));
    assert!(sql.contains("course_run_job"));
    assert!(!sql.contains("COALESCE"));
    let mut query = Query::select();
    let sql = schedule_facts(&mut query).to_string(sea_query::PostgresQueryBuilder);
    assert_eq!(sql.matches("EXISTS").count(), 8);
    assert!(sql.contains(r#""o"."id" = "r"."organisation_id""#));
    assert!(sql.contains("confirmed_at"));
}
