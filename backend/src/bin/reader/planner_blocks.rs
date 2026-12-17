//! Keep imported package metadata, internal notes and commercial terms private to dual managers.
use super::{Projection, commands::Commands};
#[path = "planner_blocks/facts.rs"]
mod facts;
#[path = "planner_blocks/native.rs"]
mod native;
#[path = "planner_blocks/scope.rs"]
mod scope;
#[path = "planner_blocks/windows.rs"]
mod windows;
#[path = "planner_blocks/write.rs"]
mod write;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("block_actor", scope::block_actor()),
    built_view!("block_companies", scope::block_companies()),
    built_view!("block_originals", scope::block_originals()),
    built_view!("block_schedule", scope::block_schedule()),
    built_view!("block_native", native::block_native()),
    built_view!("block_offers", scope::block_offers()),
    built_view!("block_jobs", scope::block_jobs()),
    built_view!("block_slots", facts::block_slots()),
    built_view!("block_internal_links", facts::block_internal_links()),
    built_view!("block_links", facts::block_links()),
    built_view!("block_answers", facts::block_answers()),
    built_view!("block_offer_facts", windows::block_offer_facts()),
    // Older readers still expect the computed column during a rolling update.
    built_view!("block_offer_slots", windows::block_offer_slots()),
    built_view!("block_prior_windows", windows::block_prior_windows()),
];

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    write::commands(c)
}

#[test]
fn training_block_documents_keep_claim_and_version_fences() {
    use sea_query::PostgresQueryBuilder;
    let links = facts::block_links().to_string(PostgresQueryBuilder);
    assert!(links.contains(r#""d"."current_version_id" = "v"."id""#));
    assert!(links.contains(r#""c"."lecturer_id" = "a"."id""#));
    assert!(links.contains(r#""v"."sha256" = "l"."sha256""#));
    let native = native::block_native().to_string(PostgresQueryBuilder);
    assert!(native.contains(" UNION ALL "));
    assert!(native.contains(r#""j"."id" IS NULL"#));
}
