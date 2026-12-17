use super::*;
use sea_query::PostgresQueryBuilder;

#[test]
fn handoff_terms_are_disjoint_from_quotes_and_strip_pricing_fields() {
    let quotes = history::handoff_quotes().to_string(PostgresQueryBuilder);
    let terms = history::handoff_terms().to_string(PostgresQueryBuilder);
    let (_, quote_gate) = quotes.split_once(" WHERE ").unwrap();
    let (_, terms_gate) = terms.split_once(" WHERE ").unwrap();
    assert!(quote_gate.contains(r#""h"."gross""#));
    assert!(quote_gate.contains(r#""h"."recipient" AND "h"."priced""#));
    assert!(terms_gate.starts_with("NOT "));
    assert!(terms.contains(
        "CAST('{amount,total_amount,currency,rate_unit,terms,terms_version}' AS text[])"
    ));
    assert!(quotes.contains("quote_hash"));
    assert!(!terms.contains("quote_hash"));
}

#[test]
fn handoff_notifications_are_bound_to_actual_parties() {
    let mut output = Vec::new();
    commands(&mut Commands::new(&mut output, Some("handoff_fixture"))).unwrap();
    let sql = String::from_utf8(output).unwrap();
    let (_, notice) = sql
        .split_once("create or replace view private.handoff_write_notices ")
        .unwrap();
    let (definition, _) = notice.split_once(';').unwrap();
    assert!(definition.contains(r#""p"."id" = "notifications"."resource_id""#));
    for field in [
        r#""p"."target_user_id""#,
        r#""p"."proposed_by""#,
        r#""p"."lecturer_id""#,
    ] {
        assert!(definition.contains(field));
    }
}
