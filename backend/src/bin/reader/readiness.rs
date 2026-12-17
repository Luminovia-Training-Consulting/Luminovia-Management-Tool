//! Access-filtered course and daily assignment facts. No caller-supplied SQL.
use super::Projection;
#[cfg(test)]
use super::commands::Commands;
#[path = "readiness_dao.rs"]
mod dao;
#[path = "readiness_actor.rs"]
mod actor;
#[path = "readiness_allocations.rs"]
mod allocations;
#[path = "readiness_delivery.rs"]
mod delivery;
#[path = "readiness_policies.rs"]
mod policies;
#[path = "readiness_index.rs"]
mod index;
#[path = "readiness_people.rs"]
mod people;
#[path = "readiness_contacts.rs"]
mod contacts;
#[path = "readiness_meeting.rs"]
mod meeting;
#[path = "readiness_files.rs"]
mod files;
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("start_actor", actor::start_actor()),
    built_view!("start_allowed", actor::start_allowed()),
    built_view!("start_run_index_v2", index::start_run_index_v2()),
    built_view!("start_run_times", dao::start_run_times()),
    built_view!("start_staff", dao::start_staff()),
    built_view!("start_policies", policies::start_policies()),
    built_view!("start_allocations", allocations::start_allocations()),
    built_view!("start_delivery", delivery::start_delivery()),
    built_view!("start_delivery_slots", crate::training_dao::Scope::Readiness.start_delivery_slots()),
    built_view!("start_settings", dao::start_settings()),
    built_view!("start_tasks", dao::start_tasks()),
    built_view!("start_people", people::start_people()),
    built_view!("start_jobs", dao::start_jobs()),
    built_view!("start_teaching", people::start_teaching()),
    built_view!("start_contacts", contacts::start_contacts()),
    built_view!("start_preparation", dao::start_preparation()),
    built_view!("start_meeting_target", meeting::start_meeting_target()),
    built_view!("start_meeting_times", meeting::start_meeting_times()),
    built_view!("start_meeting_scope", meeting::start_meeting_scope()),
    built_view!("start_job_files", files::start_job_files()),
    built_view!("start_materials", files::start_materials()),
];

#[path = "readiness_write/mod.rs"]
mod write;
pub(super) use write::commands;

#[test]
fn confirmation_timestamps_are_writable_only_in_writer_installations() {
    for login in [None, Some("fixture_writer")] {
        let mut output = Vec::new();
        commands(&mut Commands::new(&mut output, login)).unwrap();
        let generated = String::from_utf8(output).unwrap();
        for (relation, field) in [
            ("start_confirm_days", "prepared_at"),
            ("start_confirm_access", "confirmed_at"),
        ] {
            let suffix = format!(" on private.{relation} to authenticated;");
            let grant = generated
                .lines()
                .find(|line| line.trim_start().starts_with("grant ") && line.ends_with(&suffix));
            assert_eq!(grant.is_some(), login.is_some(), "{relation}");
            if let Some(grant) = grant {
                for verb in ["insert(", "update("] {
                    let columns = grant.split_once(verb).unwrap().1.split_once(')').unwrap().0;
                    assert!(columns.split(',').any(|name| name == field), "{grant}");
                }
            }
        }
    }
}

#[test]
fn readiness_and_training_only_install_built_projections() {
    for projection in PROJECTIONS.iter().chain(super::training::PROJECTIONS) {
        assert!(
            matches!(projection.source, super::ProjectionRows::Built(_)),
            "{} bypasses the typed projection builder",
            projection.name,
        );
        // Render during the test too, including the optional edition branches.
        assert!(!projection.rows().is_empty());
    }
}
