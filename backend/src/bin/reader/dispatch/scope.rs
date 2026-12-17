//! Job visibility, pricing disclosure, and briefing release facts.
use crate::reader_scope::grant;
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn dispatch_scope() -> SelectStatement {
    let company_jobs = Query::select()
        .column(("x", "job_id"))
        .from_as(("private", "reader_job_owners"), "x")
        .join_as(
            JoinType::InnerJoin,
            ("private", "dashboard_memberships"),
            "d",
            Expr::col(("d", "organisation_id")).equals(("x", "organisation_id")),
        )
        .take();
    let released = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "reader_customer_jobs"), "x")
            .and_where(Expr::col(("x", "id")).equals(("j", "id")))
            .take(),
    );
    let assigned = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "job_claims"), "c")
            .and_where(Expr::col(("c", "job_id")).equals(("j", "id")))
            .and_where(Expr::col(("c", "lecturer_id")).equals(("a", "id")))
            .and_where(Expr::col(("c", "status")).eq("confirmed"))
            .take(),
    );
    Query::select()
        .columns([
            ("j", "id"),
            ("j", "status"),
            ("j", "lifecycle_version"),
            ("j", "capacity"),
            ("j", "capacity_basis"),
            ("j", "course_run_id"),
            ("r", "organisation_id"),
        ])
        .expr_as(Expr::col(("r", "archived_at")).is_not_null(), "archived")
        .expr_as(Expr::col(("o", "id")).is_not_null(), "active")
        .columns([("a", "manager"), ("a", "teacher")])
        .expr_as(grant("courses.manage"), "courses")
        .expr_as(grant("finance.gross.read"), "gross")
        .expr_as(Expr::col(("v", "id")).is_not_null(), "visible")
        .expr_as(Expr::col(("m", "job_id")).is_not_null(), "company")
        .expr_as(released, "released")
        .expr_as(assigned, "assigned")
        .from_as(("public", "jobs"), "j")
        .join_as(
            JoinType::CrossJoin,
            ("private", "market_actor"),
            "a",
            Expr::val(true),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "reader_visible_jobs"),
            "v",
            Expr::col(("v", "id")).equals(("j", "id")),
        )
        .join_subquery(
            JoinType::LeftJoin,
            company_jobs,
            "m",
            Expr::col(("m", "job_id")).equals(("j", "id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("public", "course_runs"),
            "r",
            Expr::col(("r", "id")).equals(("j", "course_run_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("public", "organisations"),
            "o",
            Expr::col(("o", "id"))
                .equals(("r", "organisation_id"))
                .and(Expr::col(("o", "archived_at")).is_null()),
        )
        .and_where(
            Expr::col(("v", "id"))
                .is_not_null()
                .or(Expr::col(("m", "job_id")).is_not_null()),
        )
        .take()
}

pub(super) fn dispatch_prices() -> SelectStatement {
    Query::select()
        .columns([
            ("j", "id"),
            ("j", "total_amount"),
            ("o", "pricing_mode"),
            ("o", "gross_total_amount"),
        ])
        .expr_as(Expr::col(("o", "job_id")).is_not_null(), "commissioned")
        .from_as(("public", "jobs"), "j")
        .join_as(
            JoinType::InnerJoin,
            ("private", "dispatch_scope"),
            "a",
            Expr::col(("a", "id"))
                .equals(("j", "id"))
                .and(Expr::col(("a", "visible"))),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "job_commission_offers"),
            "o",
            Expr::col(("o", "job_id")).equals(("j", "id")),
        )
        .take()
}

pub(super) fn dispatch_references() -> SelectStatement {
    Query::select()
        .columns([
            ("b", "job_id"),
            ("b", "version"),
            ("b", "contact_visibility"),
        ])
        .from_as(("private", "job_briefings"), "b")
        .join_as(
            JoinType::InnerJoin,
            ("private", "dispatch_scope"),
            "a",
            Expr::col(("a", "id")).equals(("b", "job_id")),
        )
        .and_where(Expr::col(("a", "visible")))
        .take()
}

pub(super) fn dispatch_brief() -> SelectStatement {
    Query::select()
        .columns([
            ("b", "job_id"),
            ("b", "reference_url"),
            ("b", "reference_label"),
            ("b", "reference_description"),
            ("b", "contact_name"),
            ("b", "contact_email"),
            ("b", "contact_phone"),
            ("b", "contact_description"),
        ])
        .from_as(("private", "job_briefings"), "b")
        .join_as(
            JoinType::InnerJoin,
            ("private", "dispatch_scope"),
            "a",
            Expr::col(("a", "id")).equals(("b", "job_id")),
        )
        .and_where(Expr::col(("a", "visible")))
        .and_where(Expr::col(("a", "released")))
        .take()
}
