//! The API computes ranking, role quotes, deadline checks, effective delivery
//! and all monetary comparisons. Keep customer fields behind a separate grant.
use super::Projection;

#[path = "discovery/files.rs"]
mod files;
#[path = "discovery/identity.rs"]
mod identity;
#[path = "discovery/navigation.rs"]
mod navigation;
#[path = "discovery/owned.rs"]
mod owned;
#[path = "discovery/revisions.rs"]
mod revisions;
#[cfg(test)]
#[path = "discovery/tests.rs"]
mod tests;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("discovery_identity", identity::discovery_identity()),
    built_view!("discovery_jobs", identity::discovery_jobs()),
    built_view!("discovery_customers", identity::discovery_customers()),
    built_view!("discovery_terms", identity::discovery_terms()),
    built_view!("discovery_times", identity::discovery_times()),
    built_view!("discovery_subjects", identity::discovery_subjects()),
    built_view!("discovery_busy", owned::discovery_busy()),
    built_view!("discovery_match", owned::discovery_match()),
    built_view!("discovery_case_history", owned::discovery_case_history()),
    built_view!("discovery_owned_index", owned::discovery_owned_index()),
    built_view!("discovery_owned_amounts", owned::discovery_owned_amounts()),
    built_view!("discovery_owned_slots", owned::discovery_owned_slots()),
    built_view!("discovery_navigation", navigation::discovery_navigation()),
    built_view!("discovery_rooms", navigation::discovery_rooms()),
    built_view!("discovery_picker", navigation::discovery_picker()),
    built_view!("discovery_courses", navigation::discovery_courses()),
    built_view!(
        "discovery_course_times",
        navigation::discovery_course_times()
    ),
    built_view!("discovery_job_files", files::discovery_job_files()),
    built_view!("discovery_sources", files::discovery_sources()),
    built_view!("discovery_titles", files::discovery_titles()),
    built_view!("discovery_favourites", files::discovery_favourites()),
    built_view!("discovery_assignment", files::discovery_assignment()),
    built_view!("discovery_versions", revisions::discovery_versions()),
    built_view!(
        "discovery_revision_terms",
        revisions::discovery_revision_terms()
    ),
    built_view!(
        "discovery_revision_fee",
        revisions::discovery_revision_fee()
    ),
    built_view!(
        "discovery_revision_place",
        revisions::discovery_revision_place()
    ),
    built_view!(
        "discovery_confirmation_times",
        revisions::discovery_confirmation_times()
    ),
];
