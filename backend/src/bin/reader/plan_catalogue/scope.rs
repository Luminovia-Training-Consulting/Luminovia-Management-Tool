//! Actor and planning scope projections.
use crate::commands::{path, setting_uuid, uid};
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

use crate::reader_scope::grant;

fn management() -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "reader_roles"))
            .and_where(Expr::col("role").is_in(["admin", "management"]))
            .take(),
    )
}

pub(super) fn plan_cat_actor() -> SelectStatement {
    Query::select()
        .expr_as(uid(), "actor")
        .expr_as(grant("jobs.manage"), "jobs")
        .expr_as(grant("courses.manage"), "courses")
        .expr_as(grant("organisations.manage"), "companies")
        .expr_as(management(), "management")
        .expr_as(setting_uuid("luminovia.plan_company"), "company")
        .expr_as(setting_uuid("luminovia.plan_job"), "job")
        .expr_as(setting_uuid("luminovia.plan_key"), "request_id")
        .from(("private", "reader_installation"))
        .and_where(Expr::col("edition").eq("internal"))
        .and_where(path().eq("/rpc/platform_json_plan"))
        .and_where(crate::plan::authorized_role())
        .take()
}

pub(super) fn plan_cat_job() -> SelectStatement {
    let commissioned = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "job_commission_offers"), "o")
            .and_where(Expr::col(("o", "job_id")).equals(("j", "id")))
            .and_where(Expr::col(("o", "pricing_mode")).eq("role_split"))
            .take(),
    );
    let owner = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "reader_job_owners"), "x")
            .and_where(Expr::col(("x", "job_id")).equals(("j", "id")))
            .and_where(Expr::col(("x", "organisation_id")).equals(("a", "company")))
            .take(),
    );
    Query::select()
        .columns([
            ("j", "id"),
            ("j", "status"),
            ("j", "delivery_type"),
            ("j", "lifecycle_version"),
            ("j", "terms_version"),
        ])
        .expr_as(commissioned, "commissioned")
        .from_as(("public", "jobs"), "j")
        .join_as(
            JoinType::InnerJoin,
            ("private", "plan_cat_actor"),
            "a",
            Expr::col(("a", "jobs"))
                .and(Expr::col(("j", "id")).equals(("a", "job")))
                .and(owner),
        )
        .take()
}

pub(super) fn plan_cat_busy() -> SelectStatement {
    Query::select()
        .column(("j", "course_run_id"))
        .from_as(("public", "jobs"), "j")
        .join_as(
            JoinType::InnerJoin,
            ("private", "plan_cat_actor"),
            "a",
            Expr::col(("a", "jobs")).and(Expr::col(("a", "courses"))),
        )
        .and_where(Expr::col(("j", "course_run_id")).eq(setting_uuid("luminovia.plan_run")))
        .and_where(Expr::col(("j", "status")).is_in(["draft", "published", "filled"]))
        .take()
}
