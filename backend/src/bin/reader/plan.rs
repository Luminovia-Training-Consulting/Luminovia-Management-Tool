use super::{Projection, commands::Commands};
pub(super) const PROJECTIONS: &[Projection] = &[Projection::new(
    "plan_price_authority",
    r#"select j.id,j.created_by,j.company_internal,
 o.platform_percent_override is not null or o.platform_share_per_teaching_day is not null as priced,
 exists(select from private.reader_grants where permission='finance.gross.read') gross,
 exists(select from private.reader_grants where permission='courses.pricing.manage') pricing
 from private.plan_cat_actor a join public.jobs j on a.jobs and (a.actor=j.created_by or exists(select from private.reader_grants where permission='finance.gross.read'))
 join private.job_commission_offers o on o.job_id=j.id"#,
)];
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install(
        "plan_batch_",
        "exists(select from private.plan_cat_actor)",
        &[
            (
                "account",
                "id",
                "public.profiles",
                "id=auth.uid() and active",
                "select,update(id)",
            ),
            (
                "roles",
                "role",
                "public.user_roles",
                "user_id=auth.uid() and role in ('admin','owner','management')",
                "select,update(role)",
            ),
            (
                "platform",
                "enabled",
                "private.platform_lms_settings",
                "singleton",
                "select,update(enabled)",
            ),
            (
                "receipts",
                "actor_id,request_id,request_digest,operation_receipts",
                "private.platform_json_plan_receipts",
                "actor_id=auth.uid()",
                "select,insert",
            ),
        ],
    )
}
