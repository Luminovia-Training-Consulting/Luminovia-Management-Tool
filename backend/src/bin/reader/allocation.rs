//! One job and one lecturer per transaction. Only the authenticated command
//! login can insert these rows, and self-service cannot create an override.
use super::{Projection, commands::Commands};
use std::io::{self, Write};

#[path = "allocation/calendar.rs"]
mod calendar;
#[path = "allocation/restrictions.rs"]
mod restrictions;
#[path = "allocation/scope.rs"]
mod scope;
pub(crate) use scope::lecturer_requirements;
#[path = "allocation/terms.rs"]
mod terms;
#[cfg(test)]
#[path = "allocation/tests.rs"]
mod tests;
#[path = "allocation/write_core.rs"]
mod write_core;
#[path = "allocation/write_related.rs"]
mod write_related;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("allocation_scope", scope::allocation_scope()),
    built_view!("allocation_person", scope::allocation_person()),
    built_view!("allocation_contracts", scope::allocation_contracts()),
    built_view!("allocation_slots", calendar::allocation_slots()),
    built_view!("allocation_busy", calendar::allocation_busy()),
    built_view!("allocation_terms", terms::allocation_terms()),
    built_view!(
        "allocation_restrictions",
        restrictions::allocation_restrictions()
    ),
    built_view!("allocation_position", calendar::allocation_position()),
    built_view!("allocation_history", calendar::allocation_history()),
];
pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    use sea_query::{Expr, Query};

    let scope = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "allocation_scope"))
            .take(),
    );
    let [profile, jobs, claims, slots, overrides, ledger, events] = write_core::definitions();
    let [notices, audit, runs, rooms, members, origins] = write_related::definitions();
    c.install_built(
        "allocate_",
        scope,
        &[
            profile, jobs, claims, slots, overrides, ledger, events, notices, audit, runs, rooms,
            members, origins,
        ],
    )
}
