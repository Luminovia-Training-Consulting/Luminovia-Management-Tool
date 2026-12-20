//! Constrain each reservation to the authorized actor and exact request target.
//! The Rust allocator holds the global, actor and owner locks before quota reads.
use super::{Projection, commands::Commands};

#[path = "reservations/access.rs"]
mod access;
#[path = "reservations/actor.rs"]
mod actor;
#[path = "reservations/facts.rs"]
mod facts;
#[path = "reservations/write.rs"]
mod write;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("reservation_actor", actor::reservation_actor()),
    built_view!("reservation_request", actor::reservation_request()),
    built_view!(
        "reservation_document_targets",
        actor::reservation_document_targets()
    ),
    built_view!("reservation_room_access", access::reservation_room_access()),
    built_view!(
        "reservation_document_access",
        access::reservation_document_access()
    ),
    built_view!(
        "reservation_contract_target",
        access::reservation_contract_target()
    ),
    built_view!("reservation_scope", access::reservation_scope()),
    built_view!("reservation_room_target", access::reservation_room_target()),
    built_view!(
        "reservation_course_message_replacement",
        access::reservation_course_message_replacement()
    ),
    built_view!("reservation_exists", facts::reservation_exists()),
    built_view!("reservation_prior", facts::reservation_prior()),
    built_view!("reservation_versions", facts::reservation_versions()),
    built_view!("reservation_recent", facts::reservation_recent()),
    built_view!(
        "reservation_stored_sizes",
        facts::reservation_stored_sizes()
    ),
    built_view!("reservation_usage", facts::reservation_usage()),
    built_view!(
        "reservation_contract_prior",
        facts::reservation_contract_prior()
    ),
];

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    write::commands(c)
}
