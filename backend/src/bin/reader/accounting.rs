//! Invoice evidence is scoped by source and actor. Restrict company reads
//! even when the actor also has global financial privileges.
use super::Projection;
#[path = "accounting/facts.rs"]
mod facts;
#[path = "accounting/register.rs"]
mod register;
#[path = "accounting/write.rs"]
mod write;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("register_candidates", facts::register_candidates()),
    built_view!("register_staffing", facts::register_staffing()),
    built_view!(
        "register_staffing_sessions",
        facts::register_staffing_sessions()
    ),
    built_view!("register_released", facts::register_released()),
    built_view!("journal_credits", facts::journal_credits()),
    built_view!("journal_refunds", facts::journal_refunds()),
    built_view!("journal_repayments", facts::journal_repayments()),
    built_view!("journal_expenses", facts::journal_expenses()),
    built_view!("register_snapshots", register::register_snapshots()),
    built_view!("register_lecturer", register::register_lecturer()),
    built_view!(
        "register_lecturer_links",
        register::register_lecturer_links()
    ),
    built_view!("register_lecturer_paid", register::register_lecturer_paid()),
    built_view!("register_customer", register::register_customer()),
    built_view!(
        "register_customer_links",
        register::register_customer_links()
    ),
    built_view!("register_customer_paid", register::register_customer_paid()),
    built_view!("register_notes", register::register_notes()),
];

pub(super) fn commands(
    c: &mut crate::commands::Commands<'_, impl std::io::Write>,
) -> std::io::Result<()> {
    write::commands(c)
}
