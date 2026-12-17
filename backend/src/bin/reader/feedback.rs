//! Only course scores for current company memberships. No author identities
//! or free text are present in the company feedback projection.
use super::Projection;
#[path = "feedback/profile.rs"]
mod profile;
#[path = "feedback/scope.rs"]
mod scope;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("reader_fenced_runs", scope::reader_fenced_runs()),
    built_view!("feedback_people", scope::feedback_people()),
    built_view!("feedback_topics", scope::feedback_topics()),
    built_view!("feedback_delivery", scope::feedback_delivery()),
    built_view!("feedback_runs", scope::feedback_runs()),
    built_view!("feedback_scores", scope::feedback_scores()),
    built_view!("feedback_sessions", scope::feedback_sessions()),
    built_view!("profile_premium", profile::profile_premium()),
    built_view!("profile_history", profile::profile_history()),
    built_view!("profile_people", profile::profile_people()),
    built_view!("profile_reviews", profile::profile_reviews()),
];

#[test]
fn feedback_keeps_topics_visible_by_default_and_masks_review_identity() {
    use sea_query::PostgresQueryBuilder;
    let topics = scope::feedback_topics().to_string(PostgresQueryBuilder);
    assert!(topics.contains(r#""v"."topics_visible" IS NOT FALSE"#));
    let reviews = profile::profile_reviews().to_string(PostgresQueryBuilder);
    for (field, alias) in [
        ("reviewer_id", "reviewer_id"),
        ("moderation_reason", "reason"),
    ] {
        let suffix = format!(r#" THEN "v"."{field}" END) AS "{alias}""#);
        let (prefix, _) = reviews.split_once(&suffix).expect("masked review column");
        let (_, gate) = prefix
            .rsplit_once("CASE WHEN ")
            .expect("conditional disclosure");
        assert!(gate.starts_with(r#"("v"."reviewer_id" = auth.uid() OR EXISTS("#));
        assert!(gate.ends_with(
            r#"FROM "private"."reader_grants" WHERE "permission" = 'reviews.manage'))"#
        ));
    }
}
