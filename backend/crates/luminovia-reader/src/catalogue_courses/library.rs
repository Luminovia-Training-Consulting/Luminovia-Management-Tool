//! Typed LMS library catalogue projections.
use crate::{commands::distinct, reader_scope::grant};
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

fn one(schema: &'static str, table: &'static str, alias: &'static str) -> SelectStatement {
    Query::select()
        .expr(Expr::val(1))
        .from_as((schema, table), alias)
        .take()
}

fn unowned_client_template() -> Expr {
    Expr::exists(
        one("private", "reader_lms_clients", "x")
            .join_as(
                JoinType::InnerJoin,
                ("public", "course_runs"),
                "r",
                Expr::col(("r", "organisation_id")).equals(("x", "organisation_id")),
            )
            .and_where(Expr::col(("r", "template_id")).equals(("t", "id")))
            .and_where(
                Expr::exists(
                    one("public", "course_runs", "other")
                        .and_where(Expr::col(("other", "template_id")).equals(("t", "id")))
                        .and_where(distinct(
                            Expr::col(("other", "organisation_id")),
                            Expr::col(("x", "organisation_id")),
                        ))
                        .take(),
                )
                .not(),
            )
            .take(),
    )
}

fn teacher_template() -> Expr {
    Expr::exists(
        one("public", "course_runs", "r")
            .join_as(
                JoinType::InnerJoin,
                ("private", "delivery_scope"),
                "s",
                Expr::col(("s", "id"))
                    .equals(("r", "id"))
                    .and(Expr::col(("s", "teacher"))),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "reader_customer_runs"),
                "v",
                Expr::col(("v", "id")).equals(("r", "id")),
            )
            .and_where(Expr::col(("r", "template_id")).equals(("t", "id")))
            .and_where(
                Expr::col(("t", "owner_organisation_id"))
                    .is_null()
                    .or(Expr::col(("t", "owner_organisation_id")).equals(("r", "organisation_id"))),
            )
            .take(),
    )
}

pub(super) fn library_templates() -> SelectStatement {
    let disclosed_owner = grant("courses.manage")
        .or(super::lms_company(Expr::col((
            "t",
            "owner_organisation_id",
        ))))
        .or(Expr::exists(
            one("private", "reader_customer_runs", "v")
                .join_as(
                    JoinType::InnerJoin,
                    ("public", "course_runs"),
                    "r",
                    Expr::col(("r", "id")).equals(("v", "id")),
                )
                .and_where(Expr::col(("r", "template_id")).equals(("t", "id")))
                .take(),
        ));
    Query::select()
        .columns([
            ("t", "id"),
            ("t", "title"),
            ("t", "description"),
            ("t", "syllabus"),
            ("t", "prerequisites"),
            ("t", "exam_required"),
            ("t", "archived_at"),
        ])
        .expr_as(
            Expr::case(disclosed_owner, Expr::col(("t", "owner_organisation_id"))),
            "owner_organisation_id",
        )
        .columns([
            ("t", "building_block_id"),
            ("t", "building_block_source_id"),
        ])
        .from_as(("public", "course_templates"), "t")
        .and_where(super::library_scope())
        .and_where(
            grant("courses.manage")
                .or(super::lms_company(Expr::col((
                    "t",
                    "owner_organisation_id",
                ))))
                .or(Expr::col(("t", "owner_organisation_id"))
                    .is_null()
                    .and(unowned_client_template()))
                .or(teacher_template()),
        )
        .take()
}

pub(super) fn library_topics() -> SelectStatement {
    Query::select()
        .columns([("x", "template_id"), ("x", "topic_id")])
        .from_as(("public", "course_template_topics"), "x")
        .join_as(
            JoinType::InnerJoin,
            ("private", "library_templates"),
            "t",
            Expr::col(("t", "id")).equals(("x", "template_id")),
        )
        .take()
}

pub(super) fn library_runs() -> SelectStatement {
    let disclosed = Expr::col(("v", "id")).is_not_null();
    Query::select()
        .columns([("r", "id"), ("r", "template_id")])
        .expr_as(
            Expr::case(disclosed.clone(), Expr::col(("r", "organisation_id"))),
            "organisation_id",
        )
        .columns([("r", "time_zone"), ("r", "delivery_type")])
        .expr_as(Expr::case(disclosed, Expr::col(("r", "venue"))), "venue")
        .columns([
            ("r", "published"),
            ("r", "teaching_language"),
            ("r", "creation_origin"),
            ("r", "own_lecturers_only"),
            ("r", "archived_at"),
            ("r", "created_at"),
        ])
        .from_as(("public", "course_runs"), "r")
        .join_as(
            JoinType::LeftJoin,
            ("private", "reader_customer_runs"),
            "v",
            Expr::col(("v", "id")).equals(("r", "id")),
        )
        .and_where(super::library_scope())
        .and_where(
            grant("courses.manage")
                .or(super::lms_company(Expr::col(("r", "organisation_id"))))
                .or(Expr::exists(
                    one("private", "delivery_scope", "s")
                        .and_where(Expr::col(("s", "id")).equals(("r", "id")))
                        .and_where(Expr::col(("s", "teacher")))
                        .take(),
                )),
        )
        .take()
}

