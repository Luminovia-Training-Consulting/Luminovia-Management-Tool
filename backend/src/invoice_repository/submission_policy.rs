//! Shared by learner eligibility and the isolated files worker.
use jiff::Timestamp;

/// A team date replaces the default. A personal extension can only lengthen it.
pub(super) fn assignment_due(
    base: Timestamp,
    team: Option<Timestamp>,
    extension: Option<Timestamp>,
) -> Timestamp {
    let due = team.unwrap_or(base);
    extension.map_or(due, |at| due.max(at))
}

pub(super) fn may_attempt(previous: Option<i32>, review: Option<&str>, limit: i32) -> bool {
    match previous {
        None => limit > 0,
        Some(n) => n < limit && review == Some("revision_requested"),
    }
}
