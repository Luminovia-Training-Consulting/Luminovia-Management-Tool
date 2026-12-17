//! Internal edition only. The session gate is applied to every view by the installer.
//! Customer and teacher amounts have separate visibility boundaries.
use super::Projection;

#[path = "analytics/projections.rs"]
mod projections;
#[path = "analytics/scope.rs"]
mod scope;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("analytics_actor", scope::analytics_actor()),
    built_view!("analytics_organisations", scope::analytics_organisations()),
    built_view!("analytics_claim_scope", scope::analytics_claim_scope()),
    built_view!("analytics_sessions", scope::analytics_sessions()),
    built_view!("analytics_revisions", scope::analytics_revisions()),
    built_view!("analytics_terms", scope::analytics_terms()),
    built_view!("analytics_jobs_v2", projections::analytics_jobs_v2()),
    built_view!("analytics_job_times", projections::analytics_job_times()),
    built_view!("analytics_taken", projections::analytics_taken()),
    built_view!("analytics_payments", projections::analytics_payments()),
    built_view!("analytics_repayments", projections::analytics_repayments()),
    built_view!("analytics_receipts", projections::analytics_receipts()),
    built_view!("analytics_refunds", projections::analytics_refunds()),
];

#[test]
fn analytics_terms_reuse_the_outer_claim_and_keep_margin_separate() {
    use sea_query::PostgresQueryBuilder;
    let terms = scope::analytics_terms().to_string(PostgresQueryBuilder);
    assert!(terms.contains(r#"LATERAL (SELECT "c"."total_amount" WHERE "a"."net")"#));
    assert!(terms.contains(r#"CASE WHEN ("a"."margin") THEN "internal"."amount""#));
    let receipts = projections::analytics_receipts().to_string(PostgresQueryBuilder);
    assert!(receipts.contains(r#"("a"."finance" OR "a"."jobs") AND "a"."gross""#));
}
