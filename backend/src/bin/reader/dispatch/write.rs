use crate::commands::{Commands, filtered_member, member, uid};
use sea_query::{Expr, ExprTrait, Query};

fn managed_job(field: &'static str) -> Expr {
    filtered_member(
        field,
        "dispatch_scope",
        "id",
        Expr::col("manager").or(Expr::col("company")),
    )
}

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    let actor = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "market_actor"))
            .take(),
    );
    c.install_built(
        "dispatch_write_",
        actor,
        &[
            (
                "jobs",
                "id,lifecycle_version,status,capacity",
                "public.jobs",
                managed_job("id"),
                "select,update(capacity,lifecycle_version)",
            ),
            (
                "classes",
                "id,organisation_id,name,meeting_url",
                "private.course_classes",
                member("organisation_id", "dispatch_companies", "id"),
                "select,update(id)",
            ),
            (
                "details",
                "job_id,organisation_id,class_id,class_name,meeting_url,contact",
                "private.job_dispatch",
                managed_job("job_id"),
                "select,insert,update(organisation_id,class_id,class_name,meeting_url,contact)",
            ),
            (
                "audit",
                "actor_id,action,resource_id,details",
                "public.audit_events",
                Expr::col("actor_id")
                    .eq(uid())
                    .and(Expr::col("action").is_in(["job.dispatch_saved", "job.briefing.saved"]))
                    .and(managed_job("resource_id")),
                "insert",
            ),
        ],
    )?;
    let manager = crate::commands::scalar_field("market_actor", "manager");
    c.install_built("dispatch_write_", manager, &[
        ("brief", "job_id,reference_url,reference_label,reference_description,contact_name,contact_email,contact_phone,contact_description,contact_visibility,version,updated_by,updated_at", "private.job_briefings", Expr::val(true), "select,insert,update(reference_url,reference_label,reference_description,contact_name,contact_email,contact_phone,contact_description,contact_visibility,version,updated_by,updated_at)"),
        ("requests", "actor_id,request_id,job_id,expected_version,request_payload,saved_version", "private.job_briefing_requests", Expr::col("actor_id").eq(uid()), "select,insert"),
    ])
}
