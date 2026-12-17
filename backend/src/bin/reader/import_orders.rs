//! Company course imports are scoped to one current client membership.
//! The actor may retry a receipt only while each destination still belongs to it.
use super::{Projection, commands::Commands};

#[path = "import_orders/built.rs"]
mod built;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("order_import_scope", built::scope()),
    built_view!("order_import_replay", built::replay()),
];

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    built::commands(c)
}
