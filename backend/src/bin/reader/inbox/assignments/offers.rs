//! Offer notifications and their candidate schedule and requirement facts.
use crate::{commands::uid, reader_scope};
use sea_query::{
    Expr, ExprTrait,
    JoinType::{InnerJoin, LeftJoin},
    Query, SelectStatement,
};

pub(super) fn notice_offers() -> SelectStatement {
    let exempt = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "lecturer_takeover_exemptions"), "x")
            .and_where(Expr::col(("x", "lecturer_id")).eq(uid()))
            .take(),
    );
    let company_lecturer = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "company_lecturers"), "t")
            .and_where(Expr::col(("t", "organisation_id")).equals(("r", "organisation_id")))
            .and_where(Expr::col(("t", "lecturer_id")).eq(uid()))
            .take(),
    );
    Query::select()
        .columns([
            ("j", "id"),
            ("j", "title"),
            ("j", "status"),
            ("j", "claim_deadline"),
            ("j", "urgent_reopened_at"),
        ])
        .expr_as(Expr::col(("r", "id")), "run_id")
        .column(("r", "teaching_language"))
        .expr_as(Expr::col(("p", "teaching_languages")), "languages")
        .expr_as(Expr::col(("m", "teaching_languages")), "required")
        .expr_as(
            Expr::col(("m", "qualification_topics")).cast_as("text[]"),
            "qualifications",
        )
        .expr_as(Expr::col(("m", "document_evidence_required")), "evidence")
        .expr_as(exempt, "exempt")
        .from_as(("private", "notice_jobs"), "j")
        .join_as(
            InnerJoin,
            ("public", "jobs"),
            "job",
            Expr::col(("job", "id")).equals(("j", "id")),
        )
        .join_as(
            InnerJoin,
            ("private", "course_offer_mail_publications"),
            "b",
            Expr::col(("b", "job_id"))
                .equals(("j", "id"))
                .and(Expr::col(("b", "portal_notice"))),
        )
        .join_as(
            InnerJoin,
            ("public", "course_runs"),
            "r",
            Expr::col(("r", "id"))
                .equals(("j", "course_run_id"))
                .and(Expr::col(("r", "archived_at")).is_null()),
        )
        .join_as(
            InnerJoin,
            ("private", "notification_preferences"),
            "u",
            Expr::col(("u", "user_id"))
                .eq(uid())
                .and(Expr::col(("u", "job_updates"))),
        )
        .join_as(
            LeftJoin,
            ("private", "lecturer_matching_preferences"),
            "p",
            Expr::col(("p", "user_id")).equals(("u", "user_id")),
        )
        .join_as(
            LeftJoin,
            ("private", "job_matching_requirements"),
            "m",
            Expr::col(("m", "job_id")).equals(("j", "id")),
        )
        .and_where(Expr::col(("j", "unblocked")))
        .and_where(reader_scope::teaching_role())
        .and_where(
            Expr::col(("job", "company_internal"))
                .or(Expr::col(("r", "own_lecturers_only")))
                .not()
                .or(company_lecturer),
        )
        .take()
}

pub(super) fn notice_offer_slots() -> SelectStatement {
    Query::select()
        .column(("j", "id"))
        .expr_as(Expr::col(("s", "course_session_id")), "slot")
        .columns([("s", "starts_at"), ("s", "ends_at")])
        .from_as(("private", "notice_offers"), "j")
        .join_as(
            InnerJoin,
            ("public", "job_sessions"),
            "s",
            Expr::col(("s", "job_id")).equals(("j", "id")),
        )
        .take()
}

pub(super) fn notice_offer_plan() -> SelectStatement {
    Query::select()
        .column(("j", "id"))
        .expr_as(Expr::col(("c", "id")), "slot")
        .columns([("c", "starts_at"), ("c", "ends_at")])
        .from_as(("private", "notice_offers"), "j")
        .join_as(
            InnerJoin,
            ("public", "course_sessions"),
            "c",
            Expr::col(("c", "course_run_id")).equals(("j", "run_id")),
        )
        .take()
}

pub(super) fn notice_offer_requirements() -> SelectStatement {
    Query::select()
        .expr_as(Expr::col(("req", "job_id")), "id")
        .column(("req", "topic_id"))
        .from_as(("private", "notice_offers"), "j")
        .join_as(
            InnerJoin,
            ("public", "job_requirements"),
            "req",
            Expr::col(("req", "job_id")).equals(("j", "id")),
        )
        .take()
}

pub(super) fn notice_taxonomy() -> SelectStatement {
    let offers = Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "notice_offers"))
            .take(),
    );
    let operational = Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "reader_identity"))
            .and_where(Expr::col("operational"))
            .take(),
    );
    Query::select()
        .columns(["id", "parent_id", "archived_at"])
        .from(("public", "topics"))
        .and_where(offers.or(operational))
        .take()
}

#[test]
fn offer_views_keep_publication_teaching_and_schedule_scope() {
    use sea_query::PostgresQueryBuilder;
    let offers = notice_offers().to_string(PostgresQueryBuilder);
    let slots = notice_offer_slots().to_string(PostgresQueryBuilder);
    let plan = notice_offer_plan().to_string(PostgresQueryBuilder);
    let requirements = notice_offer_requirements().to_string(PostgresQueryBuilder);
    let taxonomy = notice_taxonomy().to_string(PostgresQueryBuilder);
    assert!(offers.contains("portal_notice"));
    assert!(offers.contains("reader_roles"));
    assert!(offers.contains("company_lecturers"));
    assert!(offers.contains("qualification_topics"));
    assert!(slots.contains("course_session_id"));
    assert!(plan.contains("course_run_id"));
    assert!(requirements.contains("job_requirements"));
    assert!(taxonomy.contains("notice_offers"));
    assert!(
        taxonomy
            .contains(r#"EXISTS(SELECT 1 FROM "private"."reader_identity" WHERE "operational")"#)
    );
}
