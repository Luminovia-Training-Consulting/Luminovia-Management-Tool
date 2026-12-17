//! Access gate, source job facts, and draft selection for staff publication.
use crate::commands::{path, uid};
use crate::reader_scope::grant;
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn publication_access() -> SelectStatement {
    let paths = path().is_in([
        "/rpc/job_publication_action",
        "/rpc/manual_assignment_candidates",
        "/rpc/job_publication_candidates",
        "/rpc/job_replacement_candidates",
        "/rpc/replace_job_lecturer",
        "/rpc/job_lifecycle",
        "/rpc/apply_job_direct_edit",
        "/rpc/decide_company_assignment_change",
        "/rpc/course_catalogue_json_apply",
        "/rpc/save_course_run",
    ]);
    let release_target = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "release_target"))
            .take(),
    );
    Query::select()
        .expr_as(uid(), "actor")
        .and_where(
            grant("courses.manage")
                .or(paths)
                .and(grant("jobs.manage"))
                .or(release_target),
        )
        .take()
}

pub(super) fn publication_jobs() -> SelectStatement {
    Query::select()
        .columns([
            ("j", "id"),
            ("j", "course_run_id"),
            ("j", "claim_deadline"),
            ("j", "lifecycle_version"),
            ("j", "company_internal"),
            ("j", "capacity"),
            ("j", "time_zone"),
            ("j", "rate_unit"),
            ("j", "delivery_type"),
            ("j", "amount"),
            ("j", "total_amount"),
            ("j", "currency"),
            ("j", "description"),
            ("r", "archived_at"),
            ("r", "own_lecturers_only"),
            ("r", "creation_origin"),
            ("r", "organisation_id"),
        ])
        .expr_as(Expr::col(("org", "id")), "active_company")
        .expr_as(Expr::col(("t", "description")), "template_description")
        .columns([
            ("t", "syllabus"),
            ("t", "building_block_id"),
            ("t", "building_block_source_id"),
            ("o", "pricing_mode"),
            ("o", "gross_amount"),
            ("o", "gross_total_amount"),
            ("o", "regular_percent"),
            ("o", "senior_percent"),
            ("o", "platform_percent_override"),
            ("o", "platform_share_fixed_total"),
            ("o", "platform_share_per_teaching_day"),
            ("o", "training_components"),
            ("j", "status"),
            ("j", "terms_version"),
            ("j", "urgent_reopened_at"),
            ("j", "created_by"),
            ("r", "template_id"),
        ])
        .expr_as(Expr::col(("p", "state")), "audience_state")
        .columns([("p", "audience"), ("p", "selection_ends_at")])
        .from_as(("public", "jobs"), "j")
        .join_as(
            JoinType::LeftJoin,
            ("public", "course_runs"),
            "r",
            Expr::col(("r", "id")).equals(("j", "course_run_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("public", "course_templates"),
            "t",
            Expr::col(("t", "id")).equals(("r", "template_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("public", "organisations"),
            "org",
            Expr::col(("org", "id"))
                .equals(("r", "organisation_id"))
                .and(Expr::col(("org", "archived_at")).is_null()),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "job_commission_offers"),
            "o",
            Expr::col(("o", "job_id")).equals(("j", "id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "job_publication_plans"),
            "p",
            Expr::col(("p", "job_id")).equals(("j", "id")),
        )
        .and_where(super::access())
        .take()
}

pub(super) fn publication_drafts() -> SelectStatement {
    let manager = grant("courses.manage");
    Query::select()
        .column(("j", sea_query::Asterisk))
        .from_as(("private", "publication_jobs"), "j")
        .and_where(Expr::col(("j", "status")).eq("draft"))
        .and_where(Expr::col(("j", "course_run_id")).is_not_null())
        .and_where(manager)
        .take()
}
