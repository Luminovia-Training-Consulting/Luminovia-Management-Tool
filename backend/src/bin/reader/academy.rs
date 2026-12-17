//! Paid Academy facts, with account, licence and target scoping at the reader boundary.
use super::Projection;

#[path = "academy_seats.rs"]
pub(super) mod seats;

static SEATS: std::sync::LazyLock<crate::RenderedProjection> = std::sync::LazyLock::new(|| {
    crate::RenderedProjection::new("academy_seat_facts", seats::reader())
});

#[path = "academy/administration.rs"]
mod administration;
#[path = "academy/assignment.rs"]
mod assignment;
#[path = "academy/boundaries.rs"]
mod boundaries;
#[path = "academy/reporting.rs"]
mod reporting;
#[path = "academy/write.rs"]
mod write;

pub(super) use write::commands;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("academy_actor", administration::academy_actor()),
    built_view!(
        "academy_organisations",
        administration::academy_organisations()
    ),
    built_view!("academy_members", administration::academy_members()),
    built_view!(
        "academy_member_assignments",
        administration::academy_member_assignments()
    ),
    built_view!("academy_role_target", administration::academy_role_target()),
    built_view!(
        "academy_licence_limits",
        administration::academy_licence_limits()
    ),
    Projection::built("academy_seat_facts", &SEATS),
    built_view!(
        "academy_archive_courses",
        administration::academy_archive_courses()
    ),
    built_view!(
        "academy_stored_sizes",
        administration::academy_stored_sizes()
    ),
    built_view!(
        "academy_archive_sessions",
        administration::academy_archive_sessions()
    ),
    built_view!(
        "academy_draft_templates",
        administration::academy_draft_templates()
    ),
    built_view!("academy_target_course", assignment::academy_target_course()),
    built_view!("academy_target_draft", assignment::academy_target_draft()),
    built_view!("academy_draft_slots", assignment::academy_draft_slots()),
    built_view!(
        "academy_publication_rows",
        assignment::academy_publication_rows()
    ),
    built_view!("academy_capacity_rows", assignment::academy_capacity_rows()),
    built_view!("academy_candidates", assignment::academy_candidates()),
    built_view!("academy_staff_target", assignment::academy_staff_target()),
    built_view!("academy_staff_link", assignment::academy_staff_link()),
    built_view!("academy_staff_profile", assignment::academy_staff_profile()),
    built_view!("academy_staff_slots", assignment::academy_staff_slots()),
    built_view!(
        "academy_staff_boundaries",
        boundaries::academy_staff_boundaries()
    ),
    built_view!(
        "academy_assignment_previous",
        assignment::academy_assignment_previous()
    ),
    built_view!(
        "academy_assignment_other_request",
        assignment::academy_assignment_other_request()
    ),
    built_view!(
        "academy_staff_chat_facts",
        assignment::academy_staff_chat_facts()
    ),
    built_view!(
        "academy_reporting_course",
        reporting::academy_reporting_course()
    ),
    built_view!(
        "academy_reporting_people",
        reporting::academy_reporting_people()
    ),
    built_view!(
        "academy_reporting_attendance",
        reporting::academy_reporting_attendance()
    ),
    built_view!(
        "academy_reporting_completion",
        reporting::academy_reporting_completion()
    ),
    built_view!(
        "academy_reporting_sessions",
        reporting::academy_reporting_sessions()
    ),
    built_view!("academy_chat_course", reporting::academy_chat_course()),
    built_view!("academy_chat_seed", reporting::academy_chat_seed()),
    built_view!(
        "academy_timetable_slots",
        reporting::academy_timetable_slots()
    ),
];
