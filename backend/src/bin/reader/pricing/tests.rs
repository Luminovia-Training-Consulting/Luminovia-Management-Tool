use super::*;
use sea_query::PostgresQueryBuilder;

#[test]
fn pricing_keeps_nullable_policy_and_claim_boundaries() {
    let internal = jobs::pricing_internal().to_string(PostgresQueryBuilder);
    assert!(internal.contains(r#"OFFSET 1) AS "multiple_claims""#));
    assert!(internal.contains(r#""c"."status" = 'confirmed'"#));
    let editable = visibility::pricing_editable().to_string(PostgresQueryBuilder);
    assert!(editable.contains(r#"LEFT JOIN "private"."compensation_policy""#));
    assert!(editable.contains(r#""r"."organisation_id" IS NOT NULL"#));
    for relation in ["job_claims", "training_block_imports"] {
        assert!(editable.contains(relation));
    }
}

#[test]
fn pricing_write_keeps_claim_and_organisation_guards() {
    let mut output = Vec::new();
    commands(&mut super::super::commands::Commands::new(
        &mut output,
        Some("pricing_fixture"),
    ))
    .unwrap();
    let sql = String::from_utf8(output).unwrap();
    let quote = projection(&sql, "commission_quote");
    assert!(quote.contains(r#""e"."organisation_id" = "job_commission_offers"."organisation_id""#));
    assert!(quote.contains(r#""platform_share_per_teaching_day" IS NOT NULL"#));
    let revenue = projection(&sql, "price_revenue");
    assert!(revenue.contains(r#""j"."company_internal" AND "j"."confirmed""#));
    let jobs = projection(&sql, "price_unclaimed_jobs");
    assert!(jobs.contains("job_claims"));
    assert!(jobs.contains("training_block_imports"));
}

fn projection<'a>(sql: &'a str, name: &str) -> &'a str {
    sql.split_once(&format!("create or replace view private.{name} "))
        .unwrap()
        .1
        .split_once(';')
        .unwrap()
        .0
}
