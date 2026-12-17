use crate::commands::{Commands, allowed, member, uid};
use sea_query::{Expr, ExprTrait, Query};

fn unclaimed() -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "job_claims"), "c")
            .and_where(Expr::col(("c", "job_id")).equals(("jobs", "id")))
            .take(),
    )
    .not()
}

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    let no_import = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "training_block_imports"), "b")
            .and_where(Expr::col(("b", "job_id")).equals(("jobs", "id")))
            .take(),
    )
    .not();
    let role_split = || Expr::col("pricing_mode").eq("role_split");
    let revenue = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "pricing_internal"), "j")
            .and_where(Expr::col(("j", "id")).equals(("internal_course_revenue", "job_id")))
            .and_where(Expr::col(("j", "company_internal")))
            .and_where(Expr::col(("j", "confirmed")))
            .take(),
    );
    c.install_built("", allowed("pricing_writer"), &[
        ("price_defaults", "singleton,regular_percent,senior_percent,version,updated_by,updated_at", "private.compensation_policy", Expr::col("singleton"), "select,insert,update(regular_percent,senior_percent,version,updated_by,updated_at)"),
        ("price_unclaimed_jobs", "id,terms_version,capacity", "public.jobs", unclaimed().and(no_import), "select,update(capacity,terms_version)"),
        ("price_unclaimed_offers", "job_id,policy_version,gross_amount,gross_total_amount,regular_percent,senior_percent,platform_percent,lecturer_net_amount,lecturer_net_total_amount,platform_total_amount", "private.job_commission_offers",
            role_split().and(Expr::col("platform_share_fixed_total").is_null())
                .and(Expr::col("platform_share_per_teaching_day").is_null())
                .and(Expr::col("platform_percent_override").is_null())
                .and(member("job_id", "price_unclaimed_jobs", "id")),
            "select,update(policy_version,regular_percent,senior_percent,platform_percent,lecturer_net_amount,lecturer_net_total_amount,platform_total_amount)"),
        ("price_job", "id,terms_version,capacity", "public.jobs", Expr::col("status").is_in(["draft", "published"]).and(unclaimed()), "select,update(capacity,terms_version)"),
        ("price_offer", "job_id,training_components,updated_at", "private.job_commission_offers", role_split().and(member("job_id", "price_job", "id")), "select,update(training_components,updated_at)"),
        ("price_preset", "id,organisation_id,name,currency,revision,base_rate,rate_unit,configuration,updated_at,archived_at", "private.training_commercial_presets",
            member("organisation_id", "pricing_clients", "id"),
            "select,insert(organisation_id,name,currency,base_rate,rate_unit,configuration),update(name,currency,base_rate,rate_unit,configuration,revision,archived_at,updated_at)"),
        ("price_revenue", "job_id,amount,calculation,updated_at", "private.internal_course_revenue", revenue, "select,insert(job_id,amount,calculation,updated_at),update(amount,calculation,updated_at)"),
        ("price_teacher", "user_id,mode,percent,daily_rate,currency,version,updated_by,updated_at", "private.lecturer_compensation", member("user_id", "pricing_teachers", "id"), "select,insert(user_id,mode,percent,daily_rate,currency,version,updated_by),update(mode,percent,daily_rate,currency,version,updated_by,updated_at)"),
        ("price_audit", "actor_id,action,resource_id,details", "public.audit_events", Expr::col("actor_id").eq(uid()).and(Expr::col("action").is_in([
            "compensation.policy_changed", "lecturer.compensation_changed", "finance.internal_course_price_saved",
            "job.commercial_components_saved", "organisation.commercial_preset_saved", "organisation.commercial_preset_archived",
        ])), "insert(actor_id,action,resource_id,details)"),
    ])
}
