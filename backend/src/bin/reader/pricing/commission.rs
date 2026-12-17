use crate::commands::{Commands, allowed, uid};
use sea_query::{Expr, ExprTrait, Query};

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    let editable_job = |relation: &'static str, field: &'static str| {
        Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "pricing_editable"), "e")
                .and_where(Expr::col(("e", "id")).equals((relation, field)))
                .take(),
        )
    };
    let offer_editable = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "pricing_editable"), "e")
            .and_where(Expr::col(("e", "id")).equals(("job_commission_offers", "job_id")))
            .and_where(
                Expr::col(("e", "gross")).or(Expr::col(("e", "organisation_id"))
                    .equals(("job_commission_offers", "organisation_id"))
                    .and(
                        Expr::col("platform_percent_override")
                            .is_not_null()
                            .or(Expr::col("platform_share_per_teaching_day").is_not_null())
                            .or(Expr::col("platform_share_fixed_total").is_not_null()),
                    )),
            )
            .take(),
    );
    c.install_built(
        "",
        allowed("commission_writer"),
        &[
            ("commission_job", "id,terms_version,amount,total_amount,capacity", "public.jobs", editable_job("jobs", "id"), "select,update(capacity,terms_version,amount,total_amount)"),
            ("commission_quote", "job_id,organisation_id,gross_amount,gross_total_amount,platform_percent,platform_total_amount,lecturer_net_amount,lecturer_net_total_amount,currency,pricing_mode,regular_percent,senior_percent,policy_version,platform_percent_override,platform_share_per_teaching_day,platform_share_fixed_total,updated_at", "private.job_commission_offers", offer_editable, "select,insert,update(organisation_id,gross_amount,gross_total_amount,platform_percent,platform_total_amount,lecturer_net_amount,lecturer_net_total_amount,currency,pricing_mode,regular_percent,senior_percent,policy_version,platform_percent_override,platform_share_per_teaching_day,platform_share_fixed_total,updated_at)"),
            ("commission_audit", "actor_id,action,resource_id,details", "public.audit_events", Expr::col("actor_id").eq(uid()).and(Expr::col("action").eq("job.commission_configured")).and(editable_job("audit_events", "resource_id")), "insert(actor_id,action,resource_id,details)"),
        ],
    )?;
    Ok(())
}
