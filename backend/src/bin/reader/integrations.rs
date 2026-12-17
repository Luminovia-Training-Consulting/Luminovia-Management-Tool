//! Human administration only. No delivery payloads, worker leases, key
//! hashes or signing secrets are selected by these projections.
use super::{Projection, commands::Commands};
use sea_query::{Expr, ExprTrait, Query};

#[path = "integrations/capacity.rs"]
mod capacity;
#[path = "integrations/facts.rs"]
mod facts;
#[path = "integrations/hooks.rs"]
mod hooks;
#[path = "integrations/keys.rs"]
mod keys;
#[path = "integrations/scope.rs"]
mod scope;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("integration_authorities", scope::authorities()),
    built_view!("integration_actor", scope::actor()),
    built_view!("integration_company", scope::company()),
    built_view!("integration_target", scope::target()),
    built_view!("integration_key_facts", facts::key_facts()),
    built_view!("integration_keys", facts::keys()),
    built_view!("integration_hook_facts", facts::hook_facts()),
    built_view!("integration_hooks", facts::hooks()),
    built_view!("integration_deliveries", facts::deliveries()),
    built_view!("integration_candidates", capacity::candidates()),
    built_view!("integration_capacity", capacity::capacity()),
];

fn company(condition: Expr) -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "integration_company"))
            .and_where(condition)
            .take(),
    )
}

fn selected_key() -> Expr {
    Expr::tuple([Expr::col("organisation_id"), Expr::col("id")]).eq(Expr::from(
        Query::select()
            .columns(["company", "target_key"])
            .from(("private", "integration_company"))
            .take(),
    ))
}

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    keys::commands(c)?;
    hooks::commands(c)
}

#[test]
fn command_grants_keep_secrets_write_only_and_pin_the_candidate() {
    let mut output = Vec::new();
    commands(&mut Commands::new(&mut output, Some("integration_test"))).unwrap();
    let sql = String::from_utf8(output).unwrap();
    assert!(sql.contains("grant select(id,version),insert(organisation_id,label,secret_hash,issued_by,expires_at,purpose) on private.integration_manage_create"));
    assert!(sql.contains("grant select(id),insert(integration_id,integration_version,destination,premium_events,signing_secret,accounting_issuer) on private.integration_subscribe_hook"));
    assert!(sql.contains("integration_candidates"));
    assert!(sql.contains("issuer_authorized"));
    assert!(sql.contains("luminovia.integration_alias"));
}
