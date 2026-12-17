//! Raw draft, schedule and candidate facts for the staff publication review.
//! This is an internal projection. The API returns no personal calendar data.
use super::Projection;
use sea_query::{Expr, Query};

fn access() -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "publication_access"))
            .take(),
    )
}

#[path = "publication/blocks.rs"]
mod blocks;
#[path = "publication/identity.rs"]
mod identity;
#[path = "publication/links.rs"]
mod links;
#[path = "publication/people.rs"]
mod people;
#[path = "publication/slots.rs"]
mod slots;
#[cfg(test)]
#[path = "publication/tests.rs"]
mod tests;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("publication_access", identity::publication_access()),
    built_view!("publication_jobs", identity::publication_jobs()),
    built_view!("publication_drafts", identity::publication_drafts()),
    built_view!("publication_links", links::publication_links()),
    built_view!("publication_invited", links::publication_invited()),
    built_view!("publication_subjects", links::publication_subjects()),
    built_view!("publication_material", links::publication_material()),
    built_view!("publication_slots", slots::publication_slots()),
    built_view!("publication_claims", slots::publication_claims()),
    built_view!("publication_sources", slots::publication_sources()),
    built_view!("publication_companies", people::publication_companies()),
    built_view!("publication_people", people::publication_people()),
    built_view!("publication_roster", people::publication_roster()),
    built_view!("publication_blocks", blocks::publication_blocks()),
    built_view!("publication_contracts", blocks::publication_contracts()),
    built_view!("publication_busy", blocks::publication_busy()),
];
