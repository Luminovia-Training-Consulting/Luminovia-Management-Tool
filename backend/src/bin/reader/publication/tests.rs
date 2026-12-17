use super::*;
use sea_query::PostgresQueryBuilder;

#[test]
fn publication_access_retains_job_permission_and_release_exception() {
    let sql = identity::publication_access().to_string(PostgresQueryBuilder);
    for marker in [
        "'courses.manage'",
        "'jobs.manage'",
        "'/rpc/job_publication_action'",
        "'/rpc/save_course_run'",
        r#""private"."release_target""#,
    ] {
        assert!(sql.contains(marker), "{marker} missing from {sql}");
    }
}

#[test]
fn publication_busy_exposes_intervals_only_and_keeps_each_source() {
    let sql = blocks::publication_busy().to_string(PostgresQueryBuilder);
    assert_eq!(sql.matches("UNION ALL").count(), 2);
    assert_eq!(sql.matches(r#""private"."publication_access""#).count(), 3);
    for marker in ["released_at", "personal_events", "unavailable"] {
        assert!(sql.contains(marker), "{marker} missing from {sql}");
    }
    assert!(!sql.contains("title"));
    assert!(!sql.contains("description"));
}
