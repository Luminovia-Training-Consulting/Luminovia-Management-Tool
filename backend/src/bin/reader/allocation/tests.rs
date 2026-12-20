use super::*;
use sea_query::PostgresQueryBuilder;

#[test]
fn allocation_ancestry_stops_revisiting_jobs() {
    let sql = restrictions::allocation_restrictions().to_string(PostgresQueryBuilder);
    assert!(sql.starts_with(r#"WITH RECURSIVE "ancestry" ("id")"#));
    assert!(sql.contains(" UNION "));
    assert!(!sql.contains("UNION ALL"));
    assert!(sql.contains(r#""e"."source_claim_id""#));
    assert!(sql.contains(r#""a"."teacher" = "b"."lecturer_id""#));
}

#[test]
fn allocation_override_and_room_writes_keep_their_special_scopes() {
    let mut output = Vec::new();
    commands(&mut Commands::new(&mut output, Some("allocation_fixture"))).unwrap();
    let sql = String::from_utf8(output).unwrap();
    let view = |name| {
        sql.split_once(&format!("create or replace view private.allocate_{name} "))
            .unwrap()
            .1
            .split_once(';')
            .unwrap()
            .0
    };
    assert!(view("overrides").contains("'/rpc/manual_assign_job_with_exception'"));
    let claims = view("claims");
    assert_eq!(claims.matches(r#""private"."allocation_scope""#).count(), 1);
    for (field, setting) in [("job_id", "offer_id"), ("lecturer_id", "teacher_id")] {
        assert!(claims.contains(&format!(
            r#""{field}" = CAST(NULLIF(pg_catalog.current_setting('luminovia.{setting}', TRUE), '') AS uuid)"#
        )));
    }
    assert!(view("overrides").contains(r#"SELECT "id" FROM "private"."allocate_claims""#));
    assert!(view("origins").contains(r#""kind" = 'participant_course'"#));
    assert!(
        view("origins")
            .contains(r#""user_id" = (SELECT "teacher" FROM "private"."allocation_scope")"#)
    );
}
