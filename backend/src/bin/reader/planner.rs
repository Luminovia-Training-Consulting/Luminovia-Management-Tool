//! Separate private appointment and global calendar permissions. Subscription
//! digests are exposed only on the owner-bound command connection.
use super::{Projection, commands::Commands};
#[path = "planner/access.rs"]
mod access;
#[path = "planner/facts.rs"]
mod facts;
#[path = "planner/scope.rs"]
mod scope;
#[path = "planner/write.rs"]
mod write;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("planner_runs", scope::planner_runs()),
    built_view!("planner_course_slots", scope::planner_course_slots()),
    built_view!("planner_course_topics", scope::planner_course_topics()),
    built_view!(
        "planner_course_lecturers",
        scope::planner_course_lecturers()
    ),
    built_view!("planner_metadata", scope::planner_metadata()),
    built_view!("planner_topics", scope::planner_topics()),
    built_view!("planner_access", access::planner_access()),
    built_view!("planner_links", access::planner_links()),
    built_view!("planner_personal", facts::planner_personal()),
    built_view!("planner_slots", facts::planner_slots()),
    built_view!("planner_assigned", facts::planner_assigned()),
    built_view!("planner_reserved", facts::planner_reserved()),
    built_view!("planner_global", facts::planner_global()),
];

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    write::commands(c)
}

#[test]
fn calendar_metadata_uses_optional_customer_scope() {
    use sea_query::PostgresQueryBuilder;
    let metadata = scope::planner_metadata().to_string(PostgresQueryBuilder);
    assert!(metadata.contains(r#"LEFT JOIN "private"."reader_customer_jobs" AS "access""#));
    assert!(metadata.contains(r#"CASE WHEN ("access"."id" IS NOT NULL)"#));
    assert!(
        !access::planner_links()
            .to_string(PostgresQueryBuilder)
            .contains("token_hash")
    );
    let topics = scope::planner_topics().to_string(PostgresQueryBuilder);
    assert!(topics.contains(" UNION ") && !topics.contains(" UNION ALL "));
}
