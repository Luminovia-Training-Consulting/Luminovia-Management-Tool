//! Management-only inputs. Filter each data domain by its own permission.
use super::Projection;
use crate::training_dao::Scope::Readiness;
#[path = "training/availability.rs"]
mod availability;
#[path = "training/operations.rs"]
mod operations;
#[path = "training/visibility.rs"]
mod visibility;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("training_actor", availability::training_actor()),
    built_view!("training_shares", availability::training_shares()),
    built_view!("training_booked", availability::training_booked()),
    built_view!("training_receivables", availability::training_receivables()),
    built_view!("training_runs", visibility::training_runs()),
    built_view!("training_topics", visibility::training_topics()),
    built_view!("readiness_runs", visibility::readiness_runs()),
    built_view!("readiness_next_jobs", visibility::readiness_next_jobs()),
    built_view!("training_slots", Readiness.training_slots()),
    built_view!("training_positions", operations::training_positions()),
    built_view!("training_allocations", Readiness.training_allocations()),
    built_view!("training_staff_slots", Readiness.training_staff_slots()),
    built_view!("training_receipts", operations::training_receipts()),
    built_view!("training_escalations", operations::training_escalations()),
    built_view!("training_exam_settings", Readiness.exam_settings()),
    built_view!(
        "training_paper_versions",
        crate::exam_papers::versions(crate::exam_papers::Scope::Readiness)
    ),
    built_view!("training_overrides", operations::training_overrides()),
    built_view!("training_contacts", Readiness.start_contacts()),
    built_view!("training_prepared", Readiness.training_prepared()),
    built_view!("training_access_checks", Readiness.training_access_checks()),
    built_view!(
        "training_outlines",
        crate::outline_dao::training_outlines(Readiness)
    ),
];
