//! Release operations bind an authorized claim. Existing access from course
//! enrolment and explicit chat membership is independent of that claim.
use super::{Projection, commands::Commands};

#[path = "release/claims.rs"]
mod claims;
#[path = "release/decision.rs"]
mod decision;
#[path = "release/handover.rs"]
mod handover;
#[path = "release/target.rs"]
mod target;
#[cfg(test)]
#[path = "release/tests.rs"]
mod tests;
#[path = "release/write_decision.rs"]
mod write_decision;
#[path = "release/write_release.rs"]
mod write_release;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("decision_target", decision::decision_target()),
    built_view!("decision_pending", decision::decision_pending()),
    built_view!("decision_invoices", decision::decision_invoices()),
    built_view!("decision_sessions", decision::decision_sessions()),
    built_view!("release_claims_v2", claims::release_claims_v2()),
    built_view!("release_session_times", claims::release_session_times()),
    built_view!("release_items_v2", claims::release_items_v2()),
    built_view!("release_target", target::release_target()),
    built_view!("release_facts", claims::release_facts()),
    built_view!("release_managers", handover::release_managers()),
    built_view!("release_successors", handover::release_successors()),
    built_view!("handover_claims", handover::handover_claims()),
    built_view!("handover_sessions", handover::handover_sessions()),
    built_view!("handover_blocks", handover::handover_blocks()),
    built_view!("handover_training_ends", handover::handover_training_ends()),
];
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    write_decision::commands(c)?;
    write_release::commands(c)
}
