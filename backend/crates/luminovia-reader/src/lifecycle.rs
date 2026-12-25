//! Course duplication and offer management are independent capabilities.
//! Copy only unpublished runs. Creating a linked draft requires both grants.
use super::{
    commands::{Commands, path, scalar_field, uid},
    reader_scope::grant,
};
use sea_query::{Expr, ExprTrait, Query};
use std::io::{self, Write};

fn manage() -> Expr {
    scalar_field("market_actor", "manager").and(path().is_in([
        "/rpc/review_training_block",
        "/rpc/manage_job_offer",
        "/rpc/set_job_status",
        "/rpc/apply_job_direct_edit",
        "/rpc/decide_company_assignment_change",
        "/rpc/course_catalogue_json_apply",
        "/rpc/save_course_run",
    ]))
}
fn duplicate() -> Expr {
    grant("courses.manage")
        .and(path().is_in(["/rpc/duplicate_course_run", "/rpc/manage_job_offer"]))
}
fn notice() -> Expr {
    let cancelled = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "lifecycle_claims"), "c")
        .and_where(Expr::col(("c", "job_id")).equals(("notifications", "resource_id")))
        .and_where(Expr::col(("c", "lecturer_id")).equals(("notifications", "user_id")))
        .and_where(Expr::col(("c", "status")).eq("cancelled"))
        .take();
    Expr::col("kind")
        .eq("job_reopened")
        .and(Expr::exists(cancelled))
}
fn event() -> Expr {
    Expr::col("actor_id")
        .eq(uid())
        .and(Expr::col("action").is_in([
            "job.status.published",
            "job.status.draft",
            "job.status.archived",
            "job.lifecycle.edit",
            "job.lifecycle.edit_metadata",
            "job.lifecycle.draft",
            "job.lifecycle.published",
            "job.lifecycle.archived",
            "job.lifecycle.reopen",
            "job.lifecycle.duplicate",
            "job.company_assigned",
        ]))
}
pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    c.install_built(
        "lifecycle_",
        manage(),
        &[
            (
                "offer",
                "id,status,lifecycle_version,course_run_id,title,description,\
                 customer_name,delivery_type,location,time_zone,amount,currency,rate_unit,\
                 total_amount,terms,terms_version,requires_contract,claim_deadline,\
                 created_by,capacity,capacity_basis,company_internal",
                "public.jobs",
                Expr::val(true),
                "select,update(capacity,status,lifecycle_version,title,description,\
                 customer_name,delivery_type,location,time_zone,terms,terms_version,\
                 claim_deadline)",
            ),
            (
                "slots",
                "id,job_id,course_session_id,starts_at,ends_at",
                "public.job_sessions",
                Expr::val(true),
                "select,insert(job_id,course_session_id,starts_at,ends_at),delete",
            ),
            (
                "subjects",
                "job_id,topic_id",
                "public.job_requirements",
                Expr::val(true),
                "select,insert,delete",
            ),
            (
                "company",
                "id,name",
                "public.organisations",
                Expr::col("archived_at").is_null(),
                "select,update(id)",
            ),
            (
                "runs",
                "id,organisation_id,template_id,time_zone,delivery_type,published,\
                 archived_at,teaching_language",
                "public.course_runs",
                Expr::val(true),
                "select,update(organisation_id,template_id,time_zone,delivery_type,teaching_language)",
            ),
            (
                "templates",
                "id,owner_organisation_id",
                "public.course_templates",
                Expr::col("archived_at").is_null(),
                "select,update(id)",
            ),
            (
                "defaults",
                "organisation_id,contact_id",
                "private.company_dispatch_settings",
                Expr::col("contact_id").is_not_null(),
                "select",
            ),
            (
                "claims",
                "id,job_id,status,lecturer_id",
                "public.job_claims",
                Expr::val(true),
                "select",
            ),
            (
                "emergency",
                "source_claim_id",
                "private.emergency_assignment_days",
                Expr::val(true),
                "select",
            ),
            (
                "notices",
                "user_id,kind,resource_id,created_at,read_at,id",
                "public.notifications",
                notice(),
                "select,insert(user_id,kind,resource_id),update(created_at,read_at)",
            ),
            (
                "events",
                "actor_id,action,resource_id,details",
                "public.audit_events",
                event(),
                "insert",
            ),
        ],
    )?;
    c.install_built(
        "lifecycle_",
        manage().and(grant("courses.manage")),
        &[
            (
                "course_slots",
                "id,course_run_id,starts_at,ends_at",
                "public.course_sessions",
                Expr::val(true),
                "select,insert(course_run_id,starts_at,ends_at),update(id),delete",
            ),
            (
                "new_offer",
                "id,status,course_run_id,title,description,customer_name,delivery_type,\
                 location,time_zone,amount,currency,rate_unit,total_amount,terms,\
                 requires_contract,created_by,capacity,capacity_basis,company_internal",
                "public.jobs",
                Expr::col("status")
                    .eq("draft")
                    .and(Expr::col("created_by").eq(uid())),
                "select(id),insert",
            ),
            (
                "prices",
                "job_id,organisation_id,gross_amount,gross_total_amount,platform_percent,\
                 platform_total_amount,lecturer_net_amount,lecturer_net_total_amount,\
                 currency,pricing_mode,regular_percent,senior_percent,policy_version,\
                 platform_percent_override,training_components,training_creation_preset,\
                 platform_share_per_teaching_day,platform_share_fixed_total",
                "private.job_commission_offers",
                grant("finance.gross.read"),
                "select,insert",
            ),
        ],
    )?;
    c.install_built(
        "duplicate_",
        duplicate(),
        &[
            (
                "source",
                "id,template_id,organisation_id,time_zone,delivery_type,venue,\
                 teaching_language,own_lecturers_only",
                "public.course_runs",
                Expr::val(true),
                "select,update(id)",
            ),
            (
                "target",
                "id,template_id,organisation_id,time_zone,delivery_type,venue,published,\
                 teaching_language,own_lecturers_only,creation_origin",
                "public.course_runs",
                Expr::col("published").not(),
                "select(id),insert",
            ),
            (
                "times",
                "course_run_id,starts_at,ends_at",
                "public.course_sessions",
                Expr::val(true),
                "select,insert",
            ),
            (
                "events",
                "actor_id,action,resource_id,details",
                "public.audit_events",
                Expr::col("actor_id")
                    .eq(uid())
                    .and(Expr::col("action").eq("course.run.duplicated")),
                "insert",
            ),
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::PostgresQueryBuilder;
    fn predicate(value: Expr) -> String {
        Query::select().expr(value).to_string(PostgresQueryBuilder)
    }
    #[test]
    fn copying_a_run_does_not_grant_job_management() {
        let copy = predicate(duplicate());
        let edit = predicate(manage());
        assert!(copy.contains("'courses.manage'"));
        assert!(copy.contains("'/rpc/duplicate_course_run'"));
        assert!(!copy.contains("'/rpc/set_job_status'"));
        assert!(!edit.contains("'/rpc/duplicate_course_run'"));
        assert!(edit.contains("market_actor"));
    }
    #[test]
    fn reopening_notice_requires_the_cancelled_lecturer_of_this_job() {
        let sql = predicate(notice());
        for marker in [
            "'job_reopened'",
            "'cancelled'",
            r#""c"."job_id" = "notifications"."resource_id""#,
            r#""c"."lecturer_id" = "notifications"."user_id""#,
        ] {
            assert!(sql.contains(marker), "{sql}");
        }
    }
}
