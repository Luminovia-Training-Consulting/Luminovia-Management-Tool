use super::*;
use sea_query::PostgresQueryBuilder;

#[test]
fn discovery_customer_fields_keep_their_own_scope() {
    let customers = identity::discovery_customers().to_string(PostgresQueryBuilder);
    assert!(
        customers.contains(r#""a"."released" OR ("a"."company" AND (NOT "a"."visible"))"#),
        "{customers}"
    );
    let jobs = identity::discovery_jobs().to_string(PostgresQueryBuilder);
    assert!(!jobs.contains("customer_name"));
    let place = revisions::discovery_revision_place().to_string(PostgresQueryBuilder);
    assert!(place.contains(r#"INNER JOIN "private"."reader_customer_jobs""#));
}

#[test]
fn discovery_financial_revision_keeps_internal_and_actor_fences() {
    let sql = revisions::discovery_revision_fee().to_string(PostgresQueryBuilder);
    for marker in [
        "'confirmed'",
        "company_internal",
        "finance.manage",
        "auth.uid()",
        "internal_total",
        "training_snapshot",
    ] {
        assert!(sql.contains(marker), "{marker} missing from {sql}");
    }
}

#[test]
fn discovery_distinguishes_compensation_from_policy_version() {
    let sql = identity::discovery_identity().to_string(PostgresQueryBuilder);
    assert!(
        sql.contains(r#""c"."version" AS "compensation_version""#),
        "{sql}"
    );
    assert!(sql.contains(r#"AS "policy_version""#));
}

#[test]
fn fee_precedence_is_not_computed_by_the_database() {
    for projection in [
        revisions::discovery_revision_fee(),
        owned::discovery_owned_amounts(),
    ] {
        let sql = projection.to_string(PostgresQueryBuilder);
        assert!(sql.contains(r#"AS "internal_total""#));
        assert!(!sql.contains("COALESCE") && !sql.contains("CASE WHEN"));
    }
}
