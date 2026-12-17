//! Gross-access columns come from a privileged lateral row. In its absence
//! the outer joins return only the same masked company data as before.
use super::Projection;
#[path = "settlement/scope.rs"]
mod scope;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("settlement_invoices", scope::settlement_invoices()),
    built_view!("settlement_credits", scope::settlement_credits()),
    built_view!("settlement_payments", scope::settlement_payments()),
    built_view!("settlement_refunds", scope::settlement_refunds()),
];
