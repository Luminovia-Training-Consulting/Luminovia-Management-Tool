use super::Projection;

#[path = "pricing/commission.rs"]
mod commission;
#[path = "pricing/identity.rs"]
mod identity;
#[path = "pricing/jobs.rs"]
mod jobs;
#[cfg(test)]
#[path = "pricing/tests.rs"]
mod tests;
#[path = "pricing/visibility.rs"]
mod visibility;
#[path = "pricing/writes.rs"]
mod writes;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("pricing_personal", identity::pricing_personal()),
    built_view!("pricing_admin", identity::pricing_admin()),
    built_view!("pricing_capabilities", identity::pricing_capabilities()),
    built_view!("pricing_policy", visibility::pricing_policy()),
    built_view!("pricing_teachers", identity::pricing_teachers()),
    built_view!(
        "pricing_visible_policy",
        visibility::pricing_visible_policy()
    ),
    built_view!("pricing_policy_slots", visibility::pricing_policy_slots()),
    built_view!("pricing_editable", visibility::pricing_editable()),
    built_view!("pricing_internal", jobs::pricing_internal()),
    built_view!("pricing_jobs", jobs::pricing_jobs()),
    built_view!("pricing_slots", jobs::pricing_slots()),
    built_view!("pricing_accepted", jobs::pricing_accepted()),
    built_view!("pricing_clients", jobs::pricing_clients()),
    built_view!("pricing_presets", jobs::pricing_presets()),
];

// Every updatable view is bound to the separate command login. Even an
// authenticated staff member through PostgREST cannot use that connection.
// Reinstallation without a writer disables existing grants and the guard.
pub(super) fn commands(
    access: &mut super::commands::Commands<'_, impl std::io::Write>,
) -> std::io::Result<()> {
    use sea_query::{Expr, ExprTrait, Query};
    access.guard("pricing_writer", super::commands::allowed("pricing_admin"))?;
    let capability = Query::select()
        .expr(Expr::val(1))
        .from(("private", "pricing_capabilities"))
        .and_where(Expr::col("gross").or(Expr::col("price_own")))
        .take();
    access.guard("commission_writer", Expr::exists(capability))?;
    commission::commands(access)?;
    writes::commands(access)
}
