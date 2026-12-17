use super::{Projection, commands::Commands};

#[path = "handoffs/dates.rs"]
mod dates;
#[path = "handoffs/history.rs"]
mod history;
#[cfg(test)]
#[path = "handoffs/tests.rs"]
mod tests;
#[path = "handoffs/waiting.rs"]
mod waiting;
#[path = "handoffs/write_handoff.rs"]
mod write_handoff;
#[path = "handoffs/write_waiting.rs"]
mod write_waiting;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("waiting_own", waiting::waiting_own()),
    built_view!("waiting_subjects", waiting::waiting_subjects()),
    built_view!("waiting_times", waiting::waiting_times()),
    built_view!("handoff_history", history::handoff_history()),
    built_view!("handoff_quotes", history::handoff_quotes()),
    built_view!("handoff_terms", history::handoff_terms()),
    built_view!("handoff_source", history::handoff_source()),
    built_view!("handoff_dates", dates::handoff_dates()),
    built_view!("handoff_parties", dates::handoff_parties()),
];
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    write_handoff::commands(c)?;
    write_waiting::commands(c)
}
