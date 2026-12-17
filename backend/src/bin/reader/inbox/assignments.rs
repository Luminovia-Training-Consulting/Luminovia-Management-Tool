use super::Projection;
use crate::commands::uid;
use crate::reader_scope::grant;
use sea_query::extension::postgres::PgBinOper;
use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

#[path = "assignments/credentials.rs"]
mod credentials;
#[path = "assignments/jobs.rs"]
mod jobs;
#[path = "assignments/offers.rs"]
mod offers;
#[path = "assignments/removal.rs"]
mod removal;

// An old receipt alone never grants access to the job or company.
pub(crate) const ASSIGNMENTS: &[Projection] = &[
    built_view!("notice_enquiries", notice_enquiries()),
    built_view!("notice_jobs", jobs::notice_jobs()),
    built_view!("notice_job_access", jobs::notice_job_access()),
    built_view!("notice_claim_facts", jobs::notice_claim_facts()),
    built_view!("notice_removal_keys", removal::notice_removal_keys()),
    built_view!("notice_removal_details", removal::notice_removal_details()),
    built_view!("notice_sessions", jobs::notice_sessions()),
    built_view!("notice_appeals", removal::notice_appeals()),
    built_view!("notice_substitutions", removal::notice_substitutions()),
    built_view!("notice_partial", removal::notice_partial()),
    built_view!("notice_withdrawals", removal::notice_withdrawals()),
    built_view!("notice_changes", notice_changes()),
    built_view!("notice_offers", offers::notice_offers()),
    built_view!("notice_offer_slots", offers::notice_offer_slots()),
    built_view!("notice_offer_plan", offers::notice_offer_plan()),
    built_view!(
        "notice_offer_requirements",
        offers::notice_offer_requirements()
    ),
    built_view!("notice_taxonomy", offers::notice_taxonomy()),
    built_view!("notice_credentials", credentials::notice_credentials()),
];

fn notice_enquiries() -> SelectStatement {
    Query::select()
        .column("id")
        .from(("private", "website_enquiries"))
        .and_where(grant("organisations.manage"))
        .take()
}

fn notice_changes() -> SelectStatement {
    let patch_missing = || Expr::col(("r", "company_review_patch")).is_null();
    let requester = Expr::col(("r", "requester_id"))
        .eq(uid())
        .and(Expr::col(("m", "organisation_id")).is_not_null())
        .and(patch_missing().or(
            Expr::col(("r", "company_review_organisation_id")).equals(("m", "organisation_id")),
        ));
    let lecturer = patch_missing()
        .and(Expr::col(("c", "lecturer_id")).eq(uid()))
        .and(crate::reader_scope::teaching_role());
    let admin_role = Query::select()
        .expr(1)
        .from(("private", "reader_roles"))
        .and_where(Expr::col("role").is_in(["admin", "owner", "management"]))
        .take();
    let manager = grant("jobs.manage").and(patch_missing().or(Expr::exists(admin_role)));
    Query::select()
        .column(("r", "id"))
        .expr_as(
            Expr::col(("r", "original")).binary(PgBinOper::CastJsonField, "title"),
            "title",
        )
        .from_as(("private", "assignment_change_requests"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "id")).equals(("r", "claim_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id")).equals(("c", "job_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("public", "course_runs"),
            "run",
            Expr::col(("run", "id")).equals(("j", "course_run_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "claim_revenue_ledger"),
            "l",
            Expr::col(("l", "claim_id")).equals(("c", "id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "notice_contacts"),
            "m",
            Expr::col(("m", "organisation_id")).eq(Func::coalesce([
                Expr::col(("l", "organisation_id")),
                Expr::col(("run", "organisation_id")),
            ])),
        )
        .and_where(requester.or(lecturer).or(manager))
        .take()
}

#[test]
fn notice_changes_preserve_company_scope_and_independent_manager_permission() {
    let sql = notice_changes().to_string(sea_query::PostgresQueryBuilder);
    assert_eq!(
        sql.matches(r#""r"."company_review_patch" IS NULL"#).count(),
        3
    );
    for marker in [
        "COALESCE",
        "company_review_organisation_id",
        "senior_lecturer",
        "jobs.manage",
        "management",
    ] {
        assert!(sql.contains(marker), "{sql}");
    }
}
