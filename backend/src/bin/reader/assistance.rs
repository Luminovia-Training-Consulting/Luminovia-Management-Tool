//! Scope every ticket, message, linked resource and current announcement to its reader.
use super::Projection;

#[path = "assistance/courses.rs"]
mod courses;
#[path = "assistance/reads.rs"]
pub(super) mod reads;
#[path = "assistance/write.rs"]
mod write;
pub(super) use write::commands;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("assist_actor", reads::assist_actor()),
    built_view!("assist_notices", reads::assist_notices()),
    built_view!("assist_admin", reads::assist_admin()),
    built_view!("assist_revisions", reads::assist_revisions()),
    built_view!("assist_publications", reads::assist_publications()),
    built_view!("assist_recipients", reads::assist_recipients()),
    built_view!("assist_organisations", reads::assist_organisations()),
    built_view!("assist_claims", reads::assist_claims()),
    built_view!("assist_topic_facts", reads::assist_topic_facts()),
    built_view!("assist_courses", courses::assist_courses()),
    built_view!("assist_staff", reads::assist_staff()),
    built_view!("assist_tickets", reads::assist_tickets()),
    built_view!("assist_messages", reads::assist_messages()),
    built_view!("assist_events", reads::assist_events()),
    built_view!("assist_files", reads::assist_files()),
    built_view!("assist_report", reads::assist_report()),
];
