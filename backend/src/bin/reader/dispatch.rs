//! Single-job visibility, customer release and company membership are
//! independent. Assignment history is restricted again per lecturer.
use super::{Projection, commands::Commands};

#[path = "dispatch/calendar.rs"]
mod calendar;
#[path = "dispatch/contacts.rs"]
mod contacts;
#[path = "dispatch/dependencies.rs"]
mod dependencies;
#[path = "dispatch/scope.rs"]
mod scope;
#[cfg(test)]
#[path = "dispatch/tests.rs"]
mod tests;
#[path = "dispatch/write.rs"]
mod write;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("dispatch_scope", scope::dispatch_scope()),
    built_view!("dispatch_prices", scope::dispatch_prices()),
    built_view!("dispatch_references", scope::dispatch_references()),
    built_view!("dispatch_brief", scope::dispatch_brief()),
    built_view!("dispatch_attached", contacts::dispatch_attached()),
    built_view!("dispatch_companies", contacts::dispatch_companies()),
    built_view!("dispatch_contacts", contacts::dispatch_contacts()),
    built_view!(
        "dispatch_course_contact",
        contacts::dispatch_course_contact()
    ),
    built_view!("dispatch_classes", contacts::dispatch_classes()),
    built_view!("dispatch_bookings", calendar::dispatch_bookings()),
    built_view!("dispatch_capacity", calendar::dispatch_capacity()),
    built_view!("dispatch_sessions", calendar::dispatch_sessions()),
    built_view!("dispatch_events", calendar::dispatch_events()),
    built_view!(
        "dispatch_dependencies",
        dependencies::dispatch_dependencies()
    ),
    built_view!("dispatch_job_times", calendar::dispatch_job_times()),
    built_view!("dispatch_course_times", calendar::dispatch_course_times()),
];
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    write::commands(c)
}
