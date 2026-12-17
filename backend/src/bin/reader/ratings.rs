use super::Projection;
#[path = "ratings/projections.rs"]
mod projections;
#[path = "ratings/write.rs"]
mod write;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("class_claims", projections::class_claims()),
    built_view!("class_slots", projections::class_slots()),
    built_view!("class_scope", projections::class_scope()),
    built_view!("class_ratings", projections::class_ratings()),
    built_view!("class_comments", projections::class_comments()),
];

pub(super) fn commands(
    c: &mut crate::commands::Commands<'_, impl std::io::Write>,
) -> std::io::Result<()> {
    write::commands(c)
}

pub(crate) use write::class_rating;

#[test]
fn class_vote_keeps_the_job_dispatch_scope() {
    use sea_query::PostgresQueryBuilder;
    let claims = projections::class_claims().to_string(PostgresQueryBuilder);
    assert!(
        claims.contains(r#"SELECT "edition" = 'internal' FROM "private"."reader_installation""#)
    );
    assert!(claims.contains(r#""op"."kind" = 'job'"#));
    let ratings = projections::class_ratings().to_string(PostgresQueryBuilder);
    let select = ratings.split_once(" FROM ").unwrap().0;
    assert!(!select.contains(r#""e"."user_id", "#));
}