pub(super) fn library_customers() -> SelectStatement {
    Query::select()
        .columns([("o", "id"), ("o", "name"), ("o", "archived_at")])
        .from_as(("public", "organisations"), "o")
        .and_where(Expr::exists(
            one("private", "library_runs", "r")
                .and_where(Expr::col(("r", "organisation_id")).equals(("o", "id")))
                .take(),
        ))
        .take()
}

pub(super) fn library_slots() -> SelectStatement {
    Query::select()
        .columns([
            ("s", "id"),
            ("s", "course_run_id"),
            ("s", "starts_at"),
            ("s", "ends_at"),
        ])
        .from_as(("public", "course_sessions"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("private", "library_runs"),
            "r",
            Expr::col(("r", "id")).equals(("s", "course_run_id")),
        )
        .take()
}

pub(super) fn library_offers_v2() -> SelectStatement {
    let mine = Expr::col(("j", "id")).in_subquery(
        Query::select()
            .column("job_id")
            .from(("public", "job_claims"))
            .and_where(Expr::col("lecturer_id").eq(crate::commands::uid()))
            .and_where(Expr::col("status").eq("confirmed"))
            .take(),
    );
    Query::select()
        .columns([
            ("j", "id"),
            ("j", "course_run_id"),
            ("j", "title"),
            ("j", "status"),
            ("j", "company_internal"),
            ("j", "claim_deadline"),
            ("j", "capacity"),
        ])
        .expr_as(mine, "mine")
        .from_as(("public", "jobs"), "j")
        .join_as(
            JoinType::InnerJoin,
            ("private", "library_runs"),
            "r",
            Expr::col(("r", "id")).equals(("j", "course_run_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "reader_visible_jobs"),
            "v",
            Expr::col(("v", "id")).equals(("j", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "reader_customer_jobs"),
            "c",
            Expr::col(("c", "id")).equals(("j", "id")),
        )
        .take()
}

pub(super) fn library_offer_slots() -> SelectStatement {
    Query::select()
        .columns([("s", "job_id"), ("s", "starts_at")])
        .from_as(("public", "job_sessions"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("private", "library_offers_v2"),
            "j",
            Expr::col(("j", "id")).equals(("s", "job_id")),
        )
        .take()
}

pub(super) fn library_assignments() -> SelectStatement {
    Query::select()
        .columns([("c", "job_id"), ("c", "lecturer_id"), ("p", "display_name")])
        .expr_as(
            Expr::col(("c", "lecturer_id")).eq(crate::commands::uid()),
            "mine",
        )
        .from_as(("public", "job_claims"), "c")
        .join_as(
            JoinType::InnerJoin,
            ("private", "library_offers_v2"),
            "j",
            Expr::col(("j", "id")).equals(("c", "job_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "library_runs"),
            "r",
            Expr::col(("r", "id")).equals(("j", "course_run_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id")).equals(("c", "lecturer_id")),
        )
        .and_where(Expr::col(("c", "status")).eq("confirmed"))
        .and_where(
            grant("jobs.manage")
                .or(super::lms_company(Expr::col(("r", "organisation_id"))))
                .or(Expr::col(("c", "lecturer_id"))
                    .eq(crate::commands::uid())
                    .and(crate::reader_scope::teaching_role())),
        )
        .take()
}

#[test]
fn library_projections_keep_course_company_and_offer_fences() {
    use sea_query::PostgresQueryBuilder;
    let templates = library_templates().to_string(PostgresQueryBuilder);
    let topics = library_topics().to_string(PostgresQueryBuilder);
    let runs = library_runs().to_string(PostgresQueryBuilder);
    let customers = library_customers().to_string(PostgresQueryBuilder);
    let slots = library_slots().to_string(PostgresQueryBuilder);
    let offers = library_offers_v2().to_string(PostgresQueryBuilder);
    let offer_slots = library_offer_slots().to_string(PostgresQueryBuilder);
    let assignments = library_assignments().to_string(PostgresQueryBuilder);
    assert!(templates.contains("course_library") && templates.contains("courses.manage"));
    assert!(runs.contains("courses.manage"));
    assert!(
        templates.contains("owner_organisation_id")
            && templates.contains("reader_customer_runs")
            && templates.contains("CASE WHEN")
            && templates.contains(r#"LEFT JOIN "private"."reader_customer_runs""#)
    );
    assert!(topics.contains("library_templates") && topics.contains("topic_id"));
    assert!(
        runs.contains("reader_customer_runs")
            && runs.contains("delivery_scope")
            && runs.contains(r#"LEFT JOIN "private"."reader_customer_runs""#)
            && runs.contains("CASE WHEN")
    );
    assert!(customers.contains("library_runs") && customers.contains("archived_at"));
    assert!(slots.contains("course_sessions") && slots.contains("library_runs"));
    assert!(offers.contains("reader_visible_jobs") && offers.contains("reader_customer_jobs"));
    assert!(offers.contains("company_internal") && offers.contains("mine"));
    assert!(offer_slots.contains("job_sessions") && offer_slots.contains("starts_at"));
    assert!(
        assignments.contains("jobs.manage")
            && assignments.contains("lecturer_id")
            && assignments.contains("reader_lms_clients")
    );
}
